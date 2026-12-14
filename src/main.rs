// On Windows, link release builds as a GUI-subsystem app so launching the .exe
// (double-click or from Explorer) does NOT pop up / flash a console window. CLI
// subcommands re-attach to the launching terminal at runtime (see
// platform::attach_parent_console). Debug builds keep the console subsystem so
// `cargo run` output works without ceremony.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Clippy baseline (CI runs `cargo clippy -- -D warnings`): pedantic-style / pre-existing
// lint families we accept. new code should still try to avoid them.
#![allow(
    clippy::doc_overindented_list_items,
    clippy::doc_lazy_continuation,
    clippy::empty_line_after_doc_comments,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::manual_checked_ops,
    clippy::unnecessary_unwrap,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::field_reassign_with_default,
)]

use std::fs::File;
use std::io::{BufReader, BufWriter};

// ── Gated memory-limit allocator (diagnostic) ───────────────────────────────
// Relocated from the converter binary when it folded into peptide: only ONE
// binary in a build may define #[global_allocator], and peptide is now it.
// Default-disabled (limit 0 → no behavior change). Set CONV_MEM_LIMIT_MB to a
// number to cap live heap: once live bytes exceed the cap, alloc returns null so
// Rust's alloc-error handler aborts with "memory allocation of N bytes failed".
// Used to localize convert-time OOMs. The atomics add a negligible load on each
// (de)alloc and are inert when the limit is 0.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct LimitAlloc;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(0); // bytes; 0 = disabled

unsafe impl GlobalAlloc for LimitAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let lim = LIMIT.load(Relaxed);
        if lim != 0 {
            let prev = LIVE.fetch_add(layout.size(), Relaxed);
            if prev + layout.size() > lim {
                LIVE.fetch_sub(layout.size(), Relaxed);
                return std::ptr::null_mut(); // → handle_alloc_error aborts with the size
            }
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if LIMIT.load(Relaxed) != 0 { LIVE.fetch_sub(layout.size(), Relaxed); }
        System.dealloc(ptr, layout);
    }
}

#[global_allocator]
static GLOBAL: LimitAlloc = LimitAlloc;

mod asm;
use asm::Asm;

/// The value after `flag` in a command's args (`--project P` -> `P`).
pub(crate) fn arg_val(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

// Shared friendly-command vocabulary. The patcher uses MOVES to generate the
// move-dispatch jump table; the link uses it to translate move names. One table.
mod interpreter;
mod vocab; // shared commands.hsx vocabulary + FM↔SSF2 reconciliation (interpreter level)
mod manifest; // engine-symbol dependency table + doctor/preflight progress UI
mod convert; // `peptide convert` — in-process SSF2 → Fraymakers conversion (folded-in converter)
mod config; // persisted config (game paths, current char) + env-override resolvers
mod platform; // cross-platform path discovery + publish-folder editing
mod crash_log; // the app's log file, and what a crash or a failed start says
mod engine_link; // headless TCP runtime (serve / send_once)
mod fastboot; // single definition of the quick-boot autostart, shared by CLI + GUI
mod session; // shared control-file tail loop for the CLI session loops (FM + SSF2)
mod ui; // terminal console (ratatui) + cross-platform launcher
mod gui; // the webview app window, the default
mod overlay; // standalone transparent debugger HUD that floats over the game (CLI + GUI)
mod pack; // `peptide pack` — build the engine package from a project's library
mod trail_engine;
mod trail_stage;
mod game_view;
mod lens; // the page under a piece of glass, as pixels the page can bend
mod plugins; // the plugins Peptide ships with: a Fraymakers half and an SSF2 half each
mod native_frames;
mod native_project; // the running game's picture inside Peptide's own window (macOS, Windows)
#[cfg(target_os = "macos")]
mod app_menu; // the menu bar on macOS: Edit, and a View menu of the animation editor's panels
mod fray_api; // the published scripting api, from the community reference, for the code editor
mod github; // a project kept on github: signing in, a repository made for it, its changes sent as it is saved
mod new_project; // a new project from one of the official Fraymakers templates
mod ssf2_new; // a new project kept in SSF2 code: a template written as an SSF2 package
mod project_check; // what is wrong with a project before the game finds out: its manifest, ids, .meta and entities
mod trail_view; // `peptide trail-view` + the GUI's trail viewer: a project's trails, boxes and settings as its files state them
mod ssf2; // `peptide ssf2` — SSF2 engine model: physics ground-truth + scaling + quickboot
mod ssf2_link; // host side of the SSF2 runtime link (session/tell/log/send over file-IPC)
mod debug_target; // OOP seam: one Command vocabulary, per-engine DebugTarget backends
mod ssf2_target; // SSF2 DebugTarget backend (AVM2 reflection eval over file-IPC)
mod injections; // injection folders: scripts and hook rows a launch runs inside the game

use hlbc::opcodes::Opcode;
use hlbc::types::{Reg, RefString};
use hlbc::Bytecode;

/// the commands the build people download answers (`overlay` is Peptide's own, so not in the help)
const RELEASE_COMMANDS: &[&str] = &["ui", "gui", "tui", "convert", "import", "pack", "injection", "injections",
    "session", "tell", "log", "overlay", "help"];
/// and under `peptide ssf2`
const RELEASE_SSF2: &[&str] = &["doctor", "session", "tell", "log", "send", "help", "-h", "--help"];
const CLI_HELP: &str = "\
peptide                          the app
peptide <file>                   the app, opened on a project or an SSF2 file
peptide convert <file.ssf>       an SSF2 fighter or stage as a Fraymakers project (--help for its options)
peptide import <file.ssf>        an SSF2 package as a project kept in SSF2 code
peptide pack --project <p.fraytools> [--out <dir>]
                                 a project's package, as the game loads it
peptide injection ...            installed injections and the registry (peptide injection help)
peptide session [--char C] [--stage S] [--inject ids] [--dir D]
                                 a match to drive from the terminal
peptide tell \"<command>\"         a debugger command to the running session
peptide log [--follow]           what the running session's game printed
peptide ssf2 session | tell | log | send
                                 the same on SSF2; send waits for the reply
peptide tui                      the debugger as a terminal console
peptide ssf2 doctor              what Peptide needs from the installed SSF2, checked
peptide <game.dat> _ doctor      what Peptide needs from the installed Fraymakers, checked
";

fn main() -> anyhow::Result<()> {
    // Diagnostic heap cap (see LimitAlloc). CONV_MEM_LIMIT_MB=2000 caps live heap
    // at 2 GB; unset/0 disables (normal operation). Honored for `peptide convert`.
    if let Ok(mb) = std::env::var("CONV_MEM_LIMIT_MB") {
        if let Ok(n) = mb.trim().parse::<usize>() {
            LIMIT.store(n.saturating_mul(1024 * 1024), Relaxed);
            if n > 0 { eprintln!("CONV_MEM_LIMIT_MB={n} → live-heap cap {n} MB"); }
        }
    }

    let args: Vec<String> = std::env::args().collect();

    // a guard for a game this program started (platform::spawn_tied): nothing else runs in it
    #[cfg(target_os = "macos")]
    if args.get(1).map(String::as_str) == Some(platform::GUARD_ARG) {
        let pid = |i: usize| args.get(i).and_then(|a| a.parse::<u32>().ok()).unwrap_or(0);
        if pid(2) != 0 && pid(3) != 0 { platform::guard(pid(2), pid(3)); }
        return Ok(());
    }

    // Windows: the .exe is linked as a GUI app (no console on launch), so CLI
    // subcommands have no stdout/stderr until we re-attach to the terminal that
    // launched us. The graphical UI modes (no arg / `ui` / `gui`) want no
    // console; everything else is a CLI command and does.
    #[cfg(windows)]
    {
        let gui_mode = matches!(
            args.get(1).map(|s| s.as_str()),
            None | Some("ui") | Some("gui")
        ) || args.get(1).is_some_and(|a| a.starts_with(gui::LINK_SCHEME));
        if !gui_mode {
            platform::attach_parent_console();
        }
    }

    // the build people download answers only the commands a person making a mod uses, and the
    // ones Peptide runs itself (`overlay`, `session`, the patcher's `connect`); the rest are for
    // working on Peptide
    if cfg!(feature = "release") {
        let word = args.get(1).map(String::as_str).unwrap_or("");
        let sub = args.get(2).map(String::as_str).unwrap_or("help");
        let patcher_mode = args.get(3).map(String::as_str).unwrap_or("");
        let refused = match word {
            "ssf2" => (!RELEASE_SSF2.contains(&sub)).then(|| format!("ssf2 {sub}")),
            // (a path: the patcher)
            w if std::path::Path::new(w).exists() && args.len() >= 3 => (!["connect", "doctor"].contains(&patcher_mode)).then(|| patcher_mode.to_string()),
            w => (!(w.is_empty() || w.starts_with('-') || w.starts_with(gui::LINK_SCHEME) || RELEASE_COMMANDS.contains(&w)
                || (args.len() == 2 && gui::opens_file(std::path::Path::new(w))))).then(|| w.to_string()),
        };
        if let Some(name) = refused {
            eprintln!("peptide: no command {name:?}\n\n{CLI_HELP}");
            std::process::exit(2);
        }
    }

    // ── Runtime modes ──────────────────────────────────────────────────────────
    // The console UI is the DEFAULT. Headless is opt-in. The bytecode PATCHER (the
    // rest of main) runs only when arg1 is a path (e.g. `peptide <in> <out> connect …`),
    // not a mode word — so `peptide` with no args opens the UI.
    match args.get(1).map(|s| s.as_str()) {
        None | Some("ui") | Some("gui") => {
            crash_log::start();
            if let Err(e) = gui::launch() { crash_log::fail_dialog(&format!("{e:#}")); return Err(e.into()); }
            return Ok(());
        }
        // a peptide:// link the system handed over (the marketplace's Install button): the app,
        // opened on what the link asks for
        Some(link) if link.starts_with(gui::LINK_SCHEME) => {
            crash_log::start();
            gui::open_link_at_start(link);
            if let Err(e) = gui::launch() { crash_log::fail_dialog(&format!("{e:#}")); return Err(e.into()); }
            return Ok(());
        }
        // a file the system started Peptide on: the app, opened on it
        Some(file) if args.len() == 2 && gui::opens_file(std::path::Path::new(file)) => {
            crash_log::start();
            gui::open_file_at_start(std::path::Path::new(file));
            if let Err(e) = gui::launch() { crash_log::fail_dialog(&format!("{e:#}")); return Err(e.into()); }
            return Ok(());
        }
        Some("tui") => {
            ui::launch()?; // terminal console (ratatui)
            return Ok(());
        }
        Some("headless") | Some("serve") => {
            engine_link::serve(engine_link::parse_port(&args), engine_link::parse_token(&args).as_deref());
            return Ok(());
        }
        Some("session") => {
            // Long-lived daemon: boot/attach an engine, hold the TCP link, and
            // process commands appended to a control file (peptide tell) while
            // mirroring engine output to a log (peptide log). The canonical
            // agent workflow for iterating on a character or a conversion fix —
            // send an eval, read the reply, decide the next eval, same match.
            engine_link::session(&args[2..]);
            return Ok(());
        }
        Some("overlay") => {
            // Standalone transparent debugger HUD that floats over the game. Its own
            // process (own window + event loop) so it works from CLI sessions and the GUI
            // alike; tails the session's out.log and renders state + the SCRIPTERR stream.
            overlay::run(&args[2..])?;
            return Ok(());
        }
        Some("tell") => {
            // Queue one command for a running `peptide session`.
            engine_link::tell(&args[2..]);
            return Ok(());
        }
        Some("log") => {
            // Print (or --follow) a running session's mirrored engine output.
            engine_link::log(&args[2..]);
            return Ok(());
        }
        Some("send") => {
            let mut cmd: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "--port" || args[i] == "--token" || args[i] == "--delay" {
                    i += 2;
                    continue;
                }
                cmd = Some(args[i].clone());
                break;
            }
            let cmd = cmd.unwrap_or_else(|| {
                eprintln!("usage: peptide send [--port N] [--token T] \"<command>\"");
                std::process::exit(2);
            });
            engine_link::send_once(engine_link::parse_port(&args), engine_link::parse_token(&args).as_deref(), &cmd);
            return Ok(());
        }
        Some("import") => {
            // an SSF2 package as a project native to SSF2: its structure in the editor's format, its own code kept
            convert::run_cli_as(&args[2..], true)?;
            return Ok(());
        }
        Some("convert") => {
            // Fold-in of the old ssf2_converter binary: run an SSF2 → Fraymakers
            // conversion in-process (the converter is now a library crate).
            convert::run_cli(&args[2..])?;
            return Ok(());
        }
        Some("pack") => {
            pack::pack(&args)?;
            return Ok(());
        }
        Some("trail-save") => {
            // `peptide trail-save <project.fraytools> <edit.json>`: what the viewer's Save writes, from a file
            let edit = args.get(3).and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
            match (args.get(2), edit) {
                (Some(project), Some(edit)) => match trail_view::save(std::path::Path::new(project), &edit) { Ok(f) => println!("saved {f}"), Err(e) => eprintln!("trail-save: {e}") },
                _ => eprintln!("usage: peptide trail-save <project.fraytools> <edit.json>"),
            }
            return Ok(());
        }
        Some("trail-live-start") => {
            // `peptide trail-live-start <project.fraytools> [animation] [file]`: the editor's Live, started as the app starts it
            // (the project built and put in the kept game of the one it is native to); the game stays up for `trail-live` and `tell`
            match args.get(2) {
                Some(project) => {
                    let animation = args.get(3).map(String::as_str).unwrap_or("");
                    let file = args.get(4).map(String::as_str).unwrap_or("");
                    match trail_engine::live_start(std::path::Path::new(project), animation, file, &mut |n| eprintln!("trail-live-start: {n}"), Box::new(|_, _| {})) {
                        Ok(Some(at)) => { trail_engine::live_stop(); println!("live at {at}") }
                        Ok(None) => eprintln!("trail-live-start: cancelled"),
                        Err(e) => eprintln!("trail-live-start: {e}"),
                    }
                }
                None => eprintln!("usage: peptide trail-live-start <project.fraytools> [animation] [file]"),
            }
            return Ok(());
        }
        Some("trail-live") => {
            // `peptide trail-live <content id> <animation> [--respawn] [--dir <session>]`: the running session plays that animation
            let dir = args.iter().position(|a| a == "--dir").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
            match (args.get(2), args.get(3)) {
                (Some(id), Some(animation)) => match trail_engine::live_play(id, animation, args.iter().any(|a| a == "--respawn"), dir.as_deref()) { Ok(t) => println!("{t}"), Err(e) => eprintln!("trail-live: {e}") },
                _ => eprintln!("usage: peptide trail-live <content id> <animation> [--respawn] [--dir <session>]"),
            }
            return Ok(());
        }
        Some("fray-api") => {
            // `peptide fray-api [out.json]`: the api table the code editor completes from
            if let Err(e) = fray_api::cli(&args[2..]) { eprintln!("fray-api: {e}"); }
            return Ok(());
        }
        Some("check") => {
            // `peptide check <project.fraytools>`: what is wrong with a project, one problem a line; exits 1 on an error
            let Some(path) = args.get(2) else { eprintln!("usage: peptide check <project.fraytools>"); std::process::exit(2) };
            let problems = project_check::check(std::path::Path::new(path));
            for p in &problems { println!("{}{}: {}: {}", p.file, p.line.map(|l| format!(":{l}")).unwrap_or_default(), p.level, p.message); }
            if problems.iter().any(|p| p.level == "error") { std::process::exit(1); }
            return Ok(());
        }
        Some("trail-view") => {
            trail_view::cli(&args[2..])?;
            return Ok(());
        }
        Some("injection") | Some("injections") => {
            injections::cmd(&args[2..])?;
            return Ok(());
        }
        Some("ssf2") => {
            // SSF2 engine integration: physics ground-truth, SSF2→FM scaling, quickboot.
            ssf2::run_cli(&args[2..])?;
            return Ok(());
        }
        Some("help") | Some("-h") | Some("--help") => {
            print!("{CLI_HELP}\ndebugger commands, for `tell`:\n{}", interpreter::help_text());
            return Ok(());
        }
        Some(m) if m.starts_with('-') => {
            // a bare flag with no mode word -> default to the UI
            ui::launch()?;
            return Ok(());
        }
        _ => {} // arg1 is a path -> fall through to the bytecode patcher
    }

    // ── Bytecode patcher ───────────────────────────────────────────────────────
    if args.len() < 3 {
        eprintln!("usage: peptide <input.dat> <output.dat> [mode]   (the patcher)");
        eprintln!("       peptide                                   (the console UI)");
        eprintln!("       peptide headless | send \"<cmd>\" | help");
        std::process::exit(2);
    }
    let input = &args[1];
    let output = &args[2];
    let mode = args.get(3).map(|s| s.as_str()).unwrap_or("roundtrip");

    let mut r = BufReader::new(File::open(input)?);
    let mut code = Bytecode::deserialize(&mut r).map_err(|e| anyhow::anyhow!("deserialize: {e:?}"))?;
    eprintln!(
        "loaded: version={} functions={} strings={} types={} globals={}",
        code.version,
        code.functions.len(),
        code.strings.len(),
        code.types.len(),
        code.globals.len()
    );

    match mode {
        "roundtrip" => {}
        "doctor" => {
            // Preflight only: resolve the engine-symbol manifest, print the
            // checklist, and exit. Writes nothing. Run this first against a new
            // Fraymakers build to see exactly what (if anything) the patcher must
            // be re-pointed at. Output arg is ignored (pass `_` or any path).
            run_preflight(&code)?;
            check_installed_content();
            eprintln!("doctor: all critical engine symbols resolved — patcher is compatible with this build");
            report_injection_fit(&code, input)?;
            return Ok(());
        }
        // Every method name the converter EMITS, resolved against the engine that will run it.
        // Twice now a mapping has produced a call nothing answers to, and the failure is silent
        // until the exact frame that runs it: the call dies mid-script and takes the rest of the
        // handler with it, so a combo stops at its first hit and nothing says why. The names come
        // from the converter's own mapping tables; the engine is read at runtime, so nothing about
        // it is written down here.
        // Every field of a type, by name. The stats a piece of content declares have to land on
        // fields this engine actually has, and the honest way to check that is to ask it.
        // Every op of a function, with fields and calls named: how the engine builds a thing is
        // read off the engine, not guessed at from a field table.
        "disasm" => {
            let name = args.get(4).cloned().unwrap_or_default();
            let parent = args.get(5).cloned();
            for (fi, f) in code.functions.iter().enumerate() {
                let fname = s(&code, f.name).to_string();
                let pname = f.parent.and_then(|p| type_name_of(&code, p).map(str::to_string)).unwrap_or_default();
                if (name != "*" && fname != name) || parent.as_deref().is_some_and(|p| !pname.contains(p)) { continue }
                eprintln!("== {pname}.{fname} findex={} regs={}", f.findex.0, f.regs.len());
                if name == "*" { continue }   // a listing only
                for (ri, r) in f.regs.iter().enumerate() {
                    eprintln!("   r{ri}: {} {}", r.0, type_name_of(&code, *r).unwrap_or("-"));
                }
                for (oi, op) in f.ops.iter().enumerate() {
                    let mut line = format!("{op:?}");
                    if let hlbc::opcodes::Opcode::Field { obj, field, .. } | hlbc::opcodes::Opcode::SetField { obj, field, .. } = op {
                        let ty = f.regs[obj.0 as usize];
                        let fname = code.types[ty.0].get_type_obj().and_then(|o| o.fields.get(field.0)).map(|x| s(&code, x.name)).unwrap_or("?");
                        line.push_str(&format!("   ; .{fname}"));
                    }
                    if let hlbc::opcodes::Opcode::Call0 { fun, .. } | hlbc::opcodes::Opcode::Call1 { fun, .. } | hlbc::opcodes::Opcode::Call2 { fun, .. }
                        | hlbc::opcodes::Opcode::Call3 { fun, .. } | hlbc::opcodes::Opcode::Call4 { fun, .. } = op {
                        let callee = code.functions.iter().find(|g| g.findex.0 == fun.0)
                            .map(|g| format!("{}.{}", g.parent.and_then(|p| type_name_of(&code, p)).unwrap_or(""), s(&code, g.name)))
                            .or_else(|| code.natives.iter().find(|n| n.findex.0 == fun.0).map(|n| format!("native {}", s(&code, n.name))))
                            .unwrap_or_default();
                        line.push_str(&format!("   ; {callee}"));
                    }
                    eprintln!("  {oi:4}: {line}");
                }
                let _ = fi;
            }
            return Ok(());
        }
        "fields" => {
            let needle = args.get(4).cloned().unwrap_or_default();
            for (i, t) in code.types.iter().enumerate() {
                let Some(name) = type_name_of(&code, hlbc::types::RefType(i)) else { continue };
                if !name.contains(&needle) { continue }
                let Some(obj) = t.get_type_obj() else { continue };
                if obj.fields.is_empty() { continue }
                let names: Vec<&str> = obj.fields.iter().map(|f| s(&code, f.name)).collect();
                eprintln!("{name} ({}):\n  {}", names.len(), names.join(" "));
            }
            return Ok(());
        }
        "apicheck" => {
            let mut names: std::collections::BTreeSet<String> = Default::default();
            let cmds = ssf2_converter::mappings::api_commands();
            // `.name(` without pulling in a regex crate: a dot, an identifier, an open paren
            let mut note = |t: &str| {
                let b = t.as_bytes();
                for (i, _) in t.match_indices('.') {
                    let mut j = i + 1;
                    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') { j += 1; }
                    if j > i + 1 && j < b.len() && b[j] == b'(' && !b[i + 1].is_ascii_digit() {
                        names.insert(t[i + 1..j].to_string());
                    }
                }
            };
            for r in &cmds.replacements { note(&r.to); }
            for r in &cmds.regex_replacements { note(&r.replacement); }
            // the script TEMPLATES are the other place a method name is authored, and the same
            // mistake there reads as working code until the frame that runs it
            for f in ["character_helpers", "global_helpers", "projectile_helpers"] {
                if let Some(t) = ssf2_converter::mappings::mapping_file_text(
                    &format!("mappings/{f}.toml")) { note(&t); }
            }
            let mut missing: Vec<&String> = names.iter()
                .filter(|n| find_fn(&code, n, None).is_none())
                .collect();
            missing.sort();
            eprintln!("apicheck: {} method names emitted by the mappings, {} not in this engine",
                names.len(), missing.len());
            for m in &missing { eprintln!("  MISSING  {m}"); }
            if !missing.is_empty() {
                eprintln!("a call the engine has no method for dies where it runs and takes the \
                    rest of its handler with it");
            }

            // The engine holding a function of that name somewhere is a weaker
            // question than the one that matters: is it on the api a script is
            // handed? ask the published api (the community reference, or the copy
            // kept from last time); skipped when neither can be had.
            match fray_api::table_json() {
                Ok(defs) => {
                    let mut absent: Vec<&String> = names.iter()
                        .filter(|n| !defs.contains(&format!("\"{}\"", n)))
                        .collect();
                    absent.sort();
                    eprintln!("apicheck: {} of them are not in the public api", absent.len());
                    for m in &absent { eprintln!("  NOT-IN-API  {m}"); }
                    if !absent.is_empty() {
                        eprintln!("a script may only call the api it is handed; a name the \
                            engine has elsewhere still reads as null where the script runs");
                    }
                }
                Err(e) => eprintln!("apicheck: skipping the public-api check: {e}"),
            }
            return Ok(());
        }
        "probe" => {
            let onloaded = find_fn(&code, "onLoaded", Some("fraymakers.Main"))
                .ok_or_else(|| anyhow::anyhow!("fraymakers.Main.onLoaded not found"))?;
            probe_edit(&mut code, onloaded)?
        }
        "inspect" => {
            inspect(&code);
            return Ok(()); // nothing to write
        }
        // print one string constant by index, for reading an embedded script the engine carries
        "str" => {
            let i: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
            eprintln!("{}", code.strings.get(i).map(|s| s.as_str()).unwrap_or(""));
            return Ok(());
        }
        "whoref" => {
            let needle = args.get(4).cloned().unwrap();
            // string indices whose text contains the needle
            let sidxs: Vec<usize> = (0..code.strings.len())
                .filter(|&i| code.strings[i].as_str().contains(&needle))
                .collect();
            eprintln!("strings matching {needle:?}: {sidxs:?}");
            // const-globals initialized to those strings
            let mut gidxs: Vec<usize> = vec![];
            if let Some(consts) = &code.constants {
                for c in consts {
                    if c.fields.first().map(|f| sidxs.contains(f)).unwrap_or(false) {
                        gidxs.push(c.global.0);
                    }
                }
            }
            eprintln!("const-globals for those strings: {gidxs:?}");
            // functions that load those strings (String opcode) or GetGlobal those globals
            for f in &code.functions {
                let hit = f.ops.iter().any(|op| match op {
                    Opcode::String { ptr, .. } => sidxs.contains(&ptr.0),
                    Opcode::GetGlobal { global, .. } => gidxs.contains(&global.0),
                    _ => false,
                });
                if hit {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                    eprintln!("  findex {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "fnnamed" => {
            // every function with this name, and the class it belongs to: `fnnamed <name>`
            let wanted = args.get(4).cloned().unwrap_or_default();
            for f in code.functions.iter().filter(|f| s(&code, f.name) == wanted) {
                let class = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                let argc = fn_sig(&code, f.findex.0).map(|sig| sig.args.len()).unwrap_or(0);
                eprintln!("  findex {:6} {class}::{wanted} argc={argc}", f.findex.0);
            }
            return Ok(());
        }
        "fnsof" => {
            let tname = args.get(4).cloned().unwrap();
            eprintln!("functions with parent == {tname}:");
            for f in &code.functions {
                if f.parent.and_then(|rt| type_name_of(&code, rt)) == Some(tname.as_str()) {
                    let argc = code.types[f.t.0].get_type_fun().map(|tf| tf.args.len()).unwrap_or(0);
                    eprintln!("  findex {:6} name={:?} argc={argc}", f.findex.0, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "fninfo" => {
            let fx: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap();
            let fi = function_index_by_findex(&code, fx).unwrap();
            let f = &code.functions[fi];
            eprintln!("findex {fx}: name={:?} (#{}) parent={:?}",
                s(&code, f.name), f.name.0,
                f.parent.map(|rt| (rt.0, type_name_of(&code, rt).map(|x| x.to_string()))));
            if let Some(tf) = code.types[f.t.0].get_type_fun() {
                let args: Vec<(usize, String)> = tf.args.iter()
                    .map(|a| (a.0, code.types[a.0].get_type_obj().map(|o| s(&code, o.name).to_string()).unwrap_or_else(|| format!("t{}", a.0)))).collect();
                let ret = tf.ret.0;
                let retn = code.types[ret].get_type_obj().map(|o| s(&code, o.name).to_string()).unwrap_or_else(|| format!("t{ret}"));
                eprintln!("  args: {args:?}  ret: ({ret}, {retn:?})");
            }
            return Ok(());
        }
        "dis" => {
            let fx: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap();
            disasm(&code, fx);
            return Ok(());
        }
        "floats" => {
            // print one or more entries of the float constant pool by index
            for a in &args[4..] {
                if let Ok(i) = a.parse::<usize>() {
                    match code.floats.get(i) {
                        Some(f) => eprintln!("  [{i}] = {f}"),
                        None => eprintln!("  [{i}] = <out of range>"),
                    }
                }
            }
            return Ok(());
        }
        "strs" => {
            // print one or more strings by index: `peptide <in> _ strs 24593 24755 …`
            for a in &args[4..] {
                if let Ok(i) = a.parse::<usize>() {
                    if i < code.strings.len() { eprintln!("  [{i}] = {:?}", code.strings[i].as_str()); }
                    else { eprintln!("  [{i}] = <out of range>"); }
                }
            }
            return Ok(());
        }
        "typefields" => {
            let tname = args.get(4).cloned().unwrap();
            // allow "t123" or a bare index to address a type directly
            let direct: Option<usize> = tname.strip_prefix('t').and_then(|n| n.parse().ok())
                .or_else(|| tname.parse().ok());
            match direct.filter(|&i| i < code.types.len()).or_else(|| find_type(&code, &tname)) {
                Some(ti) => {
                    eprintln!("type {ti} = {tname}");
                    let vfields = match &code.types[ti] {
                        hlbc::types::Type::Virtual { fields } => Some(fields),
                        _ => None,
                    };
                    if let Some(o) = code.types[ti].get_type_obj() {
                        for (i, fl) in o.fields.iter().enumerate() {
                            let tn = type_name_of(&code, fl.t)
                                .map(|x| x.to_string())
                                .unwrap_or_else(|| format!("t{}", fl.t.0));
                            eprintln!("  field {i:3}: {:?} : {tn}", s(&code, fl.name));
                        }
                    } else if let Some(fields) = vfields {
                        eprintln!("  (virtual)");
                        for (i, fl) in fields.iter().enumerate() {
                            let tn = type_name_of(&code, fl.t)
                                .map(|x| x.to_string())
                                .unwrap_or_else(|| format!("t{}", fl.t.0));
                            eprintln!("  field {i:3}: {:?} : {tn}", s(&code, fl.name));
                        }
                    } else if let hlbc::types::Type::Enum { constructs, .. } = &code.types[ti] {
                        eprintln!("  (enum, {} constructs)", constructs.len());
                        for (i, c) in constructs.iter().enumerate() {
                            eprintln!("  construct {i:3}: {:?} ({} params)", s(&code, c.name), c.params.len());
                        }
                    } else {
                        eprintln!("  (kind: {:?})", std::mem::discriminant(&code.types[ti]));
                    }
                }
                None => eprintln!("type not found: {tname}"),
            }
            return Ok(());
        }
        "callers" => {
            let target: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap();
            eprintln!("functions that Call*/Closure findex {target}:");
            for f in &code.functions {
                let hit = f.ops.iter().any(|op| match op {
                    Opcode::Call0 { fun, .. } | Opcode::Call1 { fun, .. }
                    | Opcode::Call2 { fun, .. } | Opcode::Call3 { fun, .. }
                    | Opcode::Call4 { fun, .. } | Opcode::CallN { fun, .. }
                    | Opcode::StaticClosure { fun, .. } | Opcode::InstanceClosure { fun, .. } => fun.0 == target,
                    _ => false,
                });
                if hit {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                    eprintln!("  {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "strgrep" => {
            let needle = args.get(4).cloned().unwrap();
            for (i, st) in code.strings.iter().enumerate() {
                if st.as_str().contains(&needle) {
                    eprintln!("  str {i:6}: {:?}", st.as_str());
                }
            }
            return Ok(());
        }
        "opcheck" => {
            // every op whose registers can't hold what it reads or writes (see check_ops)
            let found = check_ops(&code);
            for line in found.iter().take(60) { eprintln!("  {line}"); }
            eprintln!("opcheck: {} op(s) out of step with their registers", found.len());
            return Ok(());
        }
        "digest" => {
            // one line per section that changes only when the section's meaning does: two files
            // that say the same thing digest the same, whatever order their tables were written in
            use std::hash::{Hash, Hasher};
            let digest = |text: &str| { let mut h = std::collections::hash_map::DefaultHasher::new(); text.hash(&mut h); h.finish() };
            let mut types = String::new();
            for t in &code.types {
                match t.get_type_obj() {
                    Some(o) => {
                        let mut binds: Vec<(usize, usize)> = o.bindings.iter().map(|(f, g)| (f.0, g.0)).collect();
                        binds.sort_unstable();
                        types.push_str(&format!("{:?} {:?} {:?} {:?} {:?} {binds:?}\n", o.name, o.super_, o.global, o.own_fields, o.protos));
                    }
                    None => types.push_str(&format!("{t:?}\n")),
                }
            }
            eprintln!("  types      {:016x}", digest(&types));
            eprintln!("  functions  {:016x}", digest(&format!("{:?}", code.functions)));
            eprintln!("  globals    {:016x}", digest(&format!("{:?}", code.globals)));
            eprintln!("  natives    {:016x}", digest(&format!("{:?}", code.natives)));
            eprintln!("  strings    {:016x}", digest(&format!("{:?}", code.strings)));
            eprintln!("  numbers    {:016x}", digest(&format!("{:?} {:?} {:?}", code.ints, code.floats, code.entrypoint)));
            eprintln!("  constants  {:016x}", digest(&format!("{:?}", code.constants)));
            return Ok(());
        }
        "strref" => {
            // which functions load a string holding the given text: `strref <text>`
            let needle = args.get(4).cloned().unwrap_or_default();
            let hits: std::collections::HashSet<usize> = code.strings.iter().enumerate()
                .filter(|(_, x)| x.contains(&needle)).map(|(i, _)| i).collect();
            // a string constant sits in a global whose initializer names the string
            let const_globals: std::collections::HashSet<usize> = code.constants.as_ref().map(|cs| cs.iter()
                .filter(|c| c.fields.iter().any(|f| hits.contains(f))).map(|c| c.global.0).collect()).unwrap_or_default();
            for f in &code.functions {
                for (oi, op) in f.ops.iter().enumerate() {
                    let hit = match op {
                        Opcode::String { ptr, .. } => hits.contains(&ptr.0),
                        Opcode::GetGlobal { global, .. } => const_globals.contains(&global.0),
                        _ => false,
                    };
                    if hit {
                        let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                        eprintln!("  {pn}.{} findex={} op {oi}", s(&code, f.name), f.findex.0);
                    }
                }
            }
            return Ok(());
        }
        "intat" => {
            // the integers at the given places in the constant pool: `intat <n>...`
            for a in args.iter().skip(4) {
                if let Ok(i) = a.parse::<usize>() { eprintln!("  int {i}: {:?}", code.ints.get(i)); }
            }
            return Ok(());
        }
        "fielduse" => {
            // which functions read or write a field of the given name: `fielduse <field>`
            let needle = args.get(4).cloned().unwrap_or_default();
            let named = |t: usize, field: usize| -> bool {
                match &code.types[t] {
                    hlbc::types::Type::Virtual { fields } => fields.get(field).is_some_and(|x| s(&code, x.name) == needle),
                    other => other.get_type_obj().and_then(|o| o.fields.get(field)).is_some_and(|x| s(&code, x.name) == needle),
                }
            };
            for f in &code.functions {
                for (oi, op) in f.ops.iter().enumerate() {
                    let (hit, w) = match op {
                        Opcode::Field { obj, field, .. } => (named(f.regs[obj.0 as usize].0, field.0), "reads"),
                        Opcode::SetField { obj, field, .. } => (named(f.regs[obj.0 as usize].0, field.0), "writes"),
                        Opcode::GetThis { field, .. } => (named(f.regs[0].0, field.0), "reads"),
                        Opcode::SetThis { field, .. } => (named(f.regs[0].0, field.0), "writes"),
                        _ => (false, ""),
                    };
                    if hit {
                        let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                        eprintln!("  {pn}.{} findex={} op {oi} {w}", s(&code, f.name), f.findex.0);
                    }
                }
            }
            return Ok(());
        }
        "fnat" => {
            // what answers to each given function index in THIS build, with its signature
            for a in args.iter().skip(4) {
                let Ok(i) = a.parse::<usize>() else { continue };
                if let Some(f) = code.functions.iter().find(|f| f.findex.0 == i) {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                    eprintln!("  f{i}: {pn}::{}  {}", s(&code, f.name), describe_type(&code, &code.types[f.t.0]));
                } else if let Some(n) = code.natives.iter().find(|n| n.findex.0 == i) {
                    eprintln!("  f{i}: native {}@{}  {}", s(&code, n.lib), s(&code, n.name), describe_type(&code, &code.types[n.t.0]));
                } else {
                    eprintln!("  f{i}: nothing");
                }
            }
            return Ok(());
        }
        "typeat" => {
            // what sits at each given type index in THIS build
            for a in args.iter().skip(4) {
                let Ok(i) = a.trim_start_matches('t').parse::<usize>() else { continue };
                match code.types.get(i) {
                    Some(t) => eprintln!("  t{i}: {}", describe_type(&code, t)),
                    None => eprintln!("  t{i}: (past the end, {} types)", code.types.len()),
                }
            }
            return Ok(());
        }
        "newof" => {
            // find functions that `New` a register of the given type index, and print the
            // op right after (usually the constructor Call) — to locate a class constructor.
            let ti: usize = args.get(4).and_then(|s| s.strip_prefix('t').unwrap_or(s).parse().ok()).unwrap();
            eprintln!("functions with New of type t{ti}:");
            for f in &code.functions {
                for (i, op) in f.ops.iter().enumerate() {
                    if let Opcode::New { dst } = op {
                        if f.regs.get(dst.0 as usize).map(|t| t.0) == Some(ti) {
                            let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                            eprintln!("  fn {:6} {}::{}  @op{i}", f.findex.0, pn, s(&code, f.name));
                            for (k, nop) in f.ops.iter().enumerate().skip(i + 1).take(4) {
                                eprintln!("      op{k}: {nop:?}");
                            }
                        }
                    }
                }
            }
            return Ok(());
        }
        "protos" => {
            // dump a type's vtable protos IN ORDER (proto index = position), with findexes.
            let tname = args.get(4).cloned().unwrap();
            if let Some(ti) = find_type(&code, &tname) {
                if let Some(o) = code.types[ti].get_type_obj() {
                    for (i, p) in o.protos.iter().enumerate() {
                        eprintln!("  proto {i:3} -> findex {:6} {}", p.findex.0, s(&code, p.name));
                    }
                } else { eprintln!("  not an obj type: {tname}"); }
            } else { eprintln!("  type not found: {tname}"); }
            return Ok(());
        }
        "freaders" => {
            // list functions that have a Field read of <type>.<fieldidx> (obj reg typed as <type>).
            let tname = args.get(4).cloned().unwrap();
            let fidx_target: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap();
            let ti = match find_type(&code, &tname) { Some(t) => t, None => { eprintln!("type not found: {tname}"); return Ok(()); } };
            for f in &code.functions {
                // obj-based Field/SetField where the obj reg is the target type
                let obj_match = |op: &Opcode| matches!(op,
                    Opcode::Field { obj, field, .. } | Opcode::SetField { obj, field, .. }
                        if field.0 == fidx_target && f.regs.get(obj.0 as usize).map(|t| t.0) == Some(ti));
                // GetThis/SetThis operate on `this` (reg0) — count them when the fn's parent IS the type
                let parent_is_ti = f.parent.map(|rt| rt.0) == Some(ti);
                let this_match = |op: &Opcode| parent_is_ti && matches!(op,
                    Opcode::GetThis { field, .. } | Opcode::SetThis { field, .. } if field.0 == fidx_target);
                let writes = f.ops.iter().any(|op| matches!(op, Opcode::SetField { obj, field, .. } if field.0==fidx_target && f.regs.get(obj.0 as usize).map(|t| t.0)==Some(ti))
                    || (parent_is_ti && matches!(op, Opcode::SetThis { field, .. } if field.0==fidx_target)));
                if f.ops.iter().any(|op| obj_match(op) || this_match(op)) {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                    let kind = if writes { "W" } else { "R" };
                    eprintln!("  [{kind}] {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "methods" => {
            // list every function whose parent type name contains <needle>
            let needle = args.get(4).cloned().unwrap();
            for f in &code.functions {
                let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                if pn.contains(&needle) {
                    eprintln!("  {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "connect" => {
            // peptide <in> <out> connect <port> <token> [<char> [<stage> [<assist>]]]
            // The socket link + command dispatch (s/t/q/x/c/p) are ALWAYS installed.
            // Providing a CHARACTER triggers HEADLESS fast-boot: skip the Title/menus
            // (the launch screen does nothing) + filter the boot required-load to skip public:: base
            // content, and bake that char (+ optional stage/assist) as the launch default.
            // With NO character the game boots normally (title + full content load) and is
            // just a TCP link — headless does not trigger unless a character is given.
            let port: u16 = args.get(4).and_then(|s| s.parse().ok())
                .ok_or_else(|| anyhow::anyhow!("connect mode needs <port>"))?;
            let token = args.get(5).cloned().unwrap_or_default();
            let char_name = args.get(6).cloned();
            let stage_name = args.get(7).cloned();
            let assist_name = args.get(8).cloned();
            let headless = char_name.is_some();
            // install dir = parent of the boot file, used to build custom/<char>/<char>.fra
            let install_dir = std::path::Path::new(input).parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            // what the engine's own code already gets flagged for is not the patch's doing
            let before = check_ops(&code).len();
            connect_edit(&mut code, port, &token, headless, char_name, stage_name, assist_name, &install_dir)?;
            let after = check_ops(&code);
            if after.len() > before {
                for line in after.iter().take(20) { eprintln!("  {line}"); }
                anyhow::bail!("Error: the patch does not fit this Fraymakers build: {} op(s) would read or write a 
                    register of the wrong type, and the engine would stop as it starts. nothing was written",
                    after.len() - before);
            }
        }
        other => anyhow::bail!("unknown mode: {other}"),
    }

    // every loop the patch wrote gets the marker the engine expects at its head
    let marked = label_loop_heads(&mut code);
    if marked > 0 {
        eprintln!("loop heads: {marked} marked");
    }
    let mut w = BufWriter::new(File::create(output)?);
    code.serialize(&mut w)
        .map_err(|e| anyhow::anyhow!("serialize: {e:?}"))?;
    eprintln!("wrote {output} (mode={mode})");
    Ok(())
}

/// A type written out by what it is (its kind, its name, what it wraps or holds), so two builds
/// can be compared by meaning where their type numbers differ.
fn describe_type(code: &Bytecode, t: &hlbc::types::Type) -> String {
    use hlbc::types::Type as T;
    let short = |r: &hlbc::types::RefType| match code.types.get(r.0) {
        Some(T::Obj(o)) | Some(T::Struct(o)) => s(code, o.name).to_string(),
        Some(T::Enum { name, .. }) | Some(T::Abstract { name }) => s(code, *name).to_string(),
        Some(T::Virtual { fields }) => format!("virtual({})", fields.len()),
        Some(T::Fun(f)) | Some(T::Method(f)) => format!("fun({})", f.args.len()),
        Some(T::Ref(r)) => format!("ref(t{})", r.0),
        Some(T::Null(r)) => format!("null(t{})", r.0),
        Some(other) => format!("{other:?}").to_lowercase(),
        None => "?".into(),
    };
    match t {
        T::Obj(o) | T::Struct(o) => format!("obj {}", s(code, o.name)),
        T::Enum { name, .. } => format!("enum {}", s(code, *name)),
        T::Abstract { name } => format!("abstract {}", s(code, *name)),
        T::Virtual { fields } => format!("virtual {{ {} }}",
            fields.iter().map(|f| format!("{}: {}", s(code, f.name), short(&f.t))).collect::<Vec<_>>().join(", ")),
        T::Fun(f) | T::Method(f) => format!("fun({}) -> {}",
            f.args.iter().map(&short).collect::<Vec<_>>().join(", "), short(&f.ret)),
        T::Ref(r) => format!("ref<{}>", short(r)),
        T::Null(r) => format!("null<{}>", short(r)),
        T::Packed(r) => format!("packed<{}>", short(r)),
        other => format!("{other:?}").to_lowercase(),
    }
}

/// The types every patch needs, by what they are. a build numbers its types in the order its own
/// code first uses them, so the same type sits at a different number from one build to the next
/// (and between the two boot files one install ships); a number written down here would name
/// whatever happens to sit there. each is found in the bytecode being patched, once, before any
/// op is written.
mod ty {
    use super::{find_type, Bytecode};
    use hlbc::types::Type as T;
    use std::sync::OnceLock;

    pub struct Known {
        void: usize, int: usize, float: usize, boolean: usize, type_: usize, dynamic: usize,
        array: usize, string: usize, array_obj: usize, dynobj: usize, interp: usize,
    }
    static KNOWN: OnceLock<Known> = OnceLock::new();

    /// Find them all in `code`. Called at the top of a patch; an engine that lacks one fails
    /// here, by name, instead of running with a register of the wrong type.
    pub fn resolve(code: &Bytecode) -> anyhow::Result<()> {
        let kind = |what: &str, is: fn(&T) -> bool| code.types.iter().position(is)
            .ok_or_else(|| anyhow::anyhow!("this build has no {what} type"));
        let class = |name: &str| find_type(code, name)
            .ok_or_else(|| anyhow::anyhow!("type not found: {name}"));
        let known = Known {
            void: kind("void", |t| matches!(t, T::Void))?,
            int: kind("i32", |t| matches!(t, T::I32))?,
            float: kind("f64", |t| matches!(t, T::F64))?,
            boolean: kind("bool", |t| matches!(t, T::Bool))?,
            type_: kind("type", |t| matches!(t, T::Type))?,
            dynamic: kind("dynamic", |t| matches!(t, T::Dyn))?,
            array: kind("array", |t| matches!(t, T::Array))?,
            dynobj: kind("dynamic object", |t| matches!(t, T::DynObj))?,
            string: class("String")?,
            array_obj: class("hl.types.ArrayObj")?,
            interp: class("hscript.Interp")?,
        };
        let _ = KNOWN.set(known);
        Ok(())
    }

    fn known() -> &'static Known {
        KNOWN.get().expect("ty::resolve runs before any patch")
    }
    pub fn void() -> usize { known().void }
    pub fn int() -> usize { known().int }
    pub fn float() -> usize { known().float }
    pub fn boolean() -> usize { known().boolean }
    pub fn type_() -> usize { known().type_ }
    pub fn dynamic() -> usize { known().dynamic }
    pub fn array() -> usize { known().array }
    pub fn string() -> usize { known().string }
    pub fn array_obj() -> usize { known().array_obj }
    pub fn dynobj() -> usize { known().dynobj }
    pub fn interp() -> usize { known().interp }
}

/// The type index of a function's `n`th argument (a method's `this` is argument 0).
fn fn_arg_type(code: &Bytecode, findex: usize, n: usize) -> anyhow::Result<usize> {
    fn_sig(code, findex)?.args.get(n).map(|t| t.0)
        .ok_or_else(|| anyhow::anyhow!("{} takes no argument {n}", fn_label(code, findex)))
}

/// The type index a function returns.
fn fn_ret_type(code: &Bytecode, findex: usize) -> anyhow::Result<usize> {
    Ok(fn_sig(code, findex)?.ret.0)
}

fn fn_sig(code: &Bytecode, findex: usize) -> anyhow::Result<&hlbc::types::TypeFun> {
    let t = code.functions.iter().find(|f| f.findex.0 == findex).map(|f| f.t)
        .or_else(|| code.natives.iter().find(|n| n.findex.0 == findex).map(|n| n.t))
        .ok_or_else(|| anyhow::anyhow!("no function {findex}"))?;
    match code.types.get(t.0) {
        Some(hlbc::types::Type::Fun(sig) | hlbc::types::Type::Method(sig)) => Ok(sig),
        _ => anyhow::bail!("function {findex} has no signature"),
    }
}

/// The one function no class owns that takes exactly `args` and returns `ret`. the array
/// wrapper's own helpers are compiled without a class to find them under, so they are found by
/// what they take and give back; more than one answer is an error, never a guess.
fn find_free_fn(code: &Bytecode, what: &str, args: &[usize], ret: usize) -> anyhow::Result<usize> {
    let mut hits = code.functions.iter().filter(|f| f.parent.is_none()).filter(|f| {
        matches!(code.types.get(f.t.0), Some(hlbc::types::Type::Fun(sig))
            if sig.ret.0 == ret && sig.args.iter().map(|a| a.0).eq(args.iter().copied()))
    }).map(|f| f.findex.0);
    let first = hits.next().ok_or_else(|| anyhow::anyhow!("{what}: no function of that shape"))?;
    anyhow::ensure!(hits.next().is_none(), "{what}: more than one function of that shape");
    Ok(first)
}

/// The constructor a build calls on a fresh object of type `t`, read off the engine's own code:
/// the call that takes the new object straight after it is made. for a class whose constructor
/// has no name to find it by.
fn find_ctor_of(code: &Bytecode, what: &str, t: usize) -> anyhow::Result<usize> {
    for f in &code.functions {
        for pair in f.ops.windows(2) {
            let (Opcode::New { dst }, Opcode::Call1 { fun, arg0, .. }) = (&pair[0], &pair[1]) else { continue };
            if arg0 == dst && f.regs.get(dst.0 as usize).map(|r| r.0) == Some(t) { return Ok(fun.0); }
        }
    }
    anyhow::bail!("{what}: nothing in this build makes one")
}

/// The type of a named field of a structural (field-list) type.
fn virtual_field_type(code: &Bytecode, t: usize, field: &str) -> anyhow::Result<usize> {
    match code.types.get(t) {
        Some(hlbc::types::Type::Virtual { fields }) => fields.iter().find(|f| s(code, f.name) == field).map(|f| f.t.0)
            .ok_or_else(|| anyhow::anyhow!("t{t} has no field {field}")),
        _ => anyhow::bail!("t{t} is not a field-list type (looking for {field})"),
    }
}

/// Ops whose registers can't hold what the op reads or writes: an object made in a register that
/// isn't an object's, a field read off something with no such field, a call handed the wrong
/// number of arguments or a value of another size. the engine checks none of this as it loads; it
/// stops (or reads past a value) on the first one it compiles. run over a patched file, it turns
/// a patch that doesn't fit the build into a message that says where.
fn check_ops(code: &Bytecode) -> Vec<String> {
    use hlbc::types::{RefFun, RefType, Type as T};
    // how a value of a type is held: its width, and whether it is a float
    let held = |t: RefType| match code.types.get(t.0) {
        Some(T::Void) => 0u8,
        Some(T::UI8 | T::Bool) => 1,
        Some(T::UI16) => 2,
        Some(T::I32) => 3,
        Some(T::I64) => 4,
        Some(T::F32) => 5,
        Some(T::F64) => 6,
        Some(_) => 7, // a pointer
        None => 255,
    };
    let sig_of: std::collections::HashMap<usize, &hlbc::types::TypeFun> = code.functions.iter().map(|f| (f.findex.0, f.t))
        .chain(code.natives.iter().map(|n| (n.findex.0, n.t)))
        .filter_map(|(i, t)| match code.types.get(t.0) { Some(T::Fun(s) | T::Method(s)) => Some((i, s)), _ => None })
        .collect();
    let mut out = Vec::new();
    for f in &code.functions {
        let reg = |r: &Reg| f.regs.get(r.0 as usize).copied();
        let mut flag = |i: usize, why: String| {
            let pn = f.parent.and_then(|rt| type_name_of(code, rt)).unwrap_or("");
            out.push(format!("fn {} {pn}::{} op{i}: {why}", f.findex.0, s(code, f.name)));
        };
        let name = |t: RefType| code.types.get(t.0).map(|x| describe_type(code, x)).unwrap_or_else(|| format!("t{} (no such type)", t.0));
        for (i, op) in f.ops.iter().enumerate() {
            let call = |fun: &RefFun, dst: &Reg, args: &[&Reg]| -> Option<String> {
                let sig = sig_of.get(&fun.0)?;
                // fewer than it takes leaves the rest unset, which the engine runs (a trailing
                // optional argument); more than it takes has nowhere to go
                if args.len() > sig.args.len() {
                    return Some(format!("call of f{} with {} argument(s), it takes {}", fun.0, args.len(), sig.args.len()));
                }
                for (k, (a, want)) in args.iter().zip(&sig.args).enumerate() {
                    let Some(have) = reg(a) else { return Some(format!("argument {k} is r{}, past the function's registers", a.0)) };
                    if held(have) != held(*want) {
                        return Some(format!("call of f{} argument {k}: r{} is {}, it takes {}", fun.0, a.0, name(have), name(*want)));
                    }
                }
                // a result kept in a void register is a result thrown away
                let have = reg(dst)?;
                (held(sig.ret) != 0 && held(have) != 0 && held(have) != held(sig.ret))
                    .then(|| format!("call of f{} gives {}, kept in r{} which is {}", fun.0, name(sig.ret), dst.0, name(have)))
            };
            let why = match op {
                Opcode::New { dst } => match reg(dst) {
                    None => Some(format!("new into r{}, past the function's registers", dst.0)),
                    Some(t) => (!matches!(code.types.get(t.0), Some(T::Obj(_) | T::Struct(_) | T::DynObj | T::Virtual { .. })))
                        .then(|| format!("new into r{}, which is {}", dst.0, name(t))),
                },
                Opcode::Field { dst, obj, field } | Opcode::SetField { obj, field, src: dst } => match (reg(obj), reg(dst)) {
                    (Some(ot), Some(vt)) => {
                        let ft = match code.types.get(ot.0) {
                            Some(T::Obj(o) | T::Struct(o)) => o.fields.get(field.0).map(|x| x.t),
                            Some(T::Virtual { fields }) => fields.get(field.0).map(|x| x.t),
                            _ => None,
                        };
                        match ft {
                            None => Some(format!("field {} of r{}, which is {}", field.0, obj.0, name(ot))),
                            Some(ft) => (held(ft) != held(vt))
                                .then(|| format!("field {} of r{} is {}, moved through r{} which is {}", field.0, obj.0, name(ft), dst.0, name(vt))),
                        }
                    }
                    _ => Some("a field op on a register past the function's own".to_string()),
                },
                Opcode::GetGlobal { dst, global } | Opcode::SetGlobal { global, src: dst } => match (code.globals.get(global.0), reg(dst)) {
                    (Some(gt), Some(vt)) => (held(*gt) != held(vt))
                        .then(|| format!("global {} is {}, moved through r{} which is {}", global.0, name(*gt), dst.0, name(vt))),
                    _ => Some(format!("global {} or r{} does not exist", global.0, dst.0)),
                },
                Opcode::Call0 { dst, fun } => call(fun, dst, &[]),
                Opcode::Call1 { dst, fun, arg0 } => call(fun, dst, &[arg0]),
                Opcode::Call2 { dst, fun, arg0, arg1 } => call(fun, dst, &[arg0, arg1]),
                Opcode::Call3 { dst, fun, arg0, arg1, arg2 } => call(fun, dst, &[arg0, arg1, arg2]),
                Opcode::Call4 { dst, fun, arg0, arg1, arg2, arg3 } => call(fun, dst, &[arg0, arg1, arg2, arg3]),
                Opcode::CallN { dst, fun, args } => call(fun, dst, &args.iter().collect::<Vec<_>>()),
                _ => None,
            };
            if let Some(why) = why { flag(i, why); }
        }
    }
    out
}

/// Find the index into `code.functions` of the function whose findex == target.
fn function_index_by_findex(code: &Bytecode, findex: usize) -> Option<usize> {
    code.functions.iter().position(|f| f.findex.0 == findex)
}

// ---- name-based symbol resolver (robust across engine versions) -------------

fn s(code: &Bytecode, r: hlbc::types::RefString) -> &str {
    code.strings[r.0].as_str()
}

/// Type index of an Obj/Struct class by its fully-qualified name.
fn find_type(code: &Bytecode, name: &str) -> Option<usize> {
    (0..code.types.len()).find(|&i| {
        code.types[i]
            .get_type_obj()
            .map(|o| s(code, o.name) == name)
            .unwrap_or(false)
    })
}

/// Absolute field index (hierarchy-inclusive) of `field` within Obj type `tidx`.
fn find_field(code: &Bytecode, tidx: usize, field: &str) -> Option<usize> {
    code.types[tidx]
        .get_type_obj()
        .and_then(|o| o.fields.iter().position(|f| s(code, f.name) == field))
}

/// findex of a native function by name (natives live in a separate pool).
fn find_native(code: &Bytecode, name: &str) -> Option<usize> {
    code.natives
        .iter()
        .find(|n| s(code, n.name) == name)
        .map(|n| n.findex.0)
}

fn type_name_of(code: &Bytecode, rt: hlbc::types::RefType) -> Option<&str> {
    code.types
        .get(rt.0)
        .and_then(|t| t.get_type_obj())
        .map(|o| s(code, o.name))
}

/// Global-table index of a class's statics object, by the class's (`$`-prefixed)
/// statics type name. Engine recompiles renumber the global table, so a statics
/// object that used to sit at a pinned index must be found by its type instead.
fn find_statics_global(code: &Bytecode, statics_type_name: &str) -> Option<usize> {
    let t = find_type(code, statics_type_name)?;
    code.globals.iter().position(|g| g.0 == t)
}

/// findex of a function by short name, optionally constrained to a parent type.
fn find_fn(code: &Bytecode, name: &str, parent: Option<&str>) -> Option<usize> {
    code.functions
        .iter()
        .find(|f| {
            s(code, f.name) == name
                && match parent {
                    None => true,
                    Some(p) => f.parent.and_then(|rt| type_name_of(code, rt)) == Some(p),
                }
        })
        .map(|f| f.findex.0)
}

/// List a class's methods (proto names + findexes) — handy for discovery.
fn list_methods(code: &Bytecode, type_name: &str) {
    if let Some(ti) = find_type(code, type_name) {
        if let Some(o) = code.types[ti].get_type_obj() {
            eprintln!("  methods of {type_name} (type {ti}):");
            for p in &o.protos {
                eprintln!("    {} -> findex {}", s(code, p.name), p.findex.0);
            }
        }
    } else {
        eprintln!("  TYPE NOT FOUND: {type_name}");
    }
}

/// Human label for a findex: "Parent::name@findex" (or native).
fn fn_label(code: &Bytecode, findex: usize) -> String {
    if let Some(fi) = function_index_by_findex(code, findex) {
        let f = &code.functions[fi];
        let pn = f.parent.and_then(|rt| type_name_of(code, rt)).unwrap_or("?");
        return format!("{pn}::{}@{findex}", s(code, f.name));
    }
    if let Some(n) = code.natives.iter().find(|n| n.findex.0 == findex) {
        return format!("native {}.{}@{findex}", s(code, n.lib), s(code, n.name));
    }
    format!("?@{findex}")
}

/// Disassemble a function by findex, annotating call targets, fields, strings,
/// globals and the function's own register types / arg signature.
fn disasm(code: &Bytecode, findex: usize) {
    let Some(fi) = function_index_by_findex(code, findex) else {
        eprintln!("no function with findex {findex}");
        return;
    };
    let f = &code.functions[fi];
    let pn = f.parent.and_then(|rt| type_name_of(code, rt)).unwrap_or("?");
    eprintln!("== {pn}::{}@{findex} (fn #{fi}) ==", s(code, f.name));
    // register types
    for (i, r) in f.regs.iter().enumerate() {
        let tn = type_name_of(code, *r)
            .map(|x| x.to_string())
            .unwrap_or_else(|| format!("t{}", r.0));
        eprintln!("   reg{i}: {tn}");
    }
    let field_name = |rt: hlbc::types::RefType, idx: usize| -> String {
        // walk obj fields (flattened) — best-effort name lookup
        code.types
            .get(rt.0)
            .and_then(|t| t.get_type_obj())
            .and_then(|o| o.fields.get(idx).map(|fl| s(code, fl.name).to_string()))
            .unwrap_or_else(|| format!("#{idx}"))
    };
    for (i, op) in f.ops.iter().enumerate() {
        let mut note = String::new();
        match op {
            Opcode::Call0 { fun, .. }
            | Opcode::Call1 { fun, .. }
            | Opcode::Call2 { fun, .. }
            | Opcode::Call3 { fun, .. }
            | Opcode::Call4 { fun, .. }
            | Opcode::CallN { fun, .. } => note = format!("  ; {}", fn_label(code, fun.0)),
            Opcode::CallMethod { field, .. } | Opcode::CallThis { field, .. } => {
                note = format!("  ; method proto #{}", field.0)
            }
            Opcode::Field { obj, field, .. } | Opcode::SetField { obj, field, .. } => {
                let rt = f.regs.get(obj.0 as usize).copied();
                if let Some(rt) = rt {
                    note = format!("  ; .{} (of {})", field_name(rt, field.0),
                        type_name_of(code, rt).unwrap_or("?"));
                }
            }
            Opcode::String { ptr, .. } => {
                note = format!("  ; {:?}", code.strings[ptr.0].as_str())
            }
            Opcode::Int { ptr, .. } => note = format!("  ; ={}", code.ints[ptr.0]),
            Opcode::GetGlobal { global, .. } | Opcode::SetGlobal { global, .. } => {
                // is it a const string global?
                if let Some(consts) = &code.constants {
                    if let Some(c) = consts.iter().find(|c| c.global.0 == global.0) {
                        if let Some(&sidx) = c.fields.first() {
                            note = format!("  ; const str {:?}", code.strings[sidx].as_str());
                        }
                    }
                }
            }
            Opcode::Type { ty, .. } => {
                note = format!("  ; type {}", type_name_of(code, *ty)
                    .map(|x| x.to_string()).unwrap_or_else(|| format!("t{}", ty.0)))
            }
            Opcode::DynGet { field, .. } | Opcode::DynSet { field, .. } => {
                note = format!("  ; dynfield str {:?}", code.strings[field.0].as_str())
            }
            _ => {}
        }
        let lineinfo = f.debug_info.as_ref()
            .and_then(|d| d.get(i))
            .map(|(file, line)| {
                let fname = code.debug_files.as_ref()
                    .and_then(|files| files.get(*file))
                    .map(|s| s.as_str())
                    .unwrap_or("?");
                format!("  @{fname}:{line}")
            })
            .unwrap_or_default();
        eprintln!("  {i:4}:{lineinfo} {op:?}{note}");
    }
}

/// Print resolutions for everything the injection needs (validates the resolver).
fn inspect(code: &Bytecode) {
    let t = |n: &str| match find_type(code, n) {
        Some(i) => format!("type {i}"),
        None => "MISSING".into(),
    };
    let f = |n: &str, p: Option<&str>| match find_fn(code, n, p) {
        Some(i) => format!("findex {i}"),
        None => "MISSING".into(),
    };
    let fld = |tn: &str, fnm: &str| match find_type(code, tn).and_then(|ti| find_field(code, ti, fnm)) {
        Some(i) => format!("field {i}"),
        None => "MISSING".into(),
    };

    eprintln!("== TYPES ==");
    for n in [
        "sys.net.Socket",
        "sys.net.Host",
        "sys.net._Socket.SocketOutput",
        "sys.net._Socket.SocketInput",
        "String",
        "haxe.io.Bytes",
        "fraymakers.core.FraymakersMatchSettings",
        "pxf.core.MatchSettings",
    ] {
        eprintln!("  {n:50} {}", t(n));
    }

    eprintln!("== FUNCTIONS ==");
    for (n, p) in [
        ("__constructor__", Some("sys.net.Socket")),
        ("connect", Some("sys.net.Socket")),
        ("setBlocking", Some("sys.net.Socket")),
        ("__constructor__", Some("sys.net.Host")),
        ("ofString", Some("haxe.io.Bytes")),
        ("startMatch", None),
        ("createMatchSettings", None),
        ("createMatchSettingsConfig", None),
        ("onLoaded", Some("fraymakers.Main")),
        ("update", Some("fraymakers.Main")),
    ] {
        eprintln!("  {n:22} parent={p:?} -> {}", f(n, p));
    }

    eprintln!("== FIELDS ==");
    for (tn, fnm) in [
        ("sys.net.Socket", "output"),
        ("sys.net.Socket", "input"),
        ("pxf.core.MatchSettings", "matchConfig"),
        ("pxf.core.MatchSettings", "playerConfigs"),
    ] {
        eprintln!("  {tn}.{fnm:16} {}", fld(tn, fnm));
    }

    eprintln!("== METHODS (string-write candidates) ==");
    list_methods(code, "sys.net._Socket.SocketOutput");
    list_methods(code, "haxe.io.Output");
}

// ---- edit helpers -----------------------------------------------------------

fn add_string(code: &mut Bytecode, val: &str) -> usize {
    let i = code.strings.len();
    code.strings.push(hlbc::Str::from(val));
    i
}

/// Create a real `String` *object* constant and return its GLOBAL index.
/// HL's `String` opcode only yields raw bytes — actual String objects come from
/// constant-initialized globals: ConstantDef{global, fields:[strPoolIdx, intPoolIdxOfLen]}.
/// GetGlobal on the returned index yields a usable String (valid .bytes/.length).
fn add_string_const(code: &mut Bytecode, val: &str) -> usize {
    let str_idx = add_string(code, val);
    let len_idx = add_int(code, val.chars().count() as i32);
    let g_idx = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::string())); // String
    code.constants
        .get_or_insert_with(Vec::new)
        .push(hlbc::types::ConstantDef {
            global: hlbc::types::RefGlobal(g_idx),
            fields: vec![str_idx, len_idx],
        });
    g_idx
}

// Fraymakers multiplayer: extra players (parts[4..]) join the live match one per frame,
// once the match exists. each player's config comes from the engine's own factory, so it
// is built the way the game builds one (see docs/ENGINE_INTERNALS.local.md).
const FM_MULTIPLAYER: bool = true;

fn add_int(code: &mut Bytecode, val: i32) -> usize {
    // Reuse if already present (ints pool is small-ish); else append.
    if let Some(i) = code.ints.iter().position(|&x| x == val) {
        return i;
    }
    let i = code.ints.len();
    code.ints.push(val);
    i
}


// ---- headless match settings (data-file driven) -----------------------------

/// The peptide crate's source dir, captured at compile time. Used ONLY to
/// *locate* runtime asset files (commands.hsx, match_settings.conf,
/// peptide_ui.html) in a dev/source checkout — never to embed their content.
const PEPTIDE_CRATE_DIR: &str = env!("CARGO_MANIFEST_DIR");

/// Candidate locations for a peptide runtime asset file (e.g. `commands.hsx`),
/// tried in order. The first that exists wins. Resolution:
///   0. `$PEPTIDE_MATCH_SETTINGS` (match_settings.conf only — explicit file path)
///   1. `$PEPTIDE_ASSET_DIR/<rel>` (explicit override dir)
///   2. cwd-relative (`./<rel>`)
///   3. the packaged layout: a `data/` subfolder next to the binary (`<exe-dir>/data/<rel>`)
///   4. legacy packaged layout: directly next to the binary (`<exe-dir>/<rel>`)
///   5. `<exe-dir>/../../<rel>` (a `target/<profile>/<bin>` dev build → repo root)
///   6. the peptide crate's source dir (`PEPTIDE_CRATE_DIR/<rel>` — source checkout)
fn asset_candidate_paths(rel: &str) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    // File-specific override (highest priority): `$PEPTIDE_MATCH_SETTINGS` points a full
    // match_settings.conf path, the way the conf header documents — so you can iterate match
    // rules without editing the tracked default or the cwd copy.
    if rel == "match_settings.conf" {
        if let Ok(file) = std::env::var("PEPTIDE_MATCH_SETTINGS") {
            paths.push(std::path::PathBuf::from(file));
        }
    }
    if let Ok(dir) = std::env::var("PEPTIDE_ASSET_DIR") {
        paths.push(std::path::PathBuf::from(dir).join(rel));
    }
    paths.push(std::path::PathBuf::from(rel));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join("data").join(rel)); // packaged: <exe-dir>/data/<rel>
            paths.push(dir.join(rel));              // legacy: directly next to the binary
            if let Some(up) = dir.parent().and_then(|p| p.parent()) {
                paths.push(up.join(rel));
            }
        }
    }
    paths.push(std::path::PathBuf::from(PEPTIDE_CRATE_DIR).join(rel));
    // peptide_ui.html lives under src/ in the source tree (commands.hsx and
    // match_settings.conf are at the crate root); cover both in a dev checkout.
    paths.push(std::path::PathBuf::from(PEPTIDE_CRATE_DIR).join("src").join(rel));
    paths
}

/// Read a peptide runtime asset file from disk (no compiled-in fallback). Panics
/// with the list of locations tried if it's missing — the asset files ship next
/// to the binary, so a missing one is a hard, loud error rather than a silent
/// stale-content bug.
/// A folder that ships with Peptide, found where `read_asset` finds a file.
pub(crate) fn asset_dir(rel: &str) -> Option<std::path::PathBuf> {
    asset_candidate_paths(rel).into_iter().find(|path| path.is_dir())
}

pub(crate) fn read_asset(rel: &str) -> String {
    if rel == "peptide_ui.html" {
        if let Some(ui_dir) = asset_dir("ui") {
            let part = |name: &str| {
                let p = ui_dir.join(name);
                std::fs::read_to_string(&p)
                    .unwrap_or_else(|e| panic!("peptide UI partial {} missing: {e}", p.display()))
            };
            eprintln!("peptide: loaded UI partials from {}", ui_dir.display());
            return format!(
                "{}<style>\n{}</style>\n</head>\n{}<script>\n{}{}{}{}{}</script>\n</body>\n</html>\n",
                part("head.html"),
                part("styles.css"),
                part("body.html"),
                part("dock_glass.js"),
                part("project_palette.js"),
                part("editor.js"),
                part("script_editor.js"),
                part("app.js"),
            );
        }
    }
    let tried = asset_candidate_paths(rel);
    for path in &tried {
        if let Ok(text) = std::fs::read_to_string(path) {
            eprintln!("peptide: loaded asset {}", path.display());
            return text;
        }
    }
    panic!(
        "peptide asset {rel:?} not found. Tried:\n{}\n\
         Ship it next to the binary, run from the repo, or set PEPTIDE_ASSET_DIR.",
        tried.iter().map(|p| format!("  - {}", p.display())).collect::<Vec<_>>().join("\n")
    );
}

/// Resolve the Fraymakers-side match settings from the SHARED source of truth
/// (`crate::interpreter::load_match_settings`, parsing the same
/// `match_settings.conf` SSF2 reads), so both engines spawn the same match.
/// All config *logic/values* live in interpreter.rs; the `s` bytecode merely
/// bakes these constants into the match settings it starts the match with.
/// Returns the full struct; the builder maps each field onto the engine's own
/// settings (lives, time, item frequency, damage ratio, start damage, size ratio,
/// team attack). Stamina has no FM equivalent and is a no-op here (mirror
/// of assists being a no-op on SSF2).
fn load_match_settings() -> crate::interpreter::MatchSettings {
    crate::interpreter::load_match_settings()
}

fn require_type(code: &Bytecode, name: &str) -> anyhow::Result<usize> {
    find_type(code, name).ok_or_else(|| anyhow::anyhow!("type not found: {name}"))
}
fn require_fn(code: &Bytecode, name: &str, parent: Option<&str>) -> anyhow::Result<usize> {
    find_fn(code, name, parent).ok_or_else(|| anyhow::anyhow!("fn not found: {name} parent={parent:?}"))
}
fn require_field(code: &Bytecode, tname: &str, fname: &str) -> anyhow::Result<usize> {
    let ti = require_type(code, tname)?;
    find_field(code, ti, fname).ok_or_else(|| anyhow::anyhow!("field not found: {tname}.{fname}"))
}
/// a field's index and the type it holds, so a register can be made to receive it
fn require_field_typed(code: &Bytecode, tname: &str, fname: &str) -> anyhow::Result<(usize, usize)> {
    let ti = require_type(code, tname)?;
    let fi = find_field(code, ti, fname).ok_or_else(|| anyhow::anyhow!("field not found: {tname}.{fname}"))?;
    let ty = code.types[ti].get_type_obj().map(|o| o.fields[fi].t.0)
        .ok_or_else(|| anyhow::anyhow!("no object type: {tname}"))?;
    Ok((fi, ty))
}

/// Resolve every entry in `manifest::MANIFEST` against a loaded bytecode, using the
/// SAME read-only resolvers the real patch uses (so the doctor can never disagree
/// with `connect_edit` about whether a symbol exists). Renders a live progress bar
/// when stderr is a TTY. Returns one `SymStatus` per symbol.
fn doctor(code: &Bytecode) -> Vec<manifest::SymStatus> {
    use manifest::{Kind, MANIFEST};
    let total = MANIFEST.len();
    let tty = manifest::is_tty();
    let mut out = Vec::with_capacity(total);
    for (i, sym) in MANIFEST.iter().enumerate() {
        let label = sym.label();
        // TTY -> in-place live bar; non-TTY (e.g. spawned by the GUI/TUI boot) ->
        // machine-parseable lines the parent captures to drive its own progress bar.
        if tty {
            manifest::render_live(i, total, &label);
        } else {
            manifest::emit_machine_progress(i, total, &label);
        }
        let resolved = match sym.kind {
            Kind::Fn => find_fn(code, sym.name, sym.parent),
            Kind::Native => find_native(code, sym.name),
            Kind::Type => find_type(code, sym.name),
            Kind::Field => sym
                .parent
                .and_then(|p| find_type(code, p))
                .and_then(|ti| find_field(code, ti, sym.name)),
        };
        out.push(manifest::SymStatus {
            group: sym.group,
            label,
            why: sym.why,
            critical: sym.critical,
            resolved,
        });
    }
    if tty {
        manifest::render_live(total, total, "done");
        manifest::clear_live();
    } else {
        manifest::emit_machine_progress(total, total, "done");
    }
    out
}

/// Run the manifest preflight, print the checklist, and ABORT if any critical
/// engine symbol is missing — so a layout change in a new Fraymakers build fails
/// loudly here, BEFORE any opcode is mutated, instead of silently corrupting the
/// patched binary. Called at the top of `connect_edit` and by the `doctor` mode.
/// Custom content that will take the ENGINE down, not just itself. The engine reads every mod in
/// `custom/` while it preloads a match, so one folder that announces itself with a `meta.json` and
/// then has no `.fra` beside it is a resource with nothing in it: the preload walks into it and the
/// whole boot dies, on every stage and every character, including ones with no connection to it.
/// Cheap to check and miserable to diagnose from the crash, which names only the engine's own
/// resource code.
fn check_installed_content() {
    // a real name, then step back up: joining an empty one leaves a trailing separator, and
    // `parent()` on that walks past custom/ entirely
    let Some(custom) = crate::platform::fraymakers_custom_dir("_peptide_probe")
        .and_then(|p| p.parent().map(|q| q.to_path_buf())) else { return };
    let Ok(rd) = std::fs::read_dir(&custom) else { return };
    let mut bad = Vec::new();
    for e in rd.flatten() {
        let d = e.path();
        if !d.is_dir() { continue; }
        let Some(name) = d.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if !d.join("meta.json").exists() { continue; }
        // the build lands either inside the folder or as its sibling, and either is fine
        let inside = std::fs::read_dir(&d).map(|r| r.flatten()
            .any(|f| f.path().extension().is_some_and(|x| x == "fra"))).unwrap_or(false);
        if inside || custom.join(format!("{name}.fra")).exists() { continue; }
        bad.push(name);
    }
    if bad.is_empty() {
        eprintln!("doctor: installed custom content looks loadable");
        return;
    }
    eprintln!("doctor: {} custom mod(s) declare themselves with no build to load, which crashes \
        EVERY match this engine starts (the crash names the engine's resource code, not the mod):",
        bad.len());
    for b in &bad { eprintln!("    {}  ({})", b, custom.join(b).display()); }
    eprintln!("  move them out of custom/ (or publish a .fra into them) and the engine boots again");
}

fn run_preflight(code: &Bytecode) -> anyhow::Result<()> {
    let statuses = doctor(code);
    manifest::render_report(
        &statuses,
        &format!("Peptide preflight — Fraymakers bytecode v{}", code.version),
    );
    let (ok, miss_crit, warn) = manifest::summarize(&statuses);
    if !manifest::is_tty() {
        manifest::emit_machine_result(ok, miss_crit, warn);
    }
    if miss_crit > 0 {
        anyhow::bail!(
            "preflight: {miss_crit} critical engine symbol(s) missing — this Fraymakers \
             build is not compatible with the current patcher (see the checklist above \
             and DEVELOPMENT.md 'Surviving Fraymakers updates')"
        );
    }
    Ok(())
}

/// Insert `ops` at the front of function `fidx`, keeping debug_info length in
/// sync and clearing the (now stale) assigns table. Front insertion is safe for
/// HL's relative jumps (source and target shift together).
fn insert_ops_front(f: &mut hlbc::types::Function, ops: Vec<Opcode>) {
    let n = ops.len();
    for (i, op) in ops.into_iter().enumerate() {
        f.ops.insert(i, op);
    }
    if let Some(dbg) = f.debug_info.as_mut() {
        let first = dbg.first().copied().unwrap_or((0, 0));
        for _ in 0..n {
            dbg.insert(0, first);
        }
    }
    // IMPORTANT: the `assigns` (debug var-name -> op-index) table must stay
    // `Some` — HL always reads its count when debug info is present, so setting
    // it to None desyncs the stream ("Negative index" on load). Just shift the
    // op-indices to account for the prepended ops.
    if let Some(assigns) = f.assigns.as_mut() {
        for (_name, pos) in assigns.iter_mut() {
            *pos += n;
        }
    }
}

/// Append registers of the given type indices; returns the index of the first.

/// A field's index together with the TYPE it holds, so a register can be allocated for it.
///
/// HL registers are typed. Reading a field into an arbitrary spare register does not fail -- it
/// yields whatever that register was declared to hold, so the value identifies as the wrong class
/// and dies on first touch, which reads like a dispatch or engine problem rather than a register
/// mistake. That cost four separate debugging passes in one sitting.
///
/// Field resolution and register allocation cannot happen in one call here: taking the function to
/// add a register borrows the bytecode mutably. So this returns the field's type index, and the
/// allocation site uses it instead of picking a register and hoping.
fn field_and_type(code: &Bytecode, type_name: &str, field: &str) -> anyhow::Result<(usize, usize)> {
    let ti = require_type(code, type_name)?;
    let idx = find_field(code, ti, field)
        .ok_or_else(|| anyhow::anyhow!("field not found: {type_name}.{field}"))?;
    let ft = code.types[ti].get_type_obj()
        .and_then(|o| o.fields.get(idx))
        .map(|fl| fl.t.0)
        .ok_or_else(|| anyhow::anyhow!("field type missing: {type_name}.{field}"))?;
    Ok((idx, ft))
}

/// One hop of a guarded field walk: which field to read, and the typed register to read it into.
struct Hop {
    field: usize,
    reg: Reg,
}

/// Emit `out = <root>.f1.f2…` as a Dynamic, or null if ANY hop is null, and patch every guard to
/// land on the same join point.
///
/// This walk appears more than twenty times in the injector, and each copy hand-computes its own
/// jump offsets. One wrong offset is a wrong branch target in live engine code, which is the worst
/// failure mode in this file, so the arithmetic lives here once.
fn emit_guarded_chain(
    ops: &mut Vec<Opcode>,
    root: Reg,
    out_dyn: Reg,
    hops: &[Hop],
) {
    ops.push(Opcode::Null { dst: out_dyn });
    let mut guards: Vec<usize> = Vec::with_capacity(hops.len() + 1);
    guards.push(ops.len());
    ops.push(Opcode::JNull { reg: root, offset: 0 });
    let mut obj = root;
    for (i, hop) in hops.iter().enumerate() {
        ops.push(Opcode::Field { dst: hop.reg, obj, field: hlbc::types::RefField(hop.field) });
        // the LAST hop's null-check doubles as the guard on the value itself
        guards.push(ops.len());
        ops.push(Opcode::JNull { reg: hop.reg, offset: 0 });
        obj = hop.reg;
        let _ = i;
    }
    ops.push(Opcode::ToDyn { dst: out_dyn, src: obj });
    let join = ops.len();
    for g in guards {
        if let Opcode::JNull { offset, .. } = &mut ops[g] { *offset = join as i32 - g as i32 - 1; }
    }
}

fn add_regs(f: &mut hlbc::types::Function, types: &[usize]) -> u32 {
    let base = f.regs.len() as u32;
    for &t in types {
        f.regs.push(hlbc::types::RefType(t));
    }
    base
}

/// Phase 1a: at onLoaded, connect a client socket to 127.0.0.1:<port> and send
/// `AUTH <token>` + a hello line. Proves socket injection + the auth handshake.
fn connect_edit(
    code: &mut Bytecode, port: u16, token: &str, headless: bool,
    char_name: Option<String>, stage_name: Option<String>, assist_name: Option<String>,
    install_dir: &str,
) -> anyhow::Result<()> {
    ty::resolve(code)?;
    // Character/stage/assist baked as launch defaults. The char drives the self-bootstrap
    // (a custom .fra at <install>/custom/<char>/<char>.fra) and the bare-`s`/auto-launch
    // Base-game defaults when an arg is omitted: character → commandervideo, stage →
    // thespire (a real loadable stage), assist → commandervideoassist. All generic —
    // derived from the injector args; these are just the fallbacks. (Was impostor, but
    // impostor crashes the game on match load — see the open TODO.)
    // the char may be a roster (`a,b`): player 1 is baked, and every fighter in it is known
    // here so a built-in one is spared from the boot filter and only a custom one is loaded by
    // its path (a roster mixing the two is how a converted item is tried on a stock fighter)
    let roster: Vec<String> = char_name.as_deref().unwrap_or("commandervideo").split(',')
        .map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
    let cname = roster.first().map(String::as_str).unwrap_or("commandervideo");
    // a package can sit in any folder under custom/, whatever the folder or file is called, so a
    // launch finds a fighter, stage or assist by the content it declares. the ones that don't sit
    // at <id>/<id>.fra are baked in as tables the loads read when that path is missing
    let custom_root = std::path::Path::new(install_dir).join("custom");
    // packages built to test with (the editor's game view) sit outside custom/, so a test never
    // writes over what was published: a launch looks there first
    let test_root = std::env::var_os("PEPTIDE_TEST_PACKAGES").map(std::path::PathBuf::from).filter(|p| p.is_dir());
    let mut installed = test_root.as_deref()
        .map(crate::platform::custom_packages)
        .unwrap_or_default();
    installed.extend(crate::platform::custom_packages(&custom_root));
    let package_of = |c: &str| test_root.as_ref().map(|t| t.join(c).join(format!("{c}.fra"))).filter(|p| p.is_file())
        .or_else(|| crate::platform::find_custom_package(&custom_root, c, "character"));
    let is_custom = |c: &str| package_of(c).is_some();
    let sname = stage_name.as_deref().unwrap_or("thespire");
    let aname = assist_name.as_deref().unwrap_or("commandervideoassist");
    let char_path = package_of(cname).map(|p| p.display().to_string())
        .unwrap_or_else(|| format!("{install_dir}/custom/{cname}/{cname}.fra"));
    let char_pkgid = format!("{cname}.{cname}");
    // A BUILT-IN character lives in the public namespace, a custom build in the private one. Asking
    // for a built-in under private:: resolves to nothing and the engine dies preloading it, which
    // is why a base-roster fighter could not be booted at all -- and why a converted character
    // could never be compared against one.
    let char_is_custom = std::path::Path::new(&char_path).exists();
    let char_ns = if char_is_custom { "private" } else { "public" };
    let char_ns_key = format!("{char_ns}::{cname}.{cname}");
    let char_resid = format!("{char_ns}::{cname}");
    let stage_fqid = format!("public::{sname}.{sname}");
    let assist_fqid = format!("public::{aname}.{aname}");
    eprintln!("peptide: char={cname} stage={sname} assist={aname} headless={headless} path={char_path}");
    // Preflight: resolve the engine-symbol manifest first (read-only), show the
    // progress bar + doctor checklist, and ABORT before mutating anything if a
    // critical symbol is missing. This is the version-compatibility gate — a new
    // Fraymakers build that moved/renamed a depended-on symbol fails loudly here
    // instead of producing a corrupt patch.
    run_preflight(code)?;
    // Resolve everything by name (version-robust). Constructors have empty
    // names, so pin their findexes but verify their signatures.
    let sock_t = require_type(code, "sys.net.Socket")?;
    let host_t = require_type(code, "sys.net.Host")?;
    let out_t = require_type(code, "sys.net._Socket.SocketOutput")?;
    let str_t = require_type(code, "String")?;
    let connect = require_fn(code, "connect", Some("sys.net.Socket"))?;
    let write_str = require_fn(code, "writeString", Some("haxe.io.Output"))?;
    let flush = require_fn(code, "flush", Some("haxe.io.Output"))?;
    let out_field = require_field(code, "sys.net.Socket", "output")?;
    // Socket.init() (not the bare ctor) creates __s + input + output.
    let sock_init_method = require_fn(code, "init", Some("sys.net.Socket"))?;
    let ip_field = require_field(code, "sys.net.Host", "ip")?;
    let socket_init = find_native(code, "socket_init")
        .ok_or_else(|| anyhow::anyhow!("native socket_init not found"))?;
    // writeString is (Output, String, Encoding) — Haxe's optional ?encoding is a
    // required 3rd HL param. Grab the Encoding enum type so we can pass null
    // (ofString treats null encoding as UTF-8).
    let enc_t = {
        let wi = function_index_by_findex(code, write_str)
            .ok_or_else(|| anyhow::anyhow!("writeString fn missing"))?;
        code.types[code.functions[wi].t.0]
            .get_type_fun()
            .and_then(|tf| tf.args.get(2))
            .map(|a| a.0)
            .ok_or_else(|| anyhow::anyhow!("writeString has no encoding arg"))?
    };

    eprintln!("resolved: Socket={sock_t} Host={host_t} Out={out_t} connect={connect} writeString={write_str} out.field={out_field} Socket.init={sock_init_method} host.ip={ip_field} socket_init={socket_init}");

    // Constants. Skip Host.host_resolve (it SIGSEGVs mid-boot); set Host.ip
    // directly to 127.0.0.1 in network byte order (bytes 127,0,0,1 = 0x0100007F
    // on this little-endian host) and hand that to connect().
    const LOOPBACK_IP: i32 = 0x0100_007F; // 16777343
    let hello = format!("AUTH {token}\nHELLO_FROM_FRAYMAKERS\n");
    let port_idx = add_int(code, port as i32);
    let ip_const = add_int(code, LOOPBACK_IP);
    // Send the handshake byte-by-byte (writeByte) instead of writeString, which
    // routes through Bytes.ofString/utf16_to_utf8. ASCII out needs no conversion.
    let write_byte = require_fn(code, "writeByte", Some("sys.net._Socket.SocketOutput"))?;
    let set_blocking = require_fn(code, "setBlocking", Some("sys.net.Socket"))?;
    let recv_char = find_native(code, "socket_recv_char")
        .ok_or_else(|| anyhow::anyhow!("native socket_recv_char not found"))?;
    let s_field = require_field(code, "sys.net.Socket", "__s")?;
    let handle_t = code.types[sock_t]
        .get_type_obj()
        .and_then(|o| o.fields.get(s_field))
        .map(|fld| fld.t.0)
        .ok_or_else(|| anyhow::anyhow!("Socket.__s field type missing"))?;
    let hello_g = add_string_const(code, &hello); // real String object (GetGlobal)
    let ready_g = add_string_const(code, "READY\n"); // sent right after connect (engine is match-ready by preLoad)
    let pong_g = add_string_const(code, "PONG\n");
    let help_g = add_string_const(code, "help"); // console command to run as a test
    let ran_g = add_string_const(code, "RAN\n");
    let zero_idx = add_int(code, 0);
    let one_idx = add_int(code, 1);
    let p_idx = add_int(code, 'p' as i32); // 'ping' command byte
    let x_idx = add_int(code, 'x' as i32); // 'exit' command byte — clean engine shutdown
    // hxd.System.exit (Heaps app exit): clean process shutdown so the harness can quit the
    // engine WITHOUT `kill -9` mid-render (which leaves wedged U-state ./hl orphans on macOS).
    let hxd_exit = require_fn(code, "exit", Some("hxd.$System"))?;
    let c_idx = add_int(code, 'c' as i32); // 'console' command byte
    let s_idx = add_int(code, 's' as i32); // 'start match' (auto mode) command byte
    let s_versus_idx = add_int(code, 'S' as i32); // 'start match, FORCE versus' command byte (--versus)
    let stage_str = add_string(code, "stage");
    let character_str = add_string(code, "character");
    let port_str = add_string(code, "port");
    // distinct team per player so the match's hit detection treats them as opponents
    // (both default to -1 = same/unset, which suppresses inter-player hits). Dropped
    // harmlessly by ToVirtual if the player virtual has no `team` field.
    let team_str = add_string(code, "team");
    let matchrules_str = add_string(code, "matchRules");
    // defaultMatchRules is a static on pxf.core.$MatchSettings — the same value the
    // engine's MatchSettings ctor injects into its default matchConfig. We replace
    // field 1 (matchConfig) entirely, so we must re-supply matchRules or the match
    // scene null-derefs it on a later frame (clean exit 244, no crash.log).
    let ms_statics_t = find_type(code, "pxf.core.$MatchSettings")
        .ok_or_else(|| anyhow::anyhow!("$MatchSettings type not found"))?;
    let ms_global = code.globals.iter().position(|g| g.0 == ms_statics_t)
        .ok_or_else(|| anyhow::anyhow!("$MatchSettings statics global not found"))?;
    let dmr_field = find_field(code, ms_statics_t, "defaultMatchRules")
        .ok_or_else(|| anyhow::anyhow!("defaultMatchRules field not found"))?;
    let dmr_field_t = code.types[ms_statics_t]
        .get_type_obj()
        .and_then(|o| o.fields.get(dmr_field))
        .map(|fld| fld.t.0)
        .ok_or_else(|| anyhow::anyhow!("defaultMatchRules field type missing"))?;
    eprintln!("matchRules: $MatchSettings global={ms_global} field={dmr_field} fieldtype={dmr_field_t}");
    let resource_str = add_string(code, "resource");
    // Mode-based launch: create a real TrainingMode (createMode@18338 builds a
    // FraymakersMode whose hscript link + event wiring are set up), then call its
    // startMatch@6227 with {characters, matchSettings, pauseMenu}. This runs the
    // engine's own offline-match flow (gates transition, menu suspend/restore) —
    // no menu hand-teardown, and the mode stays alive to restore menus on match end.
    // Launch mode resource, selected at RUNTIME by roster size. trainingmode (the verified-stable
    // 1-2 player path, keeps the parity-harness "one fighter + one dummy" use case) is used for
    // <=2 players; vsmode (free-for-all) for 3-4. Both ids are baked; the `s` handler picks one
    // from parts.length (see the createMode site). `PEPTIDE_FORCE_TRAINING=1` pins trainingmode
    // (debug/comparison escape hatch).
    let trainingmode_g = add_string_const(code, "global::vsmode.trainingmode");
    let vsmode_g = add_string_const(code, "global::vsmode.vsmode");
    let force_training = std::env::var("PEPTIDE_FORCE_TRAINING").as_deref() == Ok("1");
    eprintln!("mode-launch: trainingmode + vsmode baked; runtime-selected by roster size (force_training={force_training})");
    let characters_str = add_string(code, "characters");
    let matchsettings_str = add_string(code, "matchSettings");
    let pausemenu_str = add_string(code, "pauseMenu");
    // Headless match settings (lives + timer) come from match_settings.conf
    // (see load_match_settings). Both fields exist in the matchSettings virtual
    // schema (t675: field 8 "lives", field 24 "time") and importJSON@5460 copies
    // them into the real MatchSettingsConfig (lives f16, time f19) during
    // _offlineMatchStart.
    let lives_str = add_string(code, "lives");
    let time_str = add_string(code, "time");
    let teamattack_str = add_string(code, "teamAttack");
    let teams_str = add_string(code, "teams");
    let itemfreq_str = add_string(code, "itemFrequency");
    let hazards_str = add_string(code, "hazards");
    let netcode_str = add_string(code, "netcodeType");
    let create_mode = require_fn(code, "createMode", Some("fraymakers.util.$FraymakersClassFactory"))?;
    let mode_start_match = require_fn(code, "startMatch", Some("fraymakers.core.FraymakersMode"))?;
    // FM's native pre-match loading screen factory. The menus set
    // MatchController.loadingScreenFactory before startMatch; the headless fast boot skips
    // the menus, so startMatch's `if (loadingScreenFactory != null)` gate fails and no
    // loading screen shows. We set the factory to the engine's own createLoadingScreen so
    // startMatch builds + shows it — parity with SSF2's loadingMenu. See the `s` handler.
    let create_loading_screen = require_fn(code, "createLoadingScreen", Some("pxf.controllers.$MatchController"))?;
    let mode_t = find_type(code, "fraymakers.core.FraymakersMode")
        .ok_or_else(|| anyhow::anyhow!("FraymakersMode type not found"))?;
    eprintln!("mode-launch: createMode={create_mode} FraymakersMode.startMatch={mode_start_match} FraymakersMode t={mode_t}");
    // line-command primitives (build a real String from received arg bytes, split it)
    let bytes_alloc = require_fn(code, "alloc", Some("haxe.io.$Bytes"))?;
    let bytes_set = require_fn(code, "set", Some("haxe.io.Bytes"))?;
    let bytes_getstring = require_fn(code, "getString", Some("haxe.io.Bytes"))?;
    let str_split = require_fn(code, "split", Some("String"))?;
    let space_g = add_string_const(code, " ");
    let buf_cap_idx = add_int(code, 512);
    let cfg = load_match_settings();
    eprintln!(
        "match-settings: lives={} time={} teamDamage={} itemFrequency={} hazards={} (FM applies lives/time/items/teamAttack/hazards; damage/size floats are SSF2-only)",
        cfg.lives, cfg.time, cfg.team_damage, cfg.item_frequency, cfg.hazards
    );
    // Int constant slots applied to the TrainingMode matchSettings virtual.
    // team_damage is a Bool emitted inline at the build site.
    let lives_idx = add_int(code, cfg.lives);
    let time_idx = add_int(code, cfg.time);
    let itemfreq_idx = add_int(code, cfg.item_frequency);
    let netcode_idx = add_int(code, cfg.netcode);
    let cfg_team_damage = cfg.team_damage;
    let cfg_hazards = cfg.hazards;
    let nl_idx = add_int(code, '\n' as i32);
    let two_idx = add_int(code, 2);
    let three_idx = add_int(code, 3);
    let four_idx = add_int(code, 4);
    let five_idx = add_int(code, 5);
    let six_idx = add_int(code, 6);
    eprintln!("line-cmd: alloc={bytes_alloc} set={bytes_set} getString={bytes_getstring} split={str_split}");
    // short-name resolution: a bare "sandbag" (no "::") is tried against each
    // namespace prefix; the first whose resource actually exists wins.
    let indexof_fn = require_fn(code, "indexOf", Some("String"))?;
    // an extra player's `fighter@assist` token is cut in two with this
    let substr_fn = require_fn(code, "substr", Some("String"))?;
    let at_g = add_string_const(code, "@");
    let str_add = require_fn(code, "__add__", Some("$String"))?;
    let getresid_fn = require_fn(code, "getResourceIdentifierString", Some("pxf.io.$ResourceManager"))?;
    let getpxf_fn = require_fn(code, "getPXFResource", Some("pxf.io.$ResourceManager"))?;
    // Match.spawnCharacter(resourceId, contentId) -> Character: adds a character to the
    // LIVE match. Used post-startMatch to add players 2..N (TrainingMode's startMatch only
    // takes one player at launch). Same two strings spawnPlayer derives from a PlayerConfig:
    // resourceId = getResourceIdentifierString(charRef), contentId = charRef.field(0).
    let spawn_char_fn = require_fn(code, "spawnCharacter", Some("pxf.core.Match"))?;
    // Match.spawnPlayer(PlayerConfig) -> Character: full player setup (spawn point, controller,
    // HUD, state init) — what makes a post-start-added char actually appear and play. The
    // PlayerConfig is built from a dynobj {character, port} via PlayerConfig.importJSON (it
    // DynGets character/port/lives/etc; unset fields default).
    let spawn_player_fn = require_fn(code, "spawnPlayer", Some("pxf.core.Match"))?;
    let pc_import_json = require_fn(code, "importJSON", Some("pxf.core.PlayerConfig"))?;
    let player_config_t = require_type(code, "pxf.core.PlayerConfig")?;
    // FraymakersClassFactory.createPlayerConfig(playerVirtual@1957) -> FraymakersPlayerConfig
    // (type 2536). Match.spawnPlayer -> createCharacter casts the config to the Fraymakers
    // SUBCLASS, so the BASE pxf.core.$ClassFactory.defaultCreatePlayerConfig (returns
    // pxf.core.PlayerConfig) throws "Can't cast ... to FraymakersPlayerConfig" — must use this.
    let create_player_config = require_fn(code, "createPlayerConfig", Some("fraymakers.util.$FraymakersClassFactory"))?;
    let pxfres_t = require_type(code, "pxf.structs.PXFResource")?;
    let nulli32_t2 = {
        let ci = function_index_by_findex(code, indexof_fn)
            .ok_or_else(|| anyhow::anyhow!("indexOf function index {indexof_fn} missing"))?;
        code.types[code.functions[ci].t.0].get_type_fun()
            .and_then(|tf| tf.args.get(2)).map(|a| a.0)
            .ok_or_else(|| anyhow::anyhow!("indexOf missing 3rd arg type"))?
    };
    let colon2_g = add_string_const(code, "::");
    let dot_g = add_string_const(code, ".");
    // namespace prefixes tried in order for bare names. private:: comes first so a
    // bare `s sandbag` resolves to the headless-loaded custom resource (the self-
    // bootstrap load + the `l` command both register it under private::sandbag);
    // built-in chars aren't in private::, so they harmlessly fall through to the rest.
    let ns_prefixes: Vec<usize> = ["private::", "custom::", "public::", "global::"]
        .iter().map(|p| add_string_const(code, p)).collect();
    // registry search: scan ResourceManager.pool (ArrayObj, f12) by index.
    // Index-loop is safe (no iterator-object hang). Pool is the ordered array that
    // addResource pushes every loaded resource onto (verified: addResource op44
    // hl.types.ArrayObj::push@89 on pool, md5 1b65af22). poolHash (f13) still
    // exists for getPXFResource lookups; we use pool for our safe iteration.
    // Statics-object globals: resolve by type name (the pinned indices 3508/3511/
    // 3458/3456/3449 drift every engine recompile). rm_g/mc_g/core_g replace the
    // literals everywhere below.
    let rm_g = find_statics_global(code, "pxf.io.$ResourceManager")
        .ok_or_else(|| anyhow::anyhow!("$ResourceManager statics global not found"))?;
    let mc_g = find_statics_global(code, "pxf.controllers.$MatchController")
        .ok_or_else(|| anyhow::anyhow!("$MatchController statics global not found"))?;
    let core_g = find_statics_global(code, "pxf.core.$CoreEngine")
        .ok_or_else(|| anyhow::anyhow!("$CoreEngine statics global not found"))?;
    eprintln!("statics globals (by name): RM={rm_g} MatchController={mc_g} CoreEngine={core_g}");
    // Engine methods called from injected ops, resolved by name (their findices drift
    // every recompile). Replace the old pinned literals 18287/18325/19543.
    let getresbyid_fn = require_fn(code, "getResourceByID", Some("pxf.io.$ResourceManager"))?;
    let cleanupmatch_fn = require_fn(code, "cleanupMatch", Some("pxf.controllers.$MatchController"))?;
    let destroymenus_fn = require_fn(code, "destroyAllActiveMenus", Some("pxf.controllers.$MenuController"))?;
    // fqid String -> parsed resource identifier (t669), round-tripped through
    // getResourceIdentifierString to canonicalize. Old pinned literal 18224.
    let parseresid_fn = require_fn(code, "parseResourceIdentifier", Some("pxf.io.$ResourceManager"))?;
    let rm_statics_t = code.globals[rm_g].0; // pxf.io.$ResourceManager statics
    let poolhash_field = find_field(code, rm_statics_t, "poolHash")
        .ok_or_else(|| anyhow::anyhow!("poolHash field not found"))?;
    let poolhash_t = code.types[rm_statics_t].get_type_obj()
        .and_then(|o| o.fields.get(poolhash_field)).map(|fld| fld.t.0)
        .ok_or_else(|| anyhow::anyhow!("poolHash field type missing"))?;
    eprintln!("launch check: pool map {:?}", type_name_of(code, hlbc::types::RefType(poolhash_t)));
    // the parts of a resolved content reference the pool key is made of (read off the reference,
    // since asking the manager to spell the id has side effects of its own)
    // the launch builds its settings as field lists and hands them to the engine, so each list's
    // type is read off the function that takes it (or gives it back): whatever fields a build adds
    // to one, the register holding it is still of the type that function expects
    let content_ref_t = fn_ret_type(code, parseresid_fn)?;
    let player_virt_t = fn_arg_type(code, create_player_config, 0)?;
    let made_player_config_t = fn_ret_type(code, create_player_config)?;
    let mode_config_virt_t = fn_arg_type(code, create_mode, 0)?;
    let start_config_virt_t = fn_arg_type(code, mode_start_match, 1)?;
    let match_settings_virt_t = virtual_field_type(code, start_config_virt_t, "matchSettings")?;
    // a new native array of a given element type, and the wrapper the engine's lists are
    let alloc_array_fn = find_native(code, "alloc_array").ok_or_else(|| anyhow::anyhow!("native not found: alloc_array"))?;
    let wrap_array_fn = find_free_fn(code, "array wrapper", &[ty::array()], ty::array_obj())?;
    // two registers nothing reads, kept so the ones after them keep their places
    let spare_obj_t = find_type(code, "pxf.core.MatchSettingsConfig").unwrap_or(ty::dynamic());
    let spare_obj2_t = find_type(code, "fraymakers.util.FraymakersModeSaveDataMigrations").unwrap_or(ty::dynamic());
    let ref_field = |name: &str| -> anyhow::Result<usize> {
        match code.types.get(content_ref_t) {
            Some(hlbc::types::Type::Virtual { fields }) => fields.iter().position(|f| s(code, f.name) == name)
                .ok_or_else(|| anyhow::anyhow!("content reference has no {name}")),
            _ => anyhow::bail!("a content reference is not a field list in this build"),
        }
    };
    let (ref_ns_field, ref_res_field) = (ref_field("namespace")?, ref_field("resourceId")?);
    let pool_field = find_field(code, rm_statics_t, "pool")
        .ok_or_else(|| anyhow::anyhow!("pool field not found on RM statics"))?;
    // getFullyQualifiedResourceId@1788 (on AbstractResource): returns the
    // poolHash key for a given resource, so we can build the correct resolved ref.
    let getfqid_fn = require_fn(code, "getFullyQualifiedResourceId", Some("pxf.io.AbstractResource"))?;
    // get_Loaded@1839: only fully-loaded resources have gone through createFromBytes
    // and have f17 set; unloaded stubs have null f17 and would crash on Field read.
    let get_loaded_fn = require_fn(code, "get_Loaded", Some("pxf.io.AbstractResource"))?;
    // AbstractResource type (394): safe intermediate type for GetArray from pool.
    let absres_t = require_type(code, "pxf.io.AbstractResource")?;
    eprintln!("pool: pool_field={pool_field} getfqid={getfqid_fn} get_loaded={get_loaded_fn} absres_t={absres_t}");
    let sm_keys = require_fn(code, "keys", Some("haxe.ds.StringMap"))?;
    let sm_exists = require_fn(code, "exists", Some("haxe.ds.StringMap"))?;
    // a package published after the boot is loaded by the launch that first names it, if the
    // file is there to load; without the file check the launch is left as baked
    let fs_exists = find_fn(code, "exists", Some("sys.$FileSystem")).or_else(|| find_fn(code, "exists", Some("sys.FileSystem")));
    let keysiter_t = {
        let ki = function_index_by_findex(code, sm_keys)
            .ok_or_else(|| anyhow::anyhow!("StringMap.keys function index {sm_keys} missing"))?;
        code.types[code.functions[ki].t.0].get_type_fun().map(|tf| tf.ret.0)
            .ok_or_else(|| anyhow::anyhow!("StringMap.keys return type missing"))?
    };
    let stringmap_t = require_type(code, "haxe.ds.StringMap")?;
    // per-content-type plain StringMap fields on PXFResource. There is no
    // assistPxfContentMap — assists are character-type entities, so the assist
    // search reuses characterPxfContentMap.
    let char_cmap_field = find_field(code, pxfres_t, "characterPxfContentMap")
        .ok_or_else(|| anyhow::anyhow!("characterPxfContentMap field not found"))?;
    let stage_cmap_field = find_field(code, pxfres_t, "stagePxfContentMap")
        .ok_or_else(|| anyhow::anyhow!("stagePxfContentMap field not found"))?;
    let assist_cmap_field = char_cmap_field;
    eprintln!("resolve: indexOf={indexof_fn} getResId={getresid_fn} getPXF={getpxf_fn} poolHash={poolhash_field} keys={sm_keys} exists={sm_exists} iter_t={keysiter_t} cmaps(char={char_cmap_field},assist={assist_cmap_field},stage={stage_cmap_field})");
    // fullIds must be REAL String objects (parseResourceIdentifier regex-matches them).
    // Baked from the injector args (bare-`s`/auto-launch defaults): char -> the
    // self-bootstrapped custom char (private::<char>), stage/assist -> public:: ids.
    // BARE default stage/assist names for slots the `s` caller omits. They must be
    // resolved through emit_resolve's bare-name path so the on-demand loader runs:
    // stage/assist are public:: base content that fast-boot filters out of the
    // required-load, so a parse-only of the full `::` id would leave a null resource
    // that getContentIdentifierString then null-derefs `.namespace`. (The char slot
    // uses g_name — set + loaded by the name-driven self-bootstrap — so no bare char
    // global is needed here.)
    let stage_bare_g = add_string_const(code, sname);
    let assist_bare_g = add_string_const(code, aname);
    // CUSTOM STAGE self-bootstrap (geometry-MVP): a converted SSF2 stage lives at
    // custom/<stage>/<stage>.fra but, unlike a built-in, is never registered in the
    // resource pool (fast-boot skips the bulk UGC scan), so Match.setupStage gets null.
    // If the baked stage has a custom .fra on disk (patch-time check, same gate idea as
    // base_p1 for the char), bake its private:: resid + path and emit a trimmed load
    // (build Resource + fetchThreaded + finishLoading + addResource) before the stage
    // resolve. No sprite-entity caching — a geometry-only stage has no art to render, its
    // collision/bounds/spawns come straight from the .entity. Built-in stages skip this
    // (no custom .fra) and resolve via the normal load-on-demand path.
    let stage_custom_path = format!("{install_dir}/custom/{sname}/{sname}.fra");
    let custom_stage = std::path::Path::new(&stage_custom_path).exists();
    let stage_resid_g = add_string_const(code, &format!("private::{sname}"));
    let stage_path_g = add_string_const(code, &stage_custom_path);
    let _ = (&char_resid, &stage_fqid, &assist_fqid); // full ids no longer baked (resolve from bare)
    let assist_str = add_string(code, "assist");
    let launched_g = add_string_const(code, "LAUNCHED\n");
    let launched2_g = add_string_const(code, "LAUNCHED "); // verbose ack prefix
    let sp_ok_g = add_string_const(code, "SP:1\n");   // DIAG: spawnPlayer returned a Character
    let sp_null_g = add_string_const(code, "SP:0\n");  // DIAG: spawnPlayer returned null
    let mr_g = add_string_const(code, "MR\n");   // DIAG: past emit_resolve
    let mi_g = add_string_const(code, "MI\n");   // DIAG: past importJSON
    let queued_g = add_string_const(code, "QUEUED\n"); // DIAG: s handler stashed pending players
    let pend_g = add_string_const(code, "PEND\n");     // DIAG: per-frame sees pending (non-idle)
    // Enhanced Peptide diagnostic for the null-assist case. Fraymakers' HUD
    // (DamageCounter.generateAssistSprite -> getContentIdentifierString) null-derefs `.namespace`
    // when a player has no assist, so rather than let that SIGSEGV the engine, Peptide skips the
    // player and emits this on the RESDIAG channel (collected into the crash/diag modal).
    let null_assist_diag_g = add_string_const(code,
        "RESDIAG: Peptide skipped an extra player — its assist did not resolve (null). Fraymakers' HUD \
         (DamageCounter.generateAssistSprite) requires a non-null assist; pass a valid assist id as the \
         3rd token of `s <char> <stage> <assist> …` so extra players inherit it.\n");
    let nl_g = add_string_const(code, "\n");
    // a launch naming content nothing provides: "LAUNCHFAIL <kind> <id>", and no match
    let fail_char_g = add_string_const(code, "LAUNCHFAIL fighter ");
    let fail_stage_g = add_string_const(code, "LAUNCHFAIL stage ");
    let fail_assist_g = add_string_const(code, "LAUNCHFAIL assist ");
    let getcontentid_fn = require_fn(code, "getContentIdentifierString", Some("pxf.io.$ResourceManager"))?;
    // 'q' query command: report whether a match is live (answers "did it start?").
    let q_idx = add_int(code, 'q' as i32);
    let q_nomatch_g = add_string_const(code, "Q:NO_MATCH\n");
    let q_live_g = add_string_const(code, "Q:MATCH_LIVE\n");
    // 'k' command: dump pool keys (getFullyQualifiedResourceId for each pool element).
    // Reveals the ACTUAL namespace used by the headless UGC load path.
    let k_idx = add_int(code, 'k' as i32);
    let k_prefix_g = add_string_const(code, "K:");
    // diagnostics: did the local-UGC discovery queue/install any dirs?
    let k_dirs_pos_g = add_string_const(code, "K:DIRS_QUEUED>0\n");
    let k_dirs_zero_g = add_string_const(code, "K:DIRS_QUEUED=0\n");
    let k_inst_pos_g = add_string_const(code, "K:INSTALLED>0\n");
    let k_inst_zero_g = add_string_const(code, "K:INSTALLED=0\n");
    let _ = (k_inst_pos_g, k_inst_zero_g); // reserved for a follow-up installedUgc probe
    // UgcUtil statics g3449: directoriesToLoad=field 11 (ArrayObj),
    // installedUgc=field 10 (an object whose field 3 is an ArrayObj of items).
    let ugc_statics_g = find_statics_global(code, "fraymakers.util.$UgcUtil")
        .ok_or_else(|| anyhow::anyhow!("$UgcUtil statics global not found"))?;
    // Diagnostic: currentMatch (statics f6) is null right after `s` even when the
    // match is alive, because it's only set in onMatchReady. _matches (statics
    // f13, an ArrayObj) is pushed in the same onMatchReady, so its length tells us
    // whether a Match object actually exists yet. This disambiguates "match live,
    // q reads the wrong ref" (matches>0) from "match never started" (matches==0).
    let q_matches_g = add_string_const(code, "Q:MATCHES_NONEMPTY\n");
    let mc_statics_t = code.globals[mc_g].0; // pxf.controllers.$MatchController statics
    let cm_field = find_field(code, mc_statics_t, "currentMatch")
        .ok_or_else(|| anyhow::anyhow!("currentMatch field not found"))?;
    let matches_field = find_field(code, mc_statics_t, "_matches")
        .ok_or_else(|| anyhow::anyhow!("_matches field not found"))?;
    let match_t = find_type(code, "pxf.core.Match")
        .ok_or_else(|| anyhow::anyhow!("pxf.core.Match type not found"))?;
    // loadingScreenFactory field (+ its function type, for the scratch closure register).
    let lsf_field = find_field(code, mc_statics_t, "loadingScreenFactory")
        .ok_or_else(|| anyhow::anyhow!("loadingScreenFactory field not found"))?;
    let lsf_field_t = code.types[mc_statics_t]
        .get_type_obj()
        .and_then(|o| o.fields.get(lsf_field))
        .map(|fld| fld.t.0)
        .ok_or_else(|| anyhow::anyhow!("loadingScreenFactory field type missing"))?;
    eprintln!("query: $MatchController statics t={mc_statics_t} currentMatch field={cm_field} Match t={match_t}");
    // ---- move-dispatch + telemetry API (commands 'm' / 't') — resolved by name ----
    // Drive a move on the live player-0 Character via its own state machine
    // (Character.toState), and read its current state name (Character.getStateName)
    // — internal-function dispatch, NOT key-press simulation.
    let char_entity_t = require_type(code, "pxf.entity.Character")?;
    let to_state = require_fn(code, "toState", Some("pxf.entity.Character"))?;
    let get_state_name = require_fn(code, "getStateName", Some("pxf.entity.Character"))?;
    let cstate_statics_t = find_type(code, "pxf.entity.$CState")
        .ok_or_else(|| anyhow::anyhow!("pxf.entity.$CState type not found"))?;
    let cstate_global = code.globals.iter().position(|g| g.0 == cstate_statics_t)
        .ok_or_else(|| anyhow::anyhow!("$CState statics global not found"))?;
    let jab_field = find_field(code, cstate_statics_t, "JAB")
        .ok_or_else(|| anyhow::anyhow!("CState.JAB field not found"))?;
    let characters_field = find_field(code, match_t, "characters")
        .ok_or_else(|| anyhow::anyhow!("Match.characters field not found"))?;
    // Match collections walked by `tree` (the FM analog of the SSF2 display list). gameObjects alone
    // isn't the union, so the walk sweeps characters + custom game objects + projectiles; the runtime
    // class name on each entity disambiguates the kind.
    let cgo_field = find_field(code, match_t, "customGameObjects")
        .ok_or_else(|| anyhow::anyhow!("Match.customGameObjects field not found"))?;
    let proj_field = find_field(code, match_t, "projectiles")
        .ok_or_else(|| anyhow::anyhow!("Match.projectiles field not found"))?;
    let structures_field = find_field(code, match_t, "structures")
        .ok_or_else(|| anyhow::anyhow!("Match.structures field not found"))?;
    // The union. Swept in ADDITION to the specific collections above (not instead of them):
    // it's the only place vfx show up, and converted animated backdrop elements are vfx, so
    // without it the tree is blind to exactly the objects stage porting gets wrong.
    let gameobjects_field = find_field(code, match_t, "gameObjects")
        .ok_or_else(|| anyhow::anyhow!("Match.gameObjects field not found"))?;
    // The two collections a shadow needs. A fighter's shadow is generated per LIGHT per LAYER, so
    // either being empty means no shadow is ever built -- and both are populated from stage data
    // (a light from a point layer, a layer from the stage stats), which is exactly the half of the
    // pipeline a converted stage can get wrong. Reading their true lengths tells the two apart.
    let lights_field = find_field(code, match_t, "shadowLightSources")
        .ok_or_else(|| anyhow::anyhow!("Match.shadowLightSources field not found"))?;
    let shadowlayers_field = find_field(code, match_t, "shadowLayers")
        .ok_or_else(|| anyhow::anyhow!("Match.shadowLayers field not found"))?;
    // ---- the stage's display layers ----
    // Vfx are NOT GameObjects (Vfx extends Entity), so they can never appear in any Match
    // collection. Converted animated backdrop elements ARE vfx, reparented into one of the
    // stage's eleven named layer containers, so the only way to see them is to walk those
    // containers. That walk is also the like-for-like counterpart of the SSF2 display list.
    //
    // Reached by constructing a StageApi over the live stage entity and calling its getters
    // DIRECTLY. The same calls are unreachable from the interpreter Peptide drives (ApiObject
    // dispatch lands with a null receiver there) but are fine as typed bytecode calls.
    let stage_api_ctor = require_fn(code, "__constructor__", Some("pxf.api.$StageApi"))?;
    let stage_api_t = require_type(code, "pxf.api.StageApi")?;
    let container_api_t = require_type(code, "pxf.api.ContainerApi")?;
    let disp_container_t = require_type(code, "pxf.display.Container")?;
    let capi_container_field = require_field(code, "pxf.api.ContainerApi", "__container__")?;
    // Counted off the heaps object's own child array, not pxf.display.Container.numChildren:
    // that field reads 0 even for the CHARACTERS layer, so it isn't maintained on the paths
    // the engine actually adds children through.
    let h2d_object_t = require_type(code, "h2d.Object")?;
    let cont_display_field = require_field(code, "pxf.display.Container", "_displayObject")?;
    let h2d_children_field = require_field(code, "h2d.Object", "children")?;
    // ---- screenshot chain (the 'y' command) ----
    // Structure is not sight: the walk above can prove an object exists, is visible, sized and
    // positioned, and still say nothing about whether a single pixel of it reaches the screen.
    // Heaps can read its own framebuffer back, so the engine takes its own screenshot and the
    // PNG comes home over the existing socket as hex (the stock-icon path's trick) — no file
    // written engine-side, and no dependence on the host being able to capture the window, which
    // it cannot: a headless session's window has no capturable surface.
    //
    // This captures the SCENE, not the camera view, so the frame can contain art the camera
    // crops away and carries no camera zoom. Same caveat on the SSF2 side. See the `shot` doc on
    // DebugTarget: set the camera before comparing frames across engines.
    let h2d_getscene = require_fn(code, "getScene", Some("h2d.Object"))?;
    let scene_capturebitmap = require_fn(code, "captureBitmap", Some("h2d.Scene"))?;
    let tile_gettexture = require_fn(code, "getTexture", Some("h2d.Tile"))?;
    let tex_capturepixels = require_fn(code, "capturePixels", Some("h3d.mat.Texture"))?;
    let pixels_topng = require_fn(code, "toPNG", Some("hxd.Pixels"))?;
    let bytes_tohex = require_fn(code, "toHex", Some("haxe.io.Bytes"))?;
    let h2d_scene_t = require_type(code, "h2d.Scene")?;
    let h2d_bitmap_t = require_type(code, "h2d.Bitmap")?;
    let h2d_tile_t = require_type(code, "h2d.Tile")?;
    let bitmap_tile_field = require_field(code, "h2d.Bitmap", "tile")?;
    let texture_t = require_type(code, "h3d.mat.Texture")?;
    let pixels_t = require_type(code, "hxd.Pixels")?;
    let iobytes_t = require_type(code, "haxe.io.Bytes")?;
    // The optional args (capture layer / mip level / crop bounds, png level) are read off the
    // callee's own signature rather than hardcoded: they are nullable primitives with no class
    // name to resolve, and pinning their type indices would silently rot on an engine update.
    // `require_fn` yields a FINDEX, which is not a position in `code.functions` — look the
    // function up by findex before reading its signature.
    let arg_t = |fun: usize, i: usize| -> anyhow::Result<usize> {
        let f = code.functions.iter().find(|f| f.findex.0 == fun)
            .ok_or_else(|| anyhow::anyhow!("no function with findex {fun}"))?;
        code.types[f.t.0].get_type_fun()
            .and_then(|tf| tf.args.get(i).map(|a| a.0))
            .ok_or_else(|| anyhow::anyhow!("arg {i} of fn {fun} has no type"))
    };
    let cap_layer_t = arg_t(tex_capturepixels, 1)?;
    let cap_bounds_t = arg_t(tex_capturepixels, 3)?;
    let png_level_t = arg_t(pixels_topng, 1)?;
    // Per-child readout, so a layer reports its actual CONTENTS rather than just a count.
    // This is the Fraymakers counterpart of the SSF2 display-list walk: one row per object
    // with the same facts (class, name, position, visibility), so the two engines' stages can
    // be diffed object by object instead of compared by totals.
    let h2d_x_field = require_field(code, "h2d.Object", "x")?;
    let h2d_y_field = require_field(code, "h2d.Object", "y")?;
    let h2d_vis_field = require_field(code, "h2d.Object", "visible")?;
    // absX/absY: where the sprite ACTUALLY renders in absolute space. A display child's own
    // x/y is local to its container, so it reads (0,0) and says nothing about placement; the
    // absolute pair is what an SSF2 world position can be compared against, and what makes the
    // stage-local -> absolute transform measurable instead of guessed.
    let disp_absx_field = require_field(code, "pxf.display.HeapsContainer", "absX")?;
    let disp_absy_field = require_field(code, "pxf.display.HeapsContainer", "absY")?;
    // Pixel size, the figure SSF2 reports per display object. The entity's `dimensions`
    // component is null in this engine, so it comes from the DISPLAY side instead:
    // `h2d.Object.getSize(out)` returns a Bounds, and the size is the max/min difference.
    let h2d_getsize = require_fn(code, "getSize", Some("h2d.Object"))?;
    let bounds_t = require_type(code, "h2d.col.Bounds")?;
    let b_xmin = require_field(code, "h2d.col.Bounds", "xMin")?;
    let b_ymin = require_field(code, "h2d.col.Bounds", "yMin")?;
    let b_xmax = require_field(code, "h2d.col.Bounds", "xMax")?;
    let b_ymax = require_field(code, "h2d.col.Bounds", "yMax")?;
    let h2d_name_field = require_field(code, "h2d.Object", "name")?;
    // Child slots swept per layer. bowserscastle's busiest layer holds ~41, so 48 covers it;
    // the group header carries the TRUE length either way, so a layer that outruns this reads
    // as truncated rather than silently short.
    let layer_child_idx: Vec<usize> = (0..48).map(|i| add_int(code, i)).collect();
    // Display rows are emitted as FIELDS, not prose: the host renders them with the same
    // `fmt_stage_node` the SSF2 walk uses, so one engine can't drift into its own layout and
    // make the two stages undiffable. `N` marks a node row; fields are tab-separated.
    let tree_kid_g = add_string_const(code, "N\t");
    let tree_hidden_g = add_string_const(code, "0");
    let tree_visible_g = add_string_const(code, "1");
    let tree_unnamed_g = add_string_const(code, "");
    let tree_space_g = add_string_const(code, "\t");   // field separator for N-rows
    // ---- the tick stack ----
    // Vfx are Entities but appear in NO Match collection, so a converted backdrop element is
    // invisible to the collection sweep. Everything that updates per frame is on the tick
    // stack, so that's where they are. Walked by class name ONLY: the list is heterogeneous
    // (entities alongside systems and components), and calling an Entity accessor on a
    // non-entity would take the engine down.
    let tickstack_field = require_field(code, "pxf.core.Match", "tickStack")?;
    let tickables_field = require_field(code, "pxf.core.TickStack", "m_tickables")?;
    let tickstack_t = require_type(code, "pxf.core.TickStack")?;
    let dllist_t = require_type(code, "pxf.util.DLinkedList")?;
    let dlnode_t = require_type(code, "pxf.util.DLinkedListNode")?;
    let dl_first_field = require_field(code, "pxf.util.DLinkedList", "first")?;
    let dl_len_field = require_field(code, "pxf.util.DLinkedList", "length")?;
    let dl_value_field = require_field(code, "pxf.util.DLinkedListNode", "value")?;
    let dl_next_field = require_field(code, "pxf.util.DLinkedListNode", "next")?;
    let tree_tick_g = add_string_const(code, "  [tickables] n=");
    // Field names for DYNAMIC access. A tick-stack entry is a boxed `Dynamic`, and neither an
    // unchecked nor a checked cast yields a usable Entity pointer from one (both read garbage:
    // 3.1e-314 / NaN). DynGet reads a field off the dynamic BY NAME instead, and returns null
    // for a field the object doesn't have — so it needs no type guard and can't crash the
    // engine on a heterogeneous list. This is what makes the Fraymakers side able to report an
    // animation clock at all, which is the axis the SSF2 walk already had.
    let f_animation = add_string(code, "animation");
    let f_currentframe = add_string(code, "currentFrame");
    let f_totalframes = add_string(code, "totalFrames");
    let f_currentanim = add_string(code, "currentAnimation");
    let f_body = add_string(code, "body");
    // Pixel size, so a record can be compared against SSF2's width/height.
    //
    // `dimensions` is the obvious source and it does NOT work: the component is declared on
    // the entity but is null at runtime — `p0.dimensions` reads null through the interpreter
    // while `p0.body.x` reads 328.315, so it isn't a reflection problem. Left wired (the
    // fields simply come back empty) rather than removed, because the real source is
    // `h2d.Object::getBounds()` on the display side, which is a METHOD call and so needs more
    // than the DynGet field reads the rest of this row uses.
    let f_dimensions = add_string(code, "dimensions");
    let f_width = add_string(code, "width");
    let f_height = add_string(code, "height");
    let f_x = add_string(code, "x");
    let f_y = add_string(code, "y");
    // Hops to follow. bowserscastle's list is 295 entries and the first ~90 are all
    // ItemSpawnPoints, so a short walk sees nothing but items (which aren't ported anyway)
    // and truncates before the interesting entities. The header carries the true length, so
    // a list longer than this still reads as truncated rather than silently short.
    // The node under the walk lives in a global: a register counter in a bytecode loop whose
    // body calls out gets corrupted, and a stage with a few hundred structures runs the tick
    // stack past any fixed unroll.
    let g_tick_node = code.globals.len();
    code.globals.push(hlbc::types::RefType(dlnode_t));
    // In VfxLayer order (back to front) — the same eleven the layer constants name — and then the
    // three broad containers, which are NOT among them. A stage can put an element straight into
    // the background rather than one of its four subdivisions, and a walk that knows only the
    // eleven never visits it: the element is live, drawing and animating, and reads as absent.
    // Appended rather than ordered so the fixed indices used elsewhere keep meaning what they did.
    const STAGE_LAYERS: [&str; 14] = [
        "BACKGROUND_BEHIND", "BACKGROUND_STRUCTURES", "BACKGROUND_SHADOWS", "BACKGROUND_EFFECTS",
        "CHARACTERS_BACK", "CHARACTERS", "CHARACTERS_FRONT",
        "FOREGROUND_STRUCTURES", "FOREGROUND_SHADOWS", "FOREGROUND_EFFECTS", "FOREGROUND_FRONT",
        "BACKGROUND", "FOREGROUND", "GAME_OBJECTS",
    ];
    let layer_getters: Vec<usize> = [
        "getBackgroundBehindContainer", "getBackgroundStructuresContainer",
        "getBackgroundShadowsContainer", "getBackgroundEffectsContainer",
        "getCharactersBackContainer", "getCharactersContainer", "getCharactersFrontContainer",
        "getForegroundStructuresContainer", "getForegroundShadowsContainer",
        "getForegroundEffectsContainer", "getForegroundFrontContainer",
        "getBackgroundContainer", "getForegroundContainer", "getGameObjectsContainer",
    ].iter().map(|n| require_fn(code, n, Some("pxf.api.StageApi"))).collect::<anyhow::Result<_>>()?;
    // The live stage, bound into the interpreter scope as `stage` rather than walked (it's a
    // single object, not a collection). The Fraymakers script API gives every entity script an
    // ambient `self`/`match`/`camera`/`stage`, where `stage` is the API class — the one with
    // getCurrentFrame/getTotalFrames and the per-layer display containers. So `stage` here is
    // that same API object, reached entity -> script wrapper -> api. Binding the ENTITY instead
    // looks like it works (it reflects) but is the wrong object: a stage entity carries no
    // body/animation/stageStats components, so every interesting field reads null.
    let stage_entity_t = require_type(code, "pxf.entity.Stage")?;
    let stage_field = find_field(code, match_t, "stageEntity")
        .ok_or_else(|| anyhow::anyhow!("Match.stageEntity field not found"))?;
    // ---- borrow a LIVE content interpreter for eval ----
    // The stage entity owns an ApiScript whose runner already holds an interpreter with the
    // content bindings in it (self/exports/camera/match/stage), put there by the runner's ctor.
    // Using that interpreter is the difference between asking the engine what content can see and
    // reconstructing it from the side. Our own names are additive on top, so `e` keeps p0..p3,
    // characters and stageEntity as well.
    let (stage_apiscript_field, api_script_t) = field_and_type(code, "pxf.entity.Stage", "_baseApiScriptObj")?;
    let (apiscript_runner_field, runner_iface_t) = field_and_type(code, "pxf.api.ApiScript", "runner")?;
    let hscript_runner_t = require_type(code, "pxf.api.runners.hscript.HscriptRunner")?;
    // `_baseApiScriptObj` lives on the base Entity, so the same walk reaches a CHARACTER's script.
    // That matters because only hscript content carries a borrowable interpreter: a built-in stage
    // is compiled and has none, but a converted character on that stage does.
    let entity_base_t = require_type(code, "pxf.entity.Entity")?;
    let runner_interp_field = require_field(code, "pxf.api.runners.hscript.HscriptRunner", "interpreter")?;
    // a COMPILED script's runner holds the script object, and the script object holds what the
    // script was written against: its api object (`self`), `match`, `stage`, `camera`,
    // `character`, `Common`, `exports`. an interpreter bound to those is the script's own
    // world, and the script object itself, bound as `script`, carries its state as named fields.
    let haxe_runner_t = require_type(code, "pxf.api.runners.haxescript.HaxeScriptRunner")?;
    let (haxe_runner_script_field, haxe_script_t) = require_field_typed(code, "pxf.api.runners.haxescript.HaxeScriptRunner", "haxeScript")?;
    let script_bindings: Vec<(&str, usize, usize)> = ["exports"]
        .iter().map(|f| require_field_typed(code, "pxf.api.HaxeScript", f).map(|(i, t)| (*f, i, t)))
        .collect::<anyhow::Result<_>>()?;
    // a compiled script's own api objects are the engine's plain ones, which a script interpreter
    // cannot reach into (no names to look methods up by); the engine's factory makes the ones a
    // scripted fighter gets, from the same entity and match, and those are what get bound
    let factory_char_api = require_fn(code, "createCharacterApi", Some("fraymakers.util.$FraymakersClassFactory"))?;
    let factory_match_api = require_fn(code, "createMatchApi", Some("fraymakers.util.$FraymakersClassFactory"))?;
    let fm_char_api_t = require_type(code, "fraymakers.api.FraymakersCharacterApi")?;
    let fm_match_api_t = require_type(code, "fraymakers.api.FraymakersMatchApi")?;
    // the engine's runner readies a script's interpreter through this one, not the console's
    let apiscript_apply_globals = require_fn(code, "applyInterpreterGlobals", Some("pxf.api.$ApiScript"))?;
    let (common_fi, _) = require_field_typed(code, "pxf.api.HaxeScript", "Common")?;

    // The script-api sandbox IS reachable from `e`, by borrowing rather than rebuilding (see the
    // interp acquisition further down). An interpreted script's ambient variables are written into
    // its interpreter's variable map by its runner's constructor -- `self`/`exports` from the base
    // hscript runner, `camera`/`match`/`stage` from the entity one -- so `e` runs in that same
    // interpreter and inherits all of it.
    //
    // Rebuilding it instead does NOT work, and the reason is worth keeping: content's `match` is a
    // fraymakers.api.FraymakersMatchApi, a SUBCLASS, not the pxf.api.MatchApi that Match.matchApi
    // is typed as. Hand-binding that field gives an object that identifies correctly and takes the
    // engine down on first touch. Same for reading Match.camera.cameraApi directly. Borrowing
    // sidesteps the whole question by never naming the type.
    //
    // Entity methods (p0.getStateName()) work, API
    // methods do not, so the sandbox has to be reached in bytecode the way `tree` is.
    let m_idx = add_int(code, 'm' as i32);
    let t_idx = add_int(code, 't' as i32);
    let m_ack_g = add_string_const(code, "M:JAB\n");
    let m_ok_g = add_string_const(code, "M:OK\n"); // generic move-dispatch ack (move-by-name)
    let m_nomatch_g = add_string_const(code, "M:NOMATCH\n");
    // Move-by-name dispatch table. The client (link) sends `m <letter>` where the
    // selector byte = 'A' + ordinal (ordinal = index into interpreter::MOVES). We resolve
    // each move's CState field by NAME here (robust to findex/field drift), so the
    // engine-side jump table is GENERATED from the same shared table the client uses —
    // not hand-written per move. A move whose CState field is absent in this build
    // falls back to JAB (logged) so the dispatch never reads a bogus field.
    let space_idx = add_int(code, ' ' as i32);
    let negone_idx = add_int(code, -1);
    let move_fields: Vec<(usize, usize)> = interpreter::MOVES.iter().enumerate().map(|(i, (mv, fld))| {
        let fidx = find_field(code, cstate_statics_t, fld).unwrap_or_else(|| {
            eprintln!("move-dispatch: CState.{fld} (move {mv:?}) not found — falling back to JAB");
            jab_field
        });
        (add_int(code, 'A' as i32 + i as i32), fidx) // (letter int-pool idx, CState field idx)
    }).collect();
    eprintln!("move-dispatch: {} moves resolved (selector 'A'..); see interpreter::MOVES", move_fields.len());
    // ---- 'v' command: physics/vitals readback (criterion #6 numeric telemetry) ----
    // Reads player-0 Character body.x/y, physics.currentVelocityX/Y, damage._damage —
    // all Float (t6) — boxes each via ToDyn and formats with Std.string, then writes
    // one "P: x=.. y=.. vx=.. vy=.. dmg=..\n" line. Resolved by name (drift-robust).
    let v_idx = add_int(code, 'v' as i32);
    let std_string = find_fn(code, "string", Some("$Std"))
        .or_else(|| find_fn(code, "string", Some("Std")))
        .ok_or_else(|| anyhow::anyhow!("fn not found: Std.string"))?; // $Std::string(Dynamic):String
    let body_t = require_type(code, "pxf.components.Body")?;
    let physics_t = require_type(code, "pxf.components.Physics")?;
    let damage_t = require_type(code, "pxf.components.Damage")?;
    // ---- 'w' (tree walk): symbols to read each gameObject's class + position ----
    let w_idx = add_int(code, 'w' as i32);
    let y_idx = add_int(code, 'y' as i32);
    let output_t = require_type(code, "haxe.io.Output")?;
    let entity_t = require_type(code, "pxf.entity.Entity")?;
    let entity_getx = require_fn(code, "getX", Some("pxf.entity.Entity"))?;
    let entity_gety = require_fn(code, "getY", Some("pxf.entity.Entity"))?;
    let type_getclass = require_fn(code, "getClass", Some("$Type"))?;
    let type_getclassname = require_fn(code, "getClassName", Some("$Type"))?;
    let tree_hdr_g = add_string_const(code, "TREE:\n");
    let tree_indent_g = add_string_const(code, "  ");
    let tree_at_g = add_string_const(code, " @(");
    let tree_comma_g = add_string_const(code, ",");
    let tree_close_g = add_string_const(code, ")\n");
    let tree_nomatch_g = add_string_const(code, "TREE: (no live match)\n");
    let shot_hdr_g = add_string_const(code, "SHOT:");
    let shot_fail_g = add_string_const(code, "SHOT: (no frame)\n");
    // slot-index constants for the UNROLLED walk (a bytecode loop whose body resolves/allocates
    // corrupts its counter at runtime — same phenomenon as the multiplayer extra-builds; unrolling
    // with fixed indices sidesteps it entirely).
    // Slot indices for the unrolled sweep. gameObjects is the UNION collection and on a real
    // stage it runs long (characters + hazards + every structure + every vfx), so it gets a
    // deeper set than the specific collections.
    let tree_slot_idx: Vec<usize> = (0..24).map(|i| add_int(code, i)).collect();
    // Per-collection group headers. They carry the collection's TRUE length, so a collection
    // longer than its slot budget reads as truncated instead of silently short — and they make
    // the gameObjects duplicates interpretable (a character appears in both its own collection
    // and the union).
    let tree_grp_g: Vec<usize> = ["characters", "customGameObjects", "projectiles", "structures", "gameObjects",
                                  "shadowLightSources", "shadowLayers"]
        .iter().map(|n| add_string_const(code, &format!("  [{n}] n="))).collect();
    let tree_nl_g = add_string_const(code, "\n");
    let tree_layer_g: Vec<usize> = STAGE_LAYERS.iter()
        .map(|n| add_string_const(code, &format!("  [layer {n}] n="))).collect();
    // bare layer names, stamped on each display row so an element carries its own depth slot
    let tree_layername_g: Vec<usize> = STAGE_LAYERS.iter()
        .map(|n| add_string_const(code, n)).collect();
    let char_body_f = require_field(code, "pxf.entity.Character", "body")?;
    let char_physics_f = require_field(code, "pxf.entity.Character", "physics")?;
    let char_damage_f = require_field(code, "pxf.entity.Character", "damage")?;
    let body_x_f = find_field(code, body_t, "x").ok_or_else(|| anyhow::anyhow!("Body.x"))?;
    let body_y_f = find_field(code, body_t, "y").ok_or_else(|| anyhow::anyhow!("Body.y"))?;
    let phys_vx_f = find_field(code, physics_t, "currentVelocityX").ok_or_else(|| anyhow::anyhow!("Physics.currentVelocityX"))?;
    let phys_vy_f = find_field(code, physics_t, "currentVelocityY").ok_or_else(|| anyhow::anyhow!("Physics.currentVelocityY"))?;
    let dmg_f = find_field(code, damage_t, "_damage").ok_or_else(|| anyhow::anyhow!("Damage._damage"))?;
    let p_pre_g = add_string_const(code, "P:");
    let p_x_g = add_string_const(code, " x=");
    let p_y_g = add_string_const(code, " y=");
    let p_vx_g = add_string_const(code, " vx=");
    let p_vy_g = add_string_const(code, " vy=");
    let p_dmg_g = add_string_const(code, " dmg=");
    let p_nomatch_g = add_string_const(code, "P:NOMATCH\n");
    eprintln!("physics: Std.string={std_string} body.f={char_body_f} physics.f={char_physics_f} damage.f={char_damage_f}");
    // ---- hscript eval pipeline ('e' command): the engine bundles full hscript — the
    // same Parser + Interp that runs every character/assist script. `e` parses a script
    // string and executes it, so handler logic is readable Haxe text instead of
    // hand-emitted bytecode. SPIKE: a hardcoded script proves the in-engine pipeline;
    // the socket-driven arbitrary-script form (and engine-class registration) follow. ----
    let e_idx = add_int(code, 'e' as i32);
    let hs_parser_ctor = require_fn(code, "__constructor__", Some("hscript.$Parser"))?;
    let hs_parse = require_fn(code, "parseString", Some("hscript.Parser"))?;
    let hs_interp_ctor = require_fn(code, "__constructor__", Some("hscript.$Interp"))?;
    let hs_execute = require_fn(code, "execute", Some("hscript.Interp"))?;
    let hs_setvar = require_fn(code, "setVar", Some("hscript.Interp"))?;
    // The engine NEVER runs a bare interp: Main::init registers FraymakersScriptGlobals.
    // applyInterpreterGlobals as the globals-callback, and runs every program through
    // ApiScript.interpretScript (resets depth/declared, runs exprReturn, TRAPS errors).
    // We mirror that exactly so our top-scope interp is "loaded + ready" like the engine's.
    let hs_apply_globals = require_fn(code, "applyInterpreterGlobals", Some("fraymakers.api.$FraymakersScriptGlobals"))?;
    let hs_interp_script = require_fn(code, "interpretScript", Some("pxf.api.$ApiScript"))?;
    let eval_p0_g = add_string_const(code, "p0");  // bound to player-0 Character before each eval
    let eval_p1_g = add_string_const(code, "p1");  // bound to player-1 Character (null until 2+ players)
    let eval_p2_g = add_string_const(code, "p2");  // bound to player-2 Character (null until 3+ players)
    let eval_p3_g = add_string_const(code, "p3");  // bound to player-3 Character (null until 4 players)
    let eval_match_g = add_string_const(code, "match"); // bound to MatchController.currentMatch each eval
    let eval_chars_g = add_string_const(code, "characters"); // bound to the live character ArrayObj each eval
    let eval_stage_ent_g = add_string_const(code, "stageEntity"); // the raw entity behind it (tooling)
    let eval_match_facade_probe_g = add_string_const(code, "match"); // pre-declared null on the fallback path
    // The command implementations, in hscript (ported from bytecode). Loaded ONCE into
    // the interp after applyInterpreterGlobals; every friendly command calls into these.
    // commands.hsx holds the end-user-facing helpers; the host-owned matchStatus icon
    // link (driven only by the GUI) lives in interpreter::UI_FEED_HSX and is appended
    // here so both parse into the same interp at boot.
    // what this build of the game has no place for, of all that injections can use. it is said
    // where a script's own errors are (`__injectionError`), once every patch has had its turn
    let mut left_out: Vec<String> = Vec::new();
    let wrapper_fit = wrappers_fit(code);
    let broken_wrappers: Vec<&str> = wrapper_fit.iter().filter(|(_, fit)| fit.is_err()).map(|(name, _)| *name).collect();
    left_out.extend(wrapper_fit.iter().filter_map(|(name, fit)| fit.as_ref().err().map(|why| format!("Peptide.{name}: {why}"))));
    left_out.extend(injections::native_parts::unknown("fraymakers"));
    left_out.extend(injections::too_new());
    let commands_g = add_string_const(
        code,
        &format!("ENGINE = \"fraymakers\"; HOOKS = {};\n{}\n{}\n{}", injections::hooks_on(), read_asset("commands.hsx"),
            injections::wrappers::script("fraymakers", &broken_wrappers), interpreter::UI_FEED_HSX),
    );
    // this launch's injections: each script is its own text, loaded after commands.hsx, so one that
    // does not parse leaves the rest standing
    let injection_scripts: Vec<usize> = injections::enabled("fraymakers").iter()
        .flat_map(|s| injections::scripts_for(s, "fraymakers").into_iter().map(|(_, ready)| ready))
        .map(|text| add_string_const(code, &text)).collect();
    // the last script to load says what was left out. its text is not known until every patch
    // has had its turn, so it starts as nothing and is written at the end (`left_out`)
    let left_out_script_g = add_string_const(code, "0; /* what was left out */");
    left_out.extend(override_problems(code));
    let injection_scripts: Vec<usize> = injection_scripts.into_iter().chain([left_out_script_g]).collect();
    let injection_error_g = add_string_const(code, "__injectionError");
    // the pictures injections draw are read once and kept for the life of the game, not for the
    // life of one interpreter: a script keeps them in `__loaded`, which is handed to every
    // new interpreter and taken back once its scripts have loaded
    let picture_store_name_g = add_string_const(code, "__loaded");
    let g_picture_store = { code.globals.push(hlbc::types::RefType(ty::dynamic())); code.globals.len() - 1 };
    let (interp_vars_f, interp_vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
    let interp_vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
    // the game's classes a script can name: the drawing ones commands.hsx draws with, and the
    // ones this launch's injections import. (name as a script sees it, the class's global, its type)
    let mut named_classes: Vec<(String, String)> = [("Graphics", "h2d.Graphics"), ("Text", "h2d.Text"), ("DefaultFont", "hxd.res.DefaultFont"),
        ("__Bitmap", "h2d.Bitmap"), ("__File", "sys.io.File"), ("__PictureFile", "hxd.res.Any"),
        // (the game's own store of what it has loaded: a package dropped from it is read again by the next match that uses it)
        ("__Loaded", "pxf.io.ResourceManager"),
        // (the game's own switches for what it draws over a match: its collision boxes, by kind)
        ("__Drawn", "pxf.core.plugins.DebugUIPlugin"),
        // (the framework's window and its events: a key handed to the window goes through the game's own controls)
        ("__Window", "hxd.Window"), ("__Event", "hxd.Event"), ("__EventKind", "hxd.EventKind"), ("__Type", "Type")]
        .iter().map(|(name, class)| (name.to_string(), class.to_string())).collect();
    // the classes Peptide's own wrappers start from (injections/wrappers.rs)
    named_classes.extend(injections::wrappers::classes("fraymakers"));
    named_classes.extend(injections::imports("fraymakers").into_iter().map(|class| (injections::short_name(&class).to_string(), class)));
    let drawing_classes: Vec<(usize, usize, usize)> = named_classes.iter().filter_map(|(name, class)| {
        let statics = statics_name(class);
        let found = find_statics_global(code, &statics).zip(find_type(code, &statics));
        if found.is_none() {
            eprintln!("connect_edit: no class {class} for a script to name");
        }
        let (class_g, class_t) = found?;
        Some((add_string_const(code, name), class_g, class_t))
    }).collect();
    // Bound into scope so commands.hsx's __eval() can parse+run the user command inside an
    // hscript try/catch (crash-proofing): __interp = the interp itself, __parser = a Parser,
    // __cmd = the raw user command line (set per-eval).
    let eval_interp_g = add_string_const(code, "__interp");
    let eval_parser_g = add_string_const(code, "__parser");
    let eval_cmd_g = add_string_const(code, "__cmd");
    // Crash-proofing: the eval hook wraps parse+exprReturn in a Trap. On ANY error it
    // logs to the engine (Sys.println -> engine log) and returns "ERR: <msg>" to Peptide.
    let eval_td_g = add_string_const(code, "__td"); // Tildebugger statics, for the Engine.log facade
    let err_prefix_g = add_string_const(code, "ERR: ");
    let err_log_prefix_g = add_string_const(code, "[peptide] eval error: ");
    let hs_expr_return = require_fn(code, "exprReturn", Some("hscript.Interp"))?;
    // Tildebugger.log(msg, ?color, ?flag) — the engine console log that Engine.log uses.
    let tilde_log = require_fn(code, "log", Some("pxf.core.$Tildebugger"))?;
    // the array wrapper's constructor, used to reset the interpreter's declared list
    let hs_arr_ctor = find_ctor_of(code, "array wrapper", ty::array_obj())?;
    let (hs_depth_f, hs_declared_f) = (require_field(code, "hscript.Interp", "depth")?, require_field(code, "hscript.Interp", "declared")?);
    let eval_cs_g = add_string_const(code, "CS");  // bound to the CState statics (move-id source)
    let hs_parser_t = require_type(code, "hscript.Parser")?;
    let hs_interp_t = require_type(code, "hscript.Interp")?;
    // the parsed expression has no name to find it by, so it is what the parser gives back
    let hs_expr_t = fn_ret_type(code, hs_parse)? as u32;
    let eval_script_g = add_string_const(code, "1 + 2");
    let eval_prefix_g = add_string_const(code, "E:");
    let eval_nl_g = add_string_const(code, "\n");
    eprintln!("eval: parseString={hs_parse} execute={hs_execute} Parser_t={hs_parser_t} Interp_t={hs_interp_t} Expr_t={hs_expr_t} parserCtor={hs_parser_ctor} interpCtor={hs_interp_ctor}");
    // ---- 'a' command: animation introspection (name + frame index/total) ----
    // Reads Character.animation -> currentAnimation (String) / currentFrame /
    // totalFrames (Int), writes "A:<name> frame <cur>/<total>". Lets the agent (and
    // a modder) see exactly where in an animation the character is — the observation
    // half of the drive-observe-iterate loop. Resolved by name (drift-robust).
    let a_idx = add_int(code, 'a' as i32);
    let anim_t = require_type(code, "pxf.components.Animation")?;
    let char_anim_f = require_field(code, "pxf.entity.Character", "animation")?;
    let anim_name_f = find_field(code, anim_t, "currentAnimation").ok_or_else(|| anyhow::anyhow!("Animation.currentAnimation"))?;
    let anim_cur_f = find_field(code, anim_t, "currentFrame").ok_or_else(|| anyhow::anyhow!("Animation.currentFrame"))?;
    let anim_total_f = find_field(code, anim_t, "totalFrames").ok_or_else(|| anyhow::anyhow!("Animation.totalFrames"))?;
    let a_pre_g = add_string_const(code, "A:");
    let a_frame_g = add_string_const(code, " frame ");
    let a_slash_g = add_string_const(code, "/");
    let a_nomatch_g = add_string_const(code, "A:NOMATCH\n");
    eprintln!("anim: Animation t={anim_t} char.anim.f={char_anim_f} name={anim_name_f} cur={anim_cur_f} total={anim_total_f}");
    // ---- 'f' (anim frame-step) + 'g' (anim resume): animation scrubbing ----
    // `step` pauses playback (Character.pauseAnimationPlayback) and advances one
    // frame via Animation.playFrame(anim, currentFrame+1), then reports A:<name>
    // frame cur/total — frame-by-frame inspection of a move. `play` resumes.
    let f_idx = add_int(code, 'f' as i32);
    let g_idx = add_int(code, 'g' as i32);
    let n_idx = add_int(code, 'n' as i32); // 'addCharacter' command byte (#3)
    let pause_field = require_field(code, "pxf.entity.Character", "pauseAnimationPlayback")?;
    let play_frame = require_fn(code, "playFrame", Some("pxf.components.Animation"))?;
    let g_ack_g = add_string_const(code, "PLAY\n");
    eprintln!("scrub: pauseAnimationPlayback.f={pause_field} playFrame={play_frame}");
    let t_prefix_g = add_string_const(code, "T:");
    let anim_prefix_g = add_string_const(code, "ANIM:"); // per-frame state-change telemetry
    let frame_prefix_g = add_string_const(code, "FRAME:"); // per-frame telemetry (timing parity)
    let bar_g = add_string_const(code, "|");
    let t_nomatch_g = add_string_const(code, "T:NOMATCH\n");
    eprintln!("move/telemetry: Character t={char_entity_t} toState={to_state} getStateName={get_state_name} CState t={cstate_statics_t} g={cstate_global} JAB.field={jab_field} characters.field={characters_field}");
    // ---- 'l' command: synchronous custom-.fra load (headless, no worker thread) ----
    // The async UGC/worker path stalls headless; instead we build a PXF Resource and
    // call Resource.fetchThreaded directly on the main thread (it's synchronous inside:
    // File.getBytes -> PXFResource.createFromBytes -> set_DataAsPxf), then finishLoading
    // + addResource. getPXFResource then returns it with _data populated (spawnPlayer's
    // requirement). See docs/ENGINE_RE_MAP_v2.md.
    let resource_t = require_type(code, "pxf.io.Resource")?;
    // pxf.io.$Resource.__constructor__ (Resource, String id, String path, enc). The
    // findex drifts every recompile (the old pinned 17827 now points at
    // Resource::convertBytesToImageBitmapData → garbage-bytes SIGSEGV), so by name.
    let resource_ctor = require_fn(code, "__constructor__", Some("pxf.io.$Resource"))?;
    let fetch_threaded = require_fn(code, "fetchThreaded", Some("pxf.io.Resource"))?;
    let finish_loading = require_fn(code, "finishLoading", Some("pxf.io.AbstractResource"))?;
    let add_resource = require_fn(code, "addResource", Some("pxf.io.$ResourceManager"))?;
    let rt_statics_t = find_type(code, "pxf.io.$ResourceType")
        .ok_or_else(|| anyhow::anyhow!("pxf.io.$ResourceType type not found"))?;
    let rt_global = code.globals.iter().position(|g| g.0 == rt_statics_t)
        .ok_or_else(|| anyhow::anyhow!("$ResourceType statics global not found"))?;
    let pxf_field = find_field(code, rt_statics_t, "PXF")
        .ok_or_else(|| anyhow::anyhow!("ResourceType.PXF field not found"))?;
    let res_filepath_field = require_field(code, "pxf.io.AbstractResource", "_filePath")?;
    let res_type_field = require_field(code, "pxf.io.AbstractResource", "_type")?;
    let res_isabs_field = require_field(code, "pxf.io.AbstractResource", "_isAbsolute")?;
    let enc241_t = fn_arg_type(code, resource_ctor, 3)?; // the constructor's last argument; passed null
    let l_idx = add_int(code, 'l' as i32);
    let sandbag_id_g = add_string_const(code, cname);
    let sandbag_path_g = add_string_const(code, &char_path);
    let l_prefix_g = add_string_const(code, "L:");
    let l_fail_g = add_string_const(code, "L:FAIL\n");
    let l_cmapnull_g = add_string_const(code, " CMAP:NULL\n");
    let sandbag_pkgid_g = add_string_const(code, &char_pkgid);
    let key_sb_g = add_string_const(code, &format!(" KEY={cname}\n"));
    let key_sbsb_g = add_string_const(code, &format!(" KEY={char_pkgid}\n"));
    let key_unknown_g = add_string_const(code, " KEY=?\n");
    let get_sprite_entity = require_fn(code, "getPXFSpriteEntity", Some("pxf.io.$ResourceManager"))?;
    let spr_ok_g = add_string_const(code, "SPR:1\n");
    let spr_null_g = add_string_const(code, "SPR:0\n");
    // NSPR probe: is the *namespaced* buried-VFX key (private::sandbag.sandbag) cached?
    // (SPR probes the bare "sandbag" key; the buried-VFX ctor reads the namespaced one.)
    let nspr_ok_g = add_string_const(code, "NSPR:1\n");
    let nspr_null_g = add_string_const(code, "NSPR:0\n");
    // sprite-entity fix (safe approach B): set RM.requiredMediaIds=["*"] before fetchThreaded so
    // the engine's OWN media-preload closure (run by finishLoading) preloads all entities into
    // _data.entityMap + the namespaced sprite cache; then re-cache the "sandbag" entity under the
    // BARE key (Character ctor looks up the bare spriteContent). No risky direct preload calls.
    let get_data_as_pxf = require_fn(code, "get_DataAsPxf", Some("pxf.io.AbstractResource"))?;
    // Deterministic sprite-entity builder: cacheSpriteEntityData(pxf, idx:Int) builds entities[idx]
    // into PXFResource.entityMap[entity.#2] (its id) — synchronous, no UnsafeCast, no flaky preload.
    let cache_sprite_entity_data = require_fn(code, "cacheSpriteEntityData", Some("pxf.structs.PXFResource"))?;
    let pxf_entities_field = find_field(code, pxfres_t, "entities")
        .ok_or_else(|| anyhow::anyhow!("PXFResource.entities field not found"))?;
    let cache_sprite_entity = require_fn(code, "cacheSpriteEntity", Some("pxf.io.$ResourceManager"))?;
    let sm_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
    // pxfSpriteEntityCache field (g3508) — for the getPXFSpriteEntity self-heal patch.
    let spritecache_field = find_field(code, code.globals[rm_g].0, "pxfSpriteEntityCache")
        .ok_or_else(|| anyhow::anyhow!("pxfSpriteEntityCache field not found"))?;
    let pxf_entitymap_field = find_field(code, pxfres_t, "entityMap")
        .ok_or_else(|| anyhow::anyhow!("PXFResource.entityMap field not found"))?;
    let reqmedia_field = find_field(code, rm_statics_t, "requiredMediaIds")
        .ok_or_else(|| anyhow::anyhow!("requiredMediaIds field not found"))?;
    let sprite_entity_t = 746usize;      // pxf.structs.PXFSpriteEntity
    let cse_arg3_t = 108usize;           // cacheSpriteEntity 3rd arg type
    let star_g = add_string_const(code, "*");
    // The buried-character Vfx (Character.hx:762) reads spriteContent = statsProps.spriteContent,
    // whose runtime value is getResource().getContent("sandbag") = getFullyQualifiedResourceId(res)
    // + "." + "sandbag" = "private::sandbag.sandbag" (RE: getContent@2185 -> getFQContentId@1789).
    // We already re-cache under that key below — the bug was sourcing the entity from entityMap.get
    // (null), so the re-cache never ran. Fixed to source from getPXFSpriteEntity (SPR:1 non-null).
    let ns_sandbag_g = add_string_const(code, &char_ns_key);
    // resource-identifier (NOT content id) form, for the idempotence probe in the
    // self-bootstrapping 's' command: getPXFResource(this) non-null ⇒ already loaded.
    let _res_resid_g = add_string_const(code, &char_resid);
    // In-session generic char: the `s` handler builds the launch char's strings at RUNTIME
    // from the command's parts[1] (falling back to the baked default char), so successive
    // `s` commands can switch characters without re-injecting. These const pieces + mutable
    // globals support that. customdir is derived from the install dir (no hardcoded path).
    let customdir_g = add_string_const(code, &format!("{install_dir}/custom/"));
    // packages that don't sit at <id>/<id>.fra: (id, path) consts for emit_package_path
    // (fighters and assists load the same way, stages their own)
    let mut moved = |kinds: &[&str]| -> Vec<(usize, usize)> {
        installed.iter()
            .filter(|(id, kind, p)| kinds.contains(&kind.as_str()) && *p != custom_root.join(id).join(format!("{id}.fra")))
            .map(|(id, _, p)| (add_string_const(code, id), add_string_const(code, &p.display().to_string())))
            .collect()
    };
    let moved_packages = moved(&["character", "assist"]);
    let moved_stages = moved(&["stage"]);
    eprintln!("packages: {} installed, {} outside <id>/<id>.fra", installed.len(), moved_packages.len() + moved_stages.len());
    let slash_g = add_string_const(code, "/");
    let frasuffix_g = add_string_const(code, ".fra");
    let testdir_g = test_root.as_ref().map(|t| add_string_const(code, &format!("{}/", t.display())));
    let g_name = code.globals.len();  code.globals.push(hlbc::types::RefType(ty::string())); // String: char name
    let g_resid = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::string())); // String: private::<name>
    let g_pkgid = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::string())); // String: <name>.<name>
    let g_nskey = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::string())); // String: private::<name>.<name>
    let g_path = code.globals.len();  code.globals.push(hlbc::types::RefType(ty::string())); // String: <install>/custom/<name>/<name>.fra
    // deferred multiplayer: extra players (parts[4..]) are spawnPlayer'd into the live match
    // one-per-frame from the per-frame update, because currentMatch is NULL synchronously after
    // startMatch. g_pending_parts = the parts ArrayObj (null when nothing pending); g_pending_idx
    // = next parts index (starts 4); g_pending_port = next player port (starts 1).
    let g_pending_parts = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::array_obj())); // ArrayObj
    let g_pending_idx = code.globals.len();   code.globals.push(hlbc::types::RefType(ty::int()));  // Int
    let g_pending_port = code.globals.len();  code.globals.push(hlbc::types::RefType(ty::int()));  // Int
    // addCharacter (#3): the deferred loop NULLs g_pending_parts when drained, so we keep a copy of
    // the parts ArrayObj here (set alongside g_pending_parts at startMatch). The `n` (addCharacter)
    // command re-arms g_pending from this to spawn one more fighter into the LIVE match on demand.
    let g_saved_parts = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::array_obj())); // ArrayObj
    // `--versus` force flag: set per-launch by the 'S' dispatch byte (true) vs 's' (false); the
    // mode-select reads it to force versus mode even for a 1-2 player roster.
    let g_force_versus = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::boolean())); // Bool
    // resolved assist ref (type 669) stashed from the `s` handler (where the resolve works) so
    // extra players can reuse it — re-resolving an assist mid-match (per-frame) SIGSEGVs.
    let g_pending_assist = code.globals.len(); code.globals.push(hlbc::types::RefType(content_ref_t));
    // p1 stash: the live match's extra (2nd) player Character. Set when the deferred
    // spawnPlayer succeeds, reset to null on each start-match. The eval hook binds the `p1`
    // hscript var from this, instead of indexing the raw Match.characters array (which has no
    // hscript RTTI — its .length reads as garbage, so a bytecode length-guard crashes the frame).
    // Typed like r_ret (the spawnPlayer return register, type 0 = the Dynamic-compatible reg),
    // so the stash SetGlobal from r_ret type-matches and the eval-hook read flows back through
    // r_ret into setVar (which takes Dynamic) with no boxing.
    let g_live_p1 = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::void()));
    eprintln!("sprite-fix: get_DataAsPxf={get_data_as_pxf} cacheEntity={cache_sprite_entity} smGet={sm_get} entityMap.f={pxf_entitymap_field} requiredMediaIds.f={reqmedia_field}");
    eprintln!("load-cmd: Resource t={resource_t} ctor={resource_ctor} fetchThreaded={fetch_threaded} finishLoading={finish_loading} addResource={add_resource} RT.g={rt_global} PXF.field={pxf_field} _filePath={res_filepath_field} _type={res_type_field} _isAbsolute={res_isabs_field}");
    // Reveal-the-match plumbing: the match renders in CoreEngine.gameContainer
    // (added by the always-subscribed gameStarted handler); menuContainer is a
    // sibling painted on top. Hiding menuContainer's h2d display object reveals
    // the match — non-destructively, so currentMatch / the live match stay intact.
    let core_statics_t = code.globals[core_g].0; // pxf.core.$CoreEngine statics
    let menuc_field = find_field(code, core_statics_t, "menuContainer")
        .ok_or_else(|| anyhow::anyhow!("menuContainer field not found"))?;
    let container_t = find_type(code, "pxf.display.Container")
        .ok_or_else(|| anyhow::anyhow!("pxf.display.Container type not found"))?;
    let dispobj_field = find_field(code, container_t, "displayObject")
        .ok_or_else(|| anyhow::anyhow!("displayObject field not found"))?;
    let h2dobj_t = find_type(code, "h2d.Object")
        .ok_or_else(|| anyhow::anyhow!("h2d.Object type not found"))?;
    let visible_field = find_field(code, h2dobj_t, "visible")
        .ok_or_else(|| anyhow::anyhow!("h2d.Object.visible field not found"))?;
    eprintln!("reveal: CoreEngine t={core_statics_t} menuContainer={menuc_field} Container t={container_t} displayObject={dispobj_field} h2d.Object t={h2dobj_t} visible={visible_field}");

    // Console (Tildebugger) passthrough: Tildebugger.console.runCommand(cmd).
    // ImprovedConsole extends h2d.Console, so the field works as the receiver.
    let run_command = require_fn(code, "runCommand", Some("h2d.Console"))?;
    let set_enabled = require_fn(code, "set_enabled", Some("pxf.core.ImprovedConsole"))?;
    let tilde_global = find_statics_global(code, "pxf.core.$Tildebugger")
        .ok_or_else(|| anyhow::anyhow!("$Tildebugger statics global not found"))?;
    let tilde_t = code.globals[tilde_global].0;
    let console_field = find_field(code, tilde_t, "console")
        .ok_or_else(|| anyhow::anyhow!("Tildebugger.console field not found"))?;
    let console_t = code.types[tilde_t]
        .get_type_obj()
        .and_then(|o| o.fields.get(console_field))
        .map(|f| f.t.0)
        .ok_or_else(|| anyhow::anyhow!("console field type missing"))?;
    eprintln!("runCommand={run_command} tilde_t={tilde_t} console_field={console_field} console_t={console_t}");
    // exact type of String.bytes (field 0) — for the GetI8 char-loop register
    let bytes_t = code.types[str_t]
        .get_type_obj()
        .and_then(|o| o.fields.first())
        .map(|fld| fld.t.0)
        .ok_or_else(|| anyhow::anyhow!("String.bytes field missing"))?;
    eprintln!("String.bytes type = {bytes_t}");
    // Read chars via the engine's own charCodeAt(String,i32)->null<i32> (a real
    // function call; raw GetI16/GetI8 opcodes crash when we emit them).
    let char_code_at = require_fn(code, "charCodeAt", Some("String"))?;
    let nulli32_t = {
        let ci = function_index_by_findex(code, char_code_at)
            .ok_or_else(|| anyhow::anyhow!("charCodeAt fn missing"))?;
        code.types[code.functions[ci].t.0]
            .get_type_fun()
            .map(|tf| tf.ret.0)
            .ok_or_else(|| anyhow::anyhow!("charCodeAt has no return type"))?
    };
    eprintln!("charCodeAt={char_code_at} ret(null<i32>)={nulli32_t}");

    // Persistent global for the socket (survives past the frame; the poll loop
    // reads it later) + a once-guard bool so the connect runs a single time.
    let g_sock = code.globals.len();
    code.globals.push(hlbc::types::RefType(sock_t));
    let g_done = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::boolean())); // Bool
    // ready flag: set true by MainMenu.__constructor__ (content load complete).
    // Commands are not processed until this is set (they buffer in TCP).
    let g_ready = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::boolean())); // Bool
    // one-shot guard: once a match goes live we tear down the leftover menu stack
    // (MainMenu/Local Play/etc.) so the match scene underneath becomes visible.
    let g_shown = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::boolean())); // Bool
    // Loaded-character sprite-cache key (e.g. "private::<id>.<id>"), set by the load
    // for WHATEVER char `s` loads. The getPXFSpriteEntity self-heal falls back to this
    // on a cache miss — generic, not sandbag-specific. Null until a char is loaded.
    let g_loaded_spritekey = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::string())); // String
    // line-command buffer: "startMatch" takes runtime args (char/stage/assist) sent
    // over the socket. We accumulate the arg bytes into a haxe.io.Bytes scratch
    // buffer, then getString() it into a real String to split + parse.
    let bytes_t2 = require_type(code, "haxe.io.Bytes")?;
    let g_buf = code.globals.len();
    code.globals.push(hlbc::types::RefType(bytes_t2)); // haxe.io.Bytes
    let g_blen = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::int())); // Int
    // Legacy one-shot guard global (now unused — see MULTI-LAUNCH note at the `s`
    // handler). Retained so harness global indices stay stable across the rest of
    // connect_edit; the `s` command may be sent repeatedly to start successive matches.
    let g_launched = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::boolean())); // Bool
    // Persistent top-scope hscript interpreter: created ONCE (with applyInterpreterGlobals
    // -> the engine's global API), reused for every `e`. Null until first eval. This is the
    // single engine-linked interp into which all commands eventually move as one hscript file.
    let g_interp = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::interp())); // hscript.Interp
    // the interpreters made for compiled scripts, one slot per entity target (four fighters and
    // the stage), each beside the entity it was made for: the next call on the same entity
    // reuses it, so what a line declares is still there on the next, and a new match (new
    // entity objects) gets fresh ones
    let g_made_interp: Vec<usize> = (0..5).map(|_| { let g = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::interp())); g }).collect();
    let g_made_entity: Vec<usize> = (0..5).map(|_| { let g = code.globals.len(); code.globals.push(hlbc::types::RefType(ty::dynamic())); g }).collect();
    // Whether the cached interp is a borrowed CONTENT one. Without this, an `e` sent before the
    // match starts would build the fallback interp and pin it forever, so the sandbox surface
    // would never appear no matter what was running later.
    let g_interp_is_content = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::boolean())); // Bool

    // Injected HELD-control bitmask for the input-override handler ('i'). The
    // epilogue appended to Character.updateGameInput ORs this into
    // m_heldControls.buttons every frame and pulses its rising edge into
    // m_pressedControls, so the engine's own InputResolver maps it to actions
    // (NOT a synthetic keypress). 0 = no injection; an Int global defaults to 0.
    let g_inject_held = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::int())); // Int
    // HOW MANY FRAMES PER TICK. The 'u' command sets this; the block at the head of the original
    // update runs the engine's own per-frame update that many times before the tick's own run,
    // so a test that paces on the engine's frame count arrives sooner and measures the same.
    // 0/1 = the engine's own rate.
    let g_turbo = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::int())); // Int
    let u_idx = add_int(code, 'u' as i32);
    let u_ok_g = add_string_const(code, "U:OK\n");
    // 'j': an eval INSIDE one entity's own script interpreter (its locals, its `self`), chosen by
    // a letter after the verb: 's' the stage, '0'..'3' a character by slot
    let j_idx = add_int(code, 'j' as i32);
    let j_noint_g = add_string_const(code, "ERR: that entity has no script interpreter (its script is compiled into the engine)");
    let j_noent_g = add_string_const(code, "ERR: no such entity (no match, or no fighter in that slot)");
    let j_bind_names: Vec<usize> = ["exports"].iter().map(|n| add_string_const(code, n)).collect();
    let j_self_g = add_string_const(code, "self");
    let j_match_g = add_string_const(code, "match");

    let j_script_g = add_string_const(code, "script");
    let core_update_fx = require_fn(code, "update", Some("pxf.core.CoreApp"))?;
    let turbo_k_idx: Vec<usize> = (1..8).map(|k| add_int(code, k)).collect();
    // 'i' (input) command byte + the ASCII/scale constants its decimal-mask parser needs.
    let i_idx = add_int(code, 'i' as i32);
    let i_zero_char = add_int(code, '0' as i32);
    let i_nine_char = add_int(code, '9' as i32);
    let i_ten = add_int(code, 10);
    let i_ok_g = add_string_const(code, "I:OK\n");

    // Inject into the per-frame update (post-boot), NOT onLoaded: networking
    // string/host calls SIGSEGV during early config-load, but are fine once the
    // engine is fully up. The connect runs once (guard); the recv runs every frame.
    let update_fx = require_fn(code, "update", Some("fraymakers.Main"))?;
    let fidx = function_index_by_findex(code, update_fx)
        .ok_or_else(|| anyhow::anyhow!("update@{update_fx} not found"))?;
    let f = &mut code.functions[fidx];

    // regs 0-13: done,true,sock,host,port,out,ret,ip,byte,blockf,sock2,handle,c,zero
    // 14 str, 15 enc(unused), 16 len, 17 bytes(hl.Bytes=14), 18 sidx, 19 one, 20 off, 21 ch
    // ...22 nulli32_t 23 tilde 24 console | launch regs:
    // 25 ref0(669) 26 ref1(669) 27 pdyn(4366) 28 dynv(9) 29 pvirt(1957) 30 player(2536)
    // 31 typev(8) 32 natarr(11) 33 arr(38) 34 cfgdyn(4366) 35 cfgvirt(675) 36 config(668)
    // 37 settings(6738) 38 nullstr(13) 39 int(3)
    // ...40 matchRules value (dmr_field_t) 41 $MatchSettings statics (ms_statics_t) 42 assist ref(669)
    // 43 $MatchController statics (mc_statics_t) 44 currentMatch (match_t)
    // 45 CoreEngine statics (core_statics_t) 46 menuContainer (container_t) 47 displayObject (h2dobj_t)
    // 48 mode (mode_t=3522) 49 modeConfig virtual (1194) 50 startMatch config virtual (4482)
    // 51 Bytes scratch (bytes_t2) 52 ArrayObj split parts (38) 53 String scratch (delim/arg) 54 dyn element
    // 55 name 56 pkgid 57 candidate 58 resId (all String) 59 null<i32> 60 PXFResource (existence check)
    // 61 keys-iterator(unused) 62 key(String) 63 contentMap(StringMap) 64 bool 65 RM statics
    // 66 pool (ArrayObj=38); 67 pool.array (NativeArray=11); 68 pool elem (absres_t=394)
    // 69 Character (char_entity_t); 70 $CState statics (cstate_statics_t)
    // 71 Resource (resource_t); 72 $ResourceType statics (rt_statics_t); 73 enc Ref<ResourceType> (t241)
    let base = add_regs(f, &[ty::boolean(), ty::boolean(), sock_t, host_t, ty::int(), out_t, ty::void(), ty::int(), ty::int(), ty::boolean(), sock_t, handle_t, ty::int(), ty::int(), str_t, enc_t, ty::int(), bytes_t, ty::int(), ty::int(), ty::int(), ty::int(), nulli32_t, tilde_t, console_t, content_ref_t, content_ref_t, ty::dynobj(), ty::dynamic(), player_virt_t, made_player_config_t, ty::type_(), ty::array(), ty::array_obj(), ty::dynobj(), match_settings_virt_t, spare_obj_t, spare_obj2_t, ty::string(), ty::int(), dmr_field_t, ms_statics_t, content_ref_t, mc_statics_t, match_t, core_statics_t, container_t, h2dobj_t, mode_t, mode_config_virt_t, start_config_virt_t, bytes_t2, ty::array_obj(), str_t, ty::void(), str_t, str_t, str_t, str_t, nulli32_t2, pxfres_t, keysiter_t, str_t, stringmap_t, ty::boolean(), rm_statics_t, ty::array_obj(), ty::array(), absres_t, char_entity_t, cstate_statics_t, resource_t, rt_statics_t, enc241_t, sprite_entity_t, cse_arg3_t]);
    let rr = |i: u32| Reg(base + i);
    // eval regs: hscript Parser, Interp, Expr (parseString result), Dynamic (execute result).
    // Appended after the main block so every existing rr(i) index is unchanged.
    let eval_regs_base = add_regs(f, &[hs_parser_t as usize, hs_interp_t as usize, hs_expr_t as usize, ty::dynamic()]);
    let (e_parser, e_interp, e_expr, e_result) =
        (Reg(eval_regs_base), Reg(eval_regs_base + 1), Reg(eval_regs_base + 2), Reg(eval_regs_base + 3));
    // Scratch for the `stage` binding (a typed Field read needs a register of the field's type).
    let stage_reg = Reg(add_regs(f, &[stage_entity_t]));
    // one register per api class statics, each of exactly that statics type
    let cached_interp_reg = Reg(add_regs(f, &[ty::interp()]));   // hscript.Interp
    // one register per drawing class, of that class's own type
    let drawing_regs: Vec<Reg> = drawing_classes.iter().map(|(_, _, class_t)| Reg(add_regs(f, &[*class_t]))).collect();
    let picture_base = add_regs(f, &[ty::dynamic(), interp_vars_t]);
    let (picture_store_reg, interp_vars_reg) = (Reg(picture_base), Reg(picture_base + 1));
    let borrow_entity_reg = Reg(add_regs(f, &[entity_base_t]));
    let apiscript_reg = Reg(add_regs(f, &[api_script_t]));
    let runner_iface_reg = Reg(add_regs(f, &[runner_iface_t]));
    let hscript_runner_reg = Reg(add_regs(f, &[hscript_runner_t]));
    // PlayerConfig scratch for post-start spawnPlayer of extra players.
    let cfg_pc_reg = Reg(add_regs(f, &[player_config_t]));
    // a stage load's media list: the native array (type 11) and its wrapper (type 38), its own
    // registers so the parts array it runs beside stays untouched
    let media_base = add_regs(f, &[ty::array(), ty::array_obj()]);
    let (media_arr, media_obj) = (Reg(media_base), Reg(media_base + 1));
    // a custom assist's load: its name, and the loaded fighter's sprite key kept across it
    let assist_base = add_regs(f, &[ty::string(), ty::string()]);
    let (assist_name_reg, kept_key_reg) = (Reg(assist_base), Reg(assist_base + 1));
    // the launch's "is it there" check: the resource manager and its pool, read, never asked to load
    let pool_base = add_regs(f, &[rm_statics_t, poolhash_t]);
    let (rm_reg, pool_reg) = (Reg(pool_base), Reg(pool_base + 1));
    // an extra player's own fighter and assist names, and the assist reference it plays with
    let extra_base = add_regs(f, &[ty::string(), ty::string(), content_ref_t]);
    let (extra_name_reg, extra_assist_reg, extra_assist_ref) = (Reg(extra_base), Reg(extra_base + 1), Reg(extra_base + 2));
    // Scratch for the headless pre-match loading-screen factory set: the MatchController
    // statics object + the factory closure (typed as loadingScreenFactory's function type).
    let ls_regs_base = add_regs(f, &[mc_statics_t, lsf_field_t]);
    let (ls_mc_reg, ls_fac_reg) = (Reg(ls_regs_base), Reg(ls_regs_base + 1));
    let (r_done, r_true, r_sock, r_host, r_port, r_out, r_ret, r_ip, r_byte, r_blockf, r_sock2, r_handle, r_c, r_zero) =
        (rr(0), rr(1), rr(2), rr(3), rr(4), rr(5), rr(6), rr(7), rr(8), rr(9), rr(10), rr(11), rr(12), rr(13));

    use hlbc::types::{RefFun, RefField, RefInt, RefGlobal, ValBool};
    // Emit a content-id resolver into `ops`: reads the String in reg `name`, writes
    // a content-ref (669) into reg `out`. If the name already has "::" it's parsed
    // as a full id; otherwise it's expanded to package.id (bare "x" -> "x.x") and
    // each namespace prefix is tried, picking the first whose resource exists.
    // Scratch: rr16,39(int) rr53,56,57,58(String) rr59(null<i32>) rr60(PXFResource); rr38 must be null.
    let nsp = ns_prefixes.clone();
    // cmap_field selects which per-type StringMap to search for a bare id
    // (characterPxfContentMap / assistPxfContentMap / stagePxfContentMap).
    let emit_resolve = |ops: &mut Vec<Opcode>, name: u32, out: u32, cmap_field: usize| {
        let r = |i: u32| Reg(base + i);
        // "::" present? -> full id
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(colon2_g) });
        ops.push(Opcode::Null { dst: r(59) });
        ops.push(Opcode::Call3 { dst: r(16), fun: RefFun(indexof_fn), arg0: r(name), arg1: r(53), arg2: r(59) });
        ops.push(Opcode::Int { dst: r(39), ptr: RefInt(zero_idx) });
        let j_full = ops.len();
        ops.push(Opcode::JSGte { a: r(16), b: r(39), offset: 0 });
        // "." present? -> use name as pkgid (prefix path); else registry-search by bare id
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(dot_g) });
        ops.push(Opcode::Null { dst: r(59) });
        ops.push(Opcode::Call3 { dst: r(16), fun: RefFun(indexof_fn), arg0: r(name), arg1: r(53), arg2: r(59) });
        ops.push(Opcode::Int { dst: r(39), ptr: RefInt(zero_idx) });
        let j_pkgname = ops.len();
        ops.push(Opcode::JSGte { a: r(16), b: r(39), offset: 0 });
        // BARE NAME (no "."): prefix expansion + cmap check.
        // For each namespace prefix (custom::, public::, global::), build the full id,
        // call getPXFResource to get a properly-typed PXFResource (r(60)), read
        // cmap_field from it (safe because getPXFResource returns pxfres_t). Accept
        // only if both resource AND cmap are non-null — this rejects stubs that loaded
        // under a different namespace without a populated content map. Last prefix
        // (global::) is always accepted as-is (fallback).
        // Jump wiring: each null check for prefix k jumps to the START of prefix k+1.
        // Collected in jump_to_next_prefix and patched below after all starts are known.
        // RS_NOTFOUND: pkgid = name + "." + name
        let _l_notfound = ops.len();
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(dot_g) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(name), arg1: r(53) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(56), arg1: r(name) });
        let j_to_prefix = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });                        // -> L_PREFIX
        // L_PKGNAME: pkgid = name (caller already gave package.id)
        let l_pkgname = ops.len();
        ops.push(Opcode::Mov { dst: r(56), src: r(name) });
        // L_PREFIX: try each namespace prefix with pkgid in r56.
        // getPXFResource returns pxfres_t → Field on cmap_field is safe (no cast needed).
        let l_prefix = ops.len();
        let mut found_pref = vec![];
        let mut prefix_starts = vec![];
        // (j_op, target_prefix_index): j_op is a JNull that should jump to prefix[target_prefix_index]
        let mut jump_to_next_prefix: Vec<(usize, usize)> = vec![];
        let n = nsp.len();
        for (k, &pref) in nsp.iter().enumerate() {
            let prefix_start = ops.len();
            prefix_starts.push(prefix_start);
            ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(pref) });
            ops.push(Opcode::Call2 { dst: r(57), fun: RefFun(str_add), arg0: r(53), arg1: r(56) });
            ops.push(Opcode::Call2 { dst: r(out), fun: RefFun(parseresid_fn), arg0: r(57), arg1: r(38) });
            if k + 1 < n {
                ops.push(Opcode::Call1 { dst: r(58), fun: RefFun(getresid_fn), arg0: r(out) });
                ops.push(Opcode::Call1 { dst: r(60), fun: RefFun(getpxf_fn), arg0: r(58) });
                // LOAD-ON-DEMAND: getpxf null means the resource is in the pool (constructed
                // by importManifest) but its media was skipped by the boot required-load
                // filter (all public::). Load it synchronously — getResourceByID(resid,null)
                // -> cast to Resource -> fetchThreaded (sync read+decode) -> finishLoading —
                // then re-getpxf. r58 is the canonical pool key, so this matches whatever the
                // resolver would look up. Already-loaded resources (e.g. the self-bootstrapped
                // char) skip via the JNotNull guard; ids not in the pool skip via JNull.
                let j_already = ops.len();
                ops.push(Opcode::JNotNull { reg: r(60), offset: 0 });   // already loaded -> skip load
                ops.push(Opcode::Call2 { dst: r(68), fun: RefFun(getresbyid_fn), arg0: r(58), arg1: r(38) }); // getResourceByID
                let j_notpool = ops.len();
                ops.push(Opcode::JNull { reg: r(68), offset: 0 });      // not in pool -> skip load
                ops.push(Opcode::UnsafeCast { dst: r(71), src: r(68) }); // AbstractResource -> Resource
                ops.push(Opcode::Call1 { dst: r(6), fun: RefFun(fetch_threaded), arg0: r(71) });
                ops.push(Opcode::Call1 { dst: r(6), fun: RefFun(finish_loading), arg0: r(71) });
                ops.push(Opcode::Call1 { dst: r(60), fun: RefFun(getpxf_fn), arg0: r(58) }); // re-fetch
                let l_loaded = ops.len();
                if let Opcode::JNotNull { offset, .. } = &mut ops[j_already] { *offset = l_loaded as i32 - j_already as i32 - 1; }
                if let Opcode::JNull    { offset, .. } = &mut ops[j_notpool] { *offset = l_loaded as i32 - j_notpool as i32 - 1; }
                let j_res_null = ops.len();
                ops.push(Opcode::JNull { reg: r(60), offset: 0 });      // null resource -> next prefix
                jump_to_next_prefix.push((j_res_null, k + 1));
                // r(60) is pxfres_t (returned by getPXFResource) — safe to read cmap_field.
                ops.push(Opcode::Field { dst: r(63), obj: r(60), field: RefField(cmap_field) });
                let j_cmap_null = ops.len();
                ops.push(Opcode::JNull { reg: r(63), offset: 0 });      // null cmap -> next prefix
                jump_to_next_prefix.push((j_cmap_null, k + 1));
                let jf = ops.len();
                ops.push(Opcode::JAlways { offset: 0 });                 // cmap non-null -> DONE
                found_pref.push(jf);
            }
        }
        let j_nsdone = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });
        // L_FULL
        let l_full = ops.len();
        ops.push(Opcode::Call2 { dst: r(out), fun: RefFun(parseresid_fn), arg0: r(name), arg1: r(38) });
        let l_done = ops.len();
        let set = |ops: &mut Vec<Opcode>, at: usize, tgt: usize| {
            let off = tgt as i32 - at as i32 - 1;
            match &mut ops[at] {
                Opcode::JSGte { offset, .. } | Opcode::JFalse { offset, .. }
                | Opcode::JTrue { offset, .. } | Opcode::JNotNull { offset, .. }
                | Opcode::JNull { offset, .. }
                | Opcode::JAlways { offset, .. } => *offset = off,
                _ => unreachable!(),
            }
        };
        set(ops, j_full, l_full);
        set(ops, j_pkgname, l_pkgname);
        set(ops, j_to_prefix, l_prefix);
        set(ops, j_nsdone, l_done);
        // Patch prefix null-jumps to point to the start of the next prefix's code.
        // prefix_starts[k] is the op-index of the first op in prefix k's block.
        for (j_op, target_k) in jump_to_next_prefix {
            if let Some(&tgt) = prefix_starts.get(target_k) {
                set(ops, j_op, tgt);
            }
        }
        for jf in found_pref { set(ops, jf, l_done); }
    };
    // Factored self-bootstrap: load the custom char named in register `name` from
    // <install>/custom/<name>/<name>.fra (sets g_name/g_resid/g_pkgid/g_nskey/g_path, idempotent
    // — skips if already loaded, else builds a PXF Resource + fetchThreaded + finishLoading +
    // caches its sprite entities). Same logic as player 1's inline self-bootstrap below, so extra
    // players (parts[4..]) get their char loaded FRESH in this `s` dispatch — the per-frame spawn
    // then finds it cached (a char loaded in a prior, since-cleaned-up match has a dead sprite
    // cache and crashes when re-spawned).
    // the path in reg `path` is <custom>/<name>/<name>.fra; when no file is there and a package
    // elsewhere under custom/ declares `name`, swap in that package's path. no ops at all when every
    // installed package sits at its own name. a package built to test with (PEPTIDE_TEST_PACKAGES) comes first.
    // scratch: r16/r39 (int), r53/r62 (String), r59 (null int), r64 (Bool)
    let emit_package_path = |ops: &mut Vec<Opcode>, name: u32, path: u32, table: &[(usize, usize)]| {
        let (Some(fs_exists), cmp) = (fs_exists, indexof_fn) else { return };
        if table.is_empty() && testdir_g.is_none() { return; }
        let r = |i: u32| Reg(base + i);
        let mut to_done = Vec::new();
        // a package built to test with, where there is one, before anything under custom/
        if let Some(testdir_g) = testdir_g {
            ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(testdir_g) });
            ops.push(Opcode::Call2 { dst: r(53), fun: RefFun(str_add), arg0: r(53), arg1: r(name) });
            ops.push(Opcode::GetGlobal { dst: r(62), global: RefGlobal(slash_g) });
            ops.push(Opcode::Call2 { dst: r(53), fun: RefFun(str_add), arg0: r(53), arg1: r(62) });
            ops.push(Opcode::Call2 { dst: r(53), fun: RefFun(str_add), arg0: r(53), arg1: r(name) });
            ops.push(Opcode::GetGlobal { dst: r(62), global: RefGlobal(frasuffix_g) });
            ops.push(Opcode::Call2 { dst: r(53), fun: RefFun(str_add), arg0: r(53), arg1: r(62) });
            ops.push(Opcode::Call1 { dst: r(64), fun: RefFun(fs_exists), arg0: r(53) });
            let j_none = ops.len();
            ops.push(Opcode::JFalse { cond: r(64), offset: 0 });
            ops.push(Opcode::Mov { dst: r(path), src: r(53) });
            to_done.push(ops.len());
            ops.push(Opcode::JAlways { offset: 0 });
            let next = ops.len();
            if let Opcode::JFalse { offset, .. } = &mut ops[j_none] { *offset = next as i32 - j_none as i32 - 1; }
        }
        ops.push(Opcode::Call1 { dst: r(64), fun: RefFun(fs_exists), arg0: r(path) });
        to_done.push(ops.len());
        ops.push(Opcode::JTrue { cond: r(64), offset: 0 });
        for &(id_g, path_g) in table {
            // equal = each is found in the other at 0
            ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(id_g) });
            ops.push(Opcode::Int { dst: r(39), ptr: RefInt(zero_idx) });
            ops.push(Opcode::Null { dst: r(59) });
            ops.push(Opcode::Call3 { dst: r(16), fun: RefFun(cmp), arg0: r(name), arg1: r(53), arg2: r(59) });
            let j_next = ops.len();
            ops.push(Opcode::JNotEq { a: r(16), b: r(39), offset: 0 });
            ops.push(Opcode::Call3 { dst: r(16), fun: RefFun(cmp), arg0: r(53), arg1: r(name), arg2: r(59) });
            let j_next2 = ops.len();
            ops.push(Opcode::JNotEq { a: r(16), b: r(39), offset: 0 });
            ops.push(Opcode::GetGlobal { dst: r(path), global: RefGlobal(path_g) });
            to_done.push(ops.len());
            ops.push(Opcode::JAlways { offset: 0 });
            let next = ops.len();
            for j in [j_next, j_next2] {
                if let Opcode::JNotEq { offset, .. } = &mut ops[j] { *offset = next as i32 - j as i32 - 1; }
            }
        }
        let done = ops.len();
        for j in to_done {
            match &mut ops[j] {
                Opcode::JTrue { offset, .. } | Opcode::JAlways { offset } => *offset = done as i32 - j as i32 - 1,
                _ => {}
            }
        }
    };
    let emit_load_char = |ops: &mut Vec<Opcode>, name: u32| {
        let r = |i: u32| Reg(base + i);
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_name), src: r(name) });
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(ns_prefixes[0]) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(53), arg1: r(name) });
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_resid), src: r(56) });
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(dot_g) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(name), arg1: r(53) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(56), arg1: r(name) });
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_pkgid), src: r(56) });
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(ns_prefixes[0]) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(53), arg1: r(56) });
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_nskey), src: r(56) });
        ops.push(Opcode::GetGlobal { dst: r(56), global: RefGlobal(customdir_g) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(56), arg1: r(name) });
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(slash_g) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(56), arg1: r(53) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(56), arg1: r(name) });
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(frasuffix_g) });
        ops.push(Opcode::Call2 { dst: r(56), fun: RefFun(str_add), arg0: r(56), arg1: r(53) });
        emit_package_path(ops, name, 56, &moved_packages);
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_path), src: r(56) });
        ops.push(Opcode::GetGlobal { dst: r(58), global: RefGlobal(g_resid) });
        ops.push(Opcode::Call1 { dst: r(60), fun: RefFun(getpxf_fn), arg0: r(58) });
        let j_skip = ops.len();
        ops.push(Opcode::JNotNull { reg: r(60), offset: 0 });
        ops.push(Opcode::New { dst: r(71) });
        ops.push(Opcode::GetGlobal { dst: r(55), global: RefGlobal(g_name) });
        ops.push(Opcode::GetGlobal { dst: r(56), global: RefGlobal(g_path) });
        ops.push(Opcode::Null { dst: r(73) });
        ops.push(Opcode::Call4 { dst: r_ret, fun: RefFun(resource_ctor), arg0: r(71), arg1: r(55), arg2: r(56), arg3: r(73) });
        ops.push(Opcode::Bool { dst: r(64), value: ValBool(true) });
        ops.push(Opcode::SetField { obj: r(71), field: RefField(res_isabs_field), src: r(64) });
        ops.push(Opcode::GetGlobal { dst: r(72), global: RefGlobal(rt_global) });
        ops.push(Opcode::Field { dst: r(16), obj: r(72), field: RefField(pxf_field) });
        ops.push(Opcode::SetField { obj: r(71), field: RefField(res_type_field), src: r(16) });
        ops.push(Opcode::Type { dst: r(31), ty: RT(ty::string()) });
        ops.push(Opcode::Int { dst: r(39), ptr: RefInt(one_idx) });
        ops.push(Opcode::Call2 { dst: r(32), fun: RefFun(alloc_array_fn), arg0: r(31), arg1: r(39) });
        ops.push(Opcode::Int { dst: r(39), ptr: RefInt(zero_idx) });
        ops.push(Opcode::GetGlobal { dst: r(53), global: RefGlobal(star_g) });
        ops.push(Opcode::SetArray { array: r(32), index: r(39), src: r(53) });
        ops.push(Opcode::Call1 { dst: r(33), fun: RefFun(wrap_array_fn), arg0: r(32) });
        ops.push(Opcode::GetGlobal { dst: r(65), global: RefGlobal(rm_g) });
        ops.push(Opcode::SetField { obj: r(65), field: RefField(reqmedia_field), src: r(33) });
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(fetch_threaded), arg0: r(71) });
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(finish_loading), arg0: r(71) });
        ops.push(Opcode::Call1 { dst: r(60), fun: RefFun(get_data_as_pxf), arg0: r(71) });
        ops.push(Opcode::Field { dst: r(66), obj: r(60), field: RefField(pxf_entities_field) });
        ops.push(Opcode::Field { dst: r(39), obj: r(66), field: RefField(0) });
        ops.push(Opcode::Int { dst: r(16), ptr: RefInt(zero_idx) });
        let loop_ = ops.len();
        let j_ge = ops.len();
        ops.push(Opcode::JSGte { a: r(16), b: r(39), offset: 0 });
        ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(cache_sprite_entity_data), arg0: r(60), arg1: r(16) });
        ops.push(Opcode::Incr { dst: r(16) });
        let j_back = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });
        let done = ops.len();
        ops.push(Opcode::Field { dst: r(63), obj: r(60), field: RefField(pxf_entitymap_field) });
        let j_emap = ops.len();
        ops.push(Opcode::JNull { reg: r(63), offset: 0 });
        ops.push(Opcode::GetGlobal { dst: r(55), global: RefGlobal(g_name) });
        ops.push(Opcode::Call2 { dst: r(28), fun: RefFun(sm_get), arg0: r(63), arg1: r(55) });
        let j_ent = ops.len();
        ops.push(Opcode::JNull { reg: r(28), offset: 0 });
        ops.push(Opcode::UnsafeCast { dst: r(74), src: r(28) });
        ops.push(Opcode::Null { dst: r(75) });
        ops.push(Opcode::GetGlobal { dst: r(55), global: RefGlobal(g_name) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: r(55), arg1: r(74), arg2: r(75) });
        ops.push(Opcode::GetGlobal { dst: r(55), global: RefGlobal(g_pkgid) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: r(55), arg1: r(74), arg2: r(75) });
        ops.push(Opcode::GetGlobal { dst: r(55), global: RefGlobal(g_nskey) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: r(55), arg1: r(74), arg2: r(75) });
        let addres = ops.len();
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(add_resource), arg0: r(71) });
        ops.push(Opcode::GetGlobal { dst: r(55), global: RefGlobal(g_nskey) });
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_loaded_spritekey), src: r(55) });
        let skip = ops.len();
        if let Opcode::JNotNull { offset, .. } = &mut ops[j_skip] { *offset = skip as i32 - j_skip as i32 - 1; }
        if let Opcode::JSGte  { offset, .. } = &mut ops[j_ge]   { *offset = done as i32 - j_ge as i32 - 1; }
        if let Opcode::JAlways{ offset, .. } = &mut ops[j_back] { *offset = loop_ as i32 - j_back as i32 - 1; }
        if let Opcode::JNull  { offset, .. } = &mut ops[j_emap] { *offset = addres as i32 - j_emap as i32 - 1; }
        if let Opcode::JNull  { offset, .. } = &mut ops[j_ent]  { *offset = addres as i32 - j_ent as i32 - 1; }
    };
    // ---- once-guard + connect + auth handshake (runs a single time) ----
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_done, global: RefGlobal(g_done) },   // 0
        Opcode::JTrue { cond: r_done, offset: 0 },                      // 1 -> L_RECV (patched)
        Opcode::Bool { dst: r_true, value: ValBool(true) },             // 2
        Opcode::SetGlobal { global: RefGlobal(g_done), src: r_true },   // 3
        Opcode::Call0 { dst: r_ret, fun: RefFun(socket_init) },
        Opcode::New { dst: r_sock },
        Opcode::Call1 { dst: r_ret, fun: RefFun(sock_init_method), arg0: r_sock },
        Opcode::New { dst: r_host },
        Opcode::Int { dst: r_ip, ptr: RefInt(ip_const) },
        Opcode::SetField { obj: r_host, field: RefField(ip_field), src: r_ip },
        Opcode::Int { dst: r_port, ptr: RefInt(port_idx) },
        Opcode::Call3 { dst: r_ret, fun: RefFun(connect), arg0: r_sock, arg1: r_host, arg2: r_port },
        Opcode::SetGlobal { global: RefGlobal(g_sock), src: r_sock },
        // setBlocking(false) so the per-frame recv never blocks the render loop
        Opcode::Bool { dst: r_blockf, value: ValBool(false) },
        Opcode::Call2 { dst: r_ret, fun: RefFun(set_blocking), arg0: r_sock, arg1: r_blockf },
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },
    ];
    // Send AUTH/HELLO from a real String via a char-loop (writeByte of s.bytes[i*2])
    // — avoids the crashing Bytes.ofString/utf16_to_utf8 native.
    let _ = (r_byte, write_str); // (kept for reference; unused now)
    // Send AUTH/HELLO via writeString of a REAL String object (GetGlobal of a
    // string constant). Now that the String is valid, ofString should work.
    let _ = (one_idx, bytes_t, char_code_at, nulli32_t);
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(hello_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // (READY + g_ready are NOT sent here — too early: the TrainingMode mode resource
    // and other required match content aren't loaded until the second boot-load pass,
    // whose onComplete is Main.onLoaded. We signal READY from onLoaded instead, after
    // required content is loaded but before launchScreen builds the Title.)
    let _ = ready_g;
    // allocate the line-command buffer once (haxe.io.Bytes.alloc(512))
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(buf_cap_idx) });
    ops.push(Opcode::Call1 { dst: rr(51), fun: RefFun(bytes_alloc), arg0: rr(16) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_buf), src: rr(51) });
    // the menu teardown below is for a match a launch command started: it is armed by that
    // command and by nothing else. a match the game starts through its own menus (a normal
    // match, the stress test) keeps the menus it put up, some of which it draws over the match
    ops.push(Opcode::Bool { dst: rr(1), value: ValBool(true) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_shown), src: rr(1) });

    // ---- per-frame receive (runs every frame, but only once load-complete) ----
    let idx_recv = ops.len();
    // gate: if !g_ready (MainMenu not constructed yet) -> skip (cmds buffer in TCP)
    ops.push(Opcode::GetGlobal { dst: rr(9), global: RefGlobal(g_ready) });
    let idx_jready = ops.len();
    ops.push(Opcode::JFalse { cond: rr(9), offset: 0 });               // not ready -> L_ORIG
    // reveal-once: the mode's MATCH_STARTED flow removes the menu *background*, but
    // the menu *screens* (MainMenu) remain because we launched the mode without the
    // menu navigation that normally pops them. Once a match is live, destroy the
    // leftover active menu screens. (The match is mode-owned now, so this no longer
    // orphans it the way it did with the bare MatchController path.)
    ops.push(Opcode::GetGlobal { dst: rr(9), global: RefGlobal(g_shown) });
    let idx_jshown = ops.len();
    ops.push(Opcode::JTrue { cond: rr(9), offset: 0 });                // already done -> recv
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) }); // currentMatch
    let idx_jnomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });                // no match yet -> recv
    ops.push(Opcode::Call0 { dst: r_ret, fun: RefFun(destroymenus_fn) });        // destroyAllActiveMenus
    ops.push(Opcode::Bool { dst: rr(1), value: ValBool(true) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_shown), src: rr(1) });
    let idx_after_reveal = ops.len();
    if let Opcode::JTrue { offset, .. } = &mut ops[idx_jshown] { *offset = idx_after_reveal as i32 - idx_jshown as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_jnomatch] { *offset = idx_after_reveal as i32 - idx_jnomatch as i32 - 1; }
    if FM_MULTIPLAYER {
    // ---- deferred extra-player spawn: spawnPlayer ONE pending char per frame, once the match
    // is live (currentMatch is null synchronously after startMatch). Serialized one-per-frame so
    // each char's media loads alone (no threaded-load race). g_pending_parts = parts ArrayObj
    // (null = idle); g_pending_idx walks parts[4..]; g_pending_port = next port.
    ops.push(Opcode::GetGlobal { dst: rr(33), global: RefGlobal(g_pending_parts) });
    let idx_pend_jidle = ops.len();
    ops.push(Opcode::JNull { reg: rr(33), offset: 0 });                          // nothing pending -> end
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) }); // currentMatch
    let idx_pend_jnomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });                          // match not live yet -> end
    ops.push(Opcode::GetGlobal { dst: rr(16), global: RefGlobal(g_pending_idx) });
    ops.push(Opcode::Field { dst: rr(39), obj: rr(33), field: RefField(0) });    // parts.length
    let idx_pend_jclear = ops.len();
    ops.push(Opcode::JSGte { a: rr(16), b: rr(39), offset: 0 });                 // idx >= length -> clear
    ops.push(Opcode::Field { dst: rr(67), obj: rr(33), field: RefField(1) });    // parts.array (native)
    ops.push(Opcode::GetArray { dst: rr(55), array: rr(67), index: rr(16) });    // name = parts[idx]
    // RM.requiredMediaIds = ["*"] so emit_resolve's load-on-demand pulls the char's FULL media
    // (sprite entities). A partial load crashes cacheSpriteEntityData/processSpriteSheets when
    // the char is then realized. Same thing the self-bootstrap does for player 1.
    ops.push(Opcode::Type { dst: rr(31), ty: RT(ty::string()) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(one_idx) });
    ops.push(Opcode::Call2 { dst: rr(32), fun: RefFun(alloc_array_fn), arg0: rr(31), arg1: rr(39) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(star_g) });
    ops.push(Opcode::SetArray { array: rr(32), index: rr(39), src: rr(53) });
    ops.push(Opcode::Call1 { dst: rr(33), fun: RefFun(wrap_array_fn), arg0: rr(32) });
    ops.push(Opcode::GetGlobal { dst: rr(65), global: RefGlobal(rm_g) });
    ops.push(Opcode::SetField { obj: rr(65), field: RefField(reqmedia_field), src: rr(33) });
    emit_resolve(&mut ops, 55, 26, char_cmap_field);                            // char ref (load-on-demand)
    // ONE-SHOT MR: past emit_resolve
    ops.push(Opcode::GetGlobal { dst: r_sock2, global: RefGlobal(g_sock) });
    let idx_mr_js = ops.len();
    ops.push(Opcode::JNull { reg: r_sock2, offset: 0 });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(mr_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_mr_d = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_mr_js] { *offset = idx_mr_d as i32 - idx_mr_js as i32 - 1; }
    // assist ref = the one the `s` handler already resolved for player 1 (stashed in
    // g_pending_assist) — the HUD DamageCounter.generateAssistSprite reads it, so a null assist
    // null-derefs `.namespace`; re-resolving it here (per-frame) SIGSEGVs, so reuse the stash.
    ops.push(Opcode::GetGlobal { dst: rr(42), global: RefGlobal(g_pending_assist) });
    // NULL-ASSIST GUARD: a null assist would crash Fraymakers' HUD (DamageCounter) in spawnPlayer.
    // Instead, emit the enhanced Peptide RESDIAG message and skip this player (idx still advances
    // at `idx_pend_advance` below, so we don't retry it forever).
    let idx_na_jok = ops.len();
    ops.push(Opcode::JNotNull { reg: rr(42), offset: 0 });               // assist present -> ok
    ops.push(Opcode::GetGlobal { dst: r_sock2, global: RefGlobal(g_sock) });
    let idx_na_jsock = ops.len();
    ops.push(Opcode::JNull { reg: r_sock2, offset: 0 });                 // no socket -> skip diag write
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(null_assist_diag_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_na_jsock_d = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_na_jsock] { *offset = idx_na_jsock_d as i32 - idx_na_jsock as i32 - 1; }
    let idx_na_jadv = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                             // null assist -> skip spawn, advance
    let idx_na_ok = ops.len();
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_na_jok] { *offset = idx_na_ok as i32 - idx_na_jok as i32 - 1; }
    // build the player virtual { character: rr26, assist: rr42, port: g_pending_port } (type 1957)
    // and hand it to the engine factory -> FraymakersPlayerConfig -> spawnPlayer.
    ops.push(Opcode::New { dst: rr(27) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(character_str), src: rr(26) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(assist_str), src: rr(42) });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_pending_port) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(port_str), src: rr(28) });
    // extra player -> team = its port (>=1), distinct from player 1's team 0, so the match
    // treats it as an opponent and inter-player hits register.
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_pending_port) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(team_str), src: rr(28) });
    ops.push(Opcode::ToVirtual { dst: rr(29), src: rr(27) });                    // -> player virtual@1957
    ops.push(Opcode::Call1 { dst: rr(30), fun: RefFun(create_player_config), arg0: rr(29) }); // FraymakersPlayerConfig@2536
    // ONE-SHOT MI: past PlayerConfig factory
    ops.push(Opcode::GetGlobal { dst: r_sock2, global: RefGlobal(g_sock) });
    let idx_mi_js = ops.len();
    ops.push(Opcode::JNull { reg: r_sock2, offset: 0 });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(mi_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_mi_d = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_mi_js] { *offset = idx_mi_d as i32 - idx_mi_js as i32 - 1; }
    ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(spawn_player_fn), arg0: rr(44), arg1: rr(30) });
    // stash the spawned extra player (r_ret) so the eval hook can bind `p1` to it. Read here,
    // before the SP diag reuses r_ret. null (SP:0) is fine — p1 just stays null.
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_live_p1), src: r_ret });
    // ONE-SHOT diag (fires once per extra player, NOT every frame — idx advances right below
    // so it never repeats): SP:1 = spawnPlayer returned a Character, SP:0 = null.
    ops.push(Opcode::GetGlobal { dst: r_sock2, global: RefGlobal(g_sock) });
    let idx_sp1_jsock = ops.len();
    ops.push(Opcode::JNull { reg: r_sock2, offset: 0 });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    let idx_sp1_jnull = ops.len();
    ops.push(Opcode::JNull { reg: r_ret, offset: 0 });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(sp_ok_g) });
    let idx_sp1_jd = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_sp1_n = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(sp_null_g) });
    let idx_sp1_w = ops.len();
    if let Opcode::JNull   { offset, .. } = &mut ops[idx_sp1_jnull] { *offset = idx_sp1_n as i32 - idx_sp1_jnull as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_sp1_jd]    { *offset = idx_sp1_w as i32 - idx_sp1_jd as i32 - 1; }
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_sp1_done = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_sp1_jsock] { *offset = idx_sp1_done as i32 - idx_sp1_jsock as i32 - 1; }
    // advance idx + port (read fresh from globals — emit_resolve clobbered rr16/rr39)
    let idx_pend_advance = ops.len();
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_na_jadv] { *offset = idx_pend_advance as i32 - idx_na_jadv as i32 - 1; }
    ops.push(Opcode::GetGlobal { dst: rr(16), global: RefGlobal(g_pending_idx) });
    ops.push(Opcode::Incr { dst: rr(16) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_idx), src: rr(16) });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_pending_port) });
    ops.push(Opcode::Incr { dst: rr(39) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_port), src: rr(39) });
    let idx_pend_joneframe = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                                     // one spawn per frame -> end
    let idx_pend_clear = ops.len();
    ops.push(Opcode::Null { dst: rr(33) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_parts), src: rr(33) }); // done -> idle
    let idx_pend_end = ops.len();
    if let Opcode::JNull   { offset, .. } = &mut ops[idx_pend_jidle]    { *offset = idx_pend_end as i32 - idx_pend_jidle as i32 - 1; }
    if let Opcode::JNull   { offset, .. } = &mut ops[idx_pend_jnomatch] { *offset = idx_pend_end as i32 - idx_pend_jnomatch as i32 - 1; }
    if let Opcode::JSGte   { offset, .. } = &mut ops[idx_pend_jclear]   { *offset = idx_pend_clear as i32 - idx_pend_jclear as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_pend_joneframe]{ *offset = idx_pend_end as i32 - idx_pend_joneframe as i32 - 1; }
    }
    let _ = (menuc_field, dispobj_field, visible_field);
    ops.push(Opcode::GetGlobal { dst: r_sock2, global: RefGlobal(g_sock) });
    let idx_jnull = ops.len();
    ops.push(Opcode::JNull { reg: r_sock2, offset: 0 });                // not connected -> L_ORIG
    ops.push(Opcode::Field { dst: r_handle, obj: r_sock2, field: RefField(s_field) });
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Int { dst: r_zero, ptr: RefInt(zero_idx) });
    let idx_jslt = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: r_zero, offset: 0 });            // no data (c<0) -> L_ORIG
    let _ = write_byte;
    // dispatch: 'x' -> clean engine exit (no kill -9 wedge); 'p' -> PONG ; 'c' -> ...
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(x_idx) });
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 1 });          // not 'x' -> skip exit (fall to 'p')
    ops.push(Opcode::Call0 { dst: r_ret, fun: RefFun(hxd_exit) });      // hxd.System.exit() — terminates
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(p_idx) });
    let idx_jne_p = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'p' -> 'c' check
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(pong_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // 'c' check (c=='p' falls through here and skips, since c!='c')
    let idx_c_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(c_idx) });
    let idx_jne_c = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'c' -> L_ORIG
    ops.push(Opcode::GetGlobal { dst: rr(23), global: RefGlobal(tilde_global) });
    ops.push(Opcode::Field { dst: rr(24), obj: rr(23), field: RefField(console_field) });
    // enable the console first so its log display exists (handleCommand echoes to it)
    ops.push(Opcode::Bool { dst: rr(9), value: ValBool(true) });
    ops.push(Opcode::Call2 { dst: rr(1), fun: RefFun(set_enabled), arg0: rr(24), arg1: rr(9) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(help_g) });
    ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(run_command), arg0: rr(24), arg1: rr(14) });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(ran_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });

    // 's' (auto mode) / 'S' (--versus, force versus) check -> build a MatchSettings + startMatch.
    // Both run the SAME handler; the only difference is g_force_versus, which the mode-select reads.
    let idx_s_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(s_versus_idx) });
    let idx_j_sv = ops.len();
    ops.push(Opcode::JEq { a: r_c, b: rr(16), offset: 0 });             // 'S' -> force-versus path
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(s_idx) });
    let idx_jne_s = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // neither 's' nor 'S' -> L_ORIG
    // byte == 's': auto mode -> g_force_versus = false
    ops.push(Opcode::Bool { dst: rr(9), value: ValBool(false) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_force_versus), src: rr(9) });
    let idx_jbody = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> shared handler body
    // byte == 'S': force versus -> g_force_versus = true
    let idx_sv_set = ops.len();
    if let Opcode::JEq { offset, .. } = &mut ops[idx_j_sv] { *offset = idx_sv_set as i32 - idx_j_sv as i32 - 1; }
    ops.push(Opcode::Bool { dst: rr(9), value: ValBool(true) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_force_versus), src: rr(9) });
    let idx_body = ops.len();
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_jbody] { *offset = idx_body as i32 - idx_jbody as i32 - 1; }
    use hlbc::types::{RefString as RS, RefType as RT};
    // MULTI-LAUNCH: no one-shot guard. `s` re-runs every time its byte arrives over
    // TCP, so a single session can start successive matches with different args. The
    // socket read consumes the line (the `s` drain loop below reads through the trailing
    // '\n'), so one `s` runs exactly once; only a NEW `s` line re-launches. The
    // self-bootstrap below is idempotent (getPXFResource skip) and createMode +
    // startMatch re-initialize the match each time (verified: two launches, T:STAND, no
    // crash). (Legacy g_launched guard global retained unused to keep global indices stable.)
    let _ = g_launched;
    // NOTE: the self-bootstrap (custom-char load) now runs AFTER the line is read + parts
    // are split (below), so it can load the char NAMED in the `s` args (parts[1]) rather
    // than a fixed baked char — enabling in-session character switching. See the
    // "name-driven self-bootstrap" block further down.
    // refs: parseResourceIdentifier(fullId, null) -> content-ref@669
    ops.push(Opcode::Null { dst: rr(38) });                            // null namespace
    // ---- read the rest of the line ("s <char> <stage> <assist>") into g_buf ----
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_blen), src: rr(39) });
    let idx_s_drain = ops.len();
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Int { dst: r_zero, ptr: RefInt(zero_idx) });
    let idx_s_jslt = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: r_zero, offset: 0 });            // no more data -> S_BUILD
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(nl_idx) });
    let idx_s_jeq = ops.len();
    ops.push(Opcode::JEq { a: r_c, b: rr(16), offset: 0 });             // '\n' -> S_BUILD
    ops.push(Opcode::GetGlobal { dst: rr(51), global: RefGlobal(g_buf) });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_blen) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(bytes_set), arg0: rr(51), arg1: rr(39), arg2: r_c });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_blen) });
    ops.push(Opcode::Incr { dst: rr(39) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_blen), src: rr(39) });
    let idx_s_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> S_DRAIN
    let idx_s_build = ops.len();
    // line = g_buf.getString(0, g_blen, null)
    ops.push(Opcode::GetGlobal { dst: rr(51), global: RefGlobal(g_buf) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetGlobal { dst: rr(16), global: RefGlobal(g_blen) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call4 { dst: rr(14), fun: RefFun(bytes_getstring), arg0: rr(51), arg1: rr(39), arg2: rr(16), arg3: rr(15) });
    // parts = line.split(" ")  -> ArrayObj ; partsArr = parts.array (native, type 11)
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(space_g) });
    ops.push(Opcode::Call2 { dst: rr(52), fun: RefFun(str_split), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::Field { dst: rr(32), obj: rr(52), field: RefField(1) }); // parts.array
    // ---- name-driven self-bootstrap: load the custom char NAMED in parts[1] ------------
    // Build this launch's char strings at RUNTIME: name = parts[1] (the `s` arg), or the
    // baked default char for a bare `s`. Then resid=private::<name>, pkgid=<name>.<name>,
    // nskey=private::<name>.<name>, path=<install>/custom/<name>/<name>.fra. This lets
    // successive `s` commands switch characters in one session. The load is at `s`-dispatch
    // time (not boot), so it adds no boot-time cost.
    ops.push(Opcode::Field { dst: rr(39), obj: rr(52), field: RefField(0) });   // parts.length
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(two_idx) });
    let idx_name_jdef = ops.len();
    ops.push(Opcode::JSLt { a: rr(39), b: rr(16), offset: 0 });                 // <2 tokens -> default char
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(one_idx) });
    ops.push(Opcode::GetArray { dst: rr(55), array: rr(32), index: rr(39) });   // name = parts[1]
    let idx_name_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_name_def = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_id_g) }); // baked default name
    let idx_name_done = ops.len();
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_name_jdef] { *offset = idx_name_def as i32 - idx_name_jdef as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_name_jdone] { *offset = idx_name_done as i32 - idx_name_jdone as i32 - 1; }
    // Player 1's char name = rr55 (parts[1] or default). Extra players ride in trailing
    // space-separated tokens parts[4..] (the host fills stage+assist at parts[2..3]); the
    // characters-array build below reads them with the same parts.array GetArrays used for
    // stage/assist — no String.split (that crashed). g_name drives player 1's self-bootstrap.
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_name), src: rr(55) });
    // resid = "private::" + name
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(ns_prefixes[0]) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(53), arg1: rr(55) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_resid), src: rr(56) });
    // pkgid = name + "." + name
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(dot_g) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(55), arg1: rr(53) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pkgid), src: rr(56) });
    // nskey = "private::" + pkgid
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(ns_prefixes[0]) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(53), arg1: rr(56) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_nskey), src: rr(56) });
    // path = customdir + name + "/" + name + ".fra"
    ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(customdir_g) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(slash_g) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(frasuffix_g) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
    emit_package_path(&mut ops, 55, 56, &moved_packages);
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_path), src: rr(56) });
    // BASE/BUILT-IN CHAR (player 1): if there's no custom/<char>.fra on disk, player 1 is a
    // built-in (e.g. commandervideo) the engine already ships. Detect that HERE by stat'ing the
    // exact file the self-bootstrap would load (char_path) — the patcher owns this decision, no
    // env hand-off from the host (which only the GUI set, leaving the CLI/session path to crash).
    // When it's a base char, skip the custom-fra self-bootstrap UNCONDITIONALLY (running it on a
    // missing file crashes async in finishLoading with null .entities); emit_resolve below loads
    // the base char's media via its public:: load-on-demand (the same path player 2 uses).
    // decided when the launch runs, not when the engine was patched: a session patched for a
    // built-in fighter can still be asked for a custom one, and the other way round
    let base_p1 = !std::path::Path::new(&char_path).exists();
    let idx_basechar_jskip = if let Some(fs_exists) = fs_exists {
        ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(g_path) });
        ops.push(Opcode::Call1 { dst: rr(64), fun: RefFun(fs_exists), arg0: rr(56) });
        let i = ops.len();
        ops.push(Opcode::JFalse { cond: rr(64), offset: 0 });           // no package -> built-in
        Some(i)
    } else if base_p1 {
        let i = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });                        // base p1 -> skip custom load
        Some(i)
    } else { None };
    // self-bootstrap (idempotent): getPXFResource(resid) non-null -> skip the load.
    ops.push(Opcode::GetGlobal { dst: rr(58), global: RefGlobal(g_resid) });
    ops.push(Opcode::Call1 { dst: rr(60), fun: RefFun(getpxf_fn), arg0: rr(58) });
    let idx_s_load_jskip = ops.len();
    ops.push(Opcode::JNotNull { reg: rr(60), offset: 0 });             // already loaded -> L_SKIP_LOAD
    ops.push(Opcode::New { dst: rr(71) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_name) });
    ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(g_path) });
    ops.push(Opcode::Null { dst: rr(73) });
    ops.push(Opcode::Call4 { dst: r_ret, fun: RefFun(resource_ctor), arg0: rr(71), arg1: rr(55), arg2: rr(56), arg3: rr(73) });
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(true) });
    ops.push(Opcode::SetField { obj: rr(71), field: RefField(res_isabs_field), src: rr(64) });
    ops.push(Opcode::GetGlobal { dst: rr(72), global: RefGlobal(rt_global) });
    ops.push(Opcode::Field { dst: rr(16), obj: rr(72), field: RefField(pxf_field) });
    ops.push(Opcode::SetField { obj: rr(71), field: RefField(res_type_field), src: rr(16) });
    // RM.requiredMediaIds = ["*"] so finishLoading's preload populates entityMap
    ops.push(Opcode::Type { dst: rr(31), ty: RT(ty::string()) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(one_idx) });
    ops.push(Opcode::Call2 { dst: rr(32), fun: RefFun(alloc_array_fn), arg0: rr(31), arg1: rr(39) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(star_g) });
    ops.push(Opcode::SetArray { array: rr(32), index: rr(39), src: rr(53) });
    ops.push(Opcode::Call1 { dst: rr(33), fun: RefFun(wrap_array_fn), arg0: rr(32) });
    ops.push(Opcode::GetGlobal { dst: rr(65), global: RefGlobal(rm_g) });
    ops.push(Opcode::SetField { obj: rr(65), field: RefField(reqmedia_field), src: rr(33) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(fetch_threaded), arg0: rr(71) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(finish_loading), arg0: rr(71) });
    ops.push(Opcode::Call1 { dst: rr(60), fun: RefFun(get_data_as_pxf), arg0: rr(71) });
    ops.push(Opcode::Field { dst: rr(66), obj: rr(60), field: RefField(pxf_entities_field) });
    ops.push(Opcode::Field { dst: rr(39), obj: rr(66), field: RefField(0) });   // .length
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(zero_idx) });
    let idx_sl_loop = ops.len();
    let idx_sl_jge = ops.len();
    ops.push(Opcode::JSGte { a: rr(16), b: rr(39), offset: 0 });        // idx >= len -> build_done
    ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(cache_sprite_entity_data), arg0: rr(60), arg1: rr(16) });
    ops.push(Opcode::Incr { dst: rr(16) });
    let idx_sl_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                           // -> build_loop
    let idx_sl_done = ops.len();
    // re-cache the main sprite entity under all 3 spriteContent key forms (buried-VFX fix)
    ops.push(Opcode::Field { dst: rr(63), obj: rr(60), field: RefField(pxf_entitymap_field) });
    let idx_sl_emap_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(63), offset: 0 });                // null entityMap -> addres
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_name) });
    ops.push(Opcode::Call2 { dst: rr(28), fun: RefFun(sm_get), arg0: rr(63), arg1: rr(55) });
    let idx_sl_ent_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(28), offset: 0 });                // null entity -> addres
    ops.push(Opcode::UnsafeCast { dst: rr(74), src: rr(28) });
    ops.push(Opcode::Null { dst: rr(75) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_name) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: rr(55), arg1: rr(74), arg2: rr(75) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_pkgid) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: rr(55), arg1: rr(74), arg2: rr(75) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_nskey) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: rr(55), arg1: rr(74), arg2: rr(75) });
    let idx_sl_addres = ops.len();
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(add_resource), arg0: rr(71) });
    // record the loaded char's sprite-cache key for the generic self-heal fallback
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_nskey) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_loaded_spritekey), src: rr(55) });
    let idx_sl_skip = ops.len();
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_s_load_jskip] { *offset = idx_sl_skip as i32 - idx_s_load_jskip as i32 - 1; }
    if let Some(j) = idx_basechar_jskip {
        match &mut ops[j] {
            Opcode::JAlways { offset } | Opcode::JFalse { offset, .. } => *offset = idx_sl_skip as i32 - j as i32 - 1,
            _ => {}
        }
    }
    if let Opcode::JSGte  { offset, .. } = &mut ops[idx_sl_jge]   { *offset = idx_sl_done as i32 - idx_sl_jge as i32 - 1; }
    if let Opcode::JAlways{ offset, .. } = &mut ops[idx_sl_jback] { *offset = idx_sl_loop as i32 - idx_sl_jback as i32 - 1; }
    if let Opcode::JNull  { offset, .. } = &mut ops[idx_sl_emap_jnull] { *offset = idx_sl_addres as i32 - idx_sl_emap_jnull as i32 - 1; }
    if let Opcode::JNull  { offset, .. } = &mut ops[idx_sl_ent_jnull]  { *offset = idx_sl_addres as i32 - idx_sl_ent_jnull as i32 - 1; }
    // the self-bootstrap reused rr32 for the requiredMediaIds array; restore parts.array
    // (rr52 survived) so the downstream char/stage/assist resolver still sees the tokens.
    ops.push(Opcode::Field { dst: rr(32), obj: rr(52), field: RefField(1) }); // parts.array (restored)
    // ---- close any live match before starting a new one (multi-`s` re-launch) ----
    // Reset the menu-reveal one-shot so THIS launch's loading menu is also dismissed once
    // its match goes live (the reveal logic at the top of the dispatch re-fires next frame).
    ops.push(Opcode::Bool { dst: rr(9), value: ValBool(false) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_shown), src: rr(9) });
    // MatchController.cleanupMatch@18325(currentMatch): removes it from _matches, kills its
    // events, nulls currentMatch, tears down its entities. First launch -> currentMatch null
    // -> skipped. Without this, successive `s` commands stacked matches (old ones never closed).
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });            // MatchController statics
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) }); // currentMatch
    let idx_jnocm = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });                              // none -> skip cleanup
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(cleanupmatch_fn), arg0: rr(44) });        // cleanupMatch(currentMatch)
    let idx_after_cleanup = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_jnocm] { *offset = idx_after_cleanup as i32 - idx_jnocm as i32 - 1; }
    // the eval interpreter is borrowed from the live match's content and cached; a new match
    // has new content, so the cache is marked stale here and the next eval borrows again (kept,
    // it answered every eval against the match that was just torn down). the cached one itself
    // is left in place: clearing it crashed the start of a match with a second, different
    // converted fighter
    ops.push(Opcode::Bool { dst: rr(9), value: ValBool(false) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_interp_is_content), src: rr(9) });
    // ---- create the match mode: createMode({ resource: <mode ref> }) ----
    // Pick trainingmode vs vsmode by roster size at runtime: parts = [s,char0,stage,assist,extras…]
    // so player count N = max(1, parts.length - 3); N >= 3 (parts.length >= 6) -> vsmode (free-for-all,
    // up to 4 players), else trainingmode (1-2, the parity-harness dummy path). PEPTIDE_FORCE_TRAINING
    // bakes trainingmode unconditionally.
    if force_training {
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(trainingmode_g) });
    } else {
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(trainingmode_g) }); // default: training
        // force-versus (`--versus`, the 'S' byte) -> versus regardless of roster size
        ops.push(Opcode::GetGlobal { dst: rr(9), global: RefGlobal(g_force_versus) });
        let idx_mode_force = ops.len();
        ops.push(Opcode::JTrue { cond: rr(9), offset: 0 });                              // forced -> versus
        ops.push(Opcode::Field { dst: rr(16), obj: rr(52), field: RefField(0) });        // parts.length
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(six_idx) });
        let idx_mode_train = ops.len();
        ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });                       // length < 6 -> keep training
        let idx_mode_versus = ops.len();
        if let Opcode::JTrue { offset, .. } = &mut ops[idx_mode_force] { *offset = idx_mode_versus as i32 - idx_mode_force as i32 - 1; }
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(vsmode_g) });         // versus
        let idx_mode_done = ops.len();
        if let Opcode::JSLt { offset, .. } = &mut ops[idx_mode_train] { *offset = idx_mode_done as i32 - idx_mode_train as i32 - 1; }
    }
    ops.push(Opcode::Call2 { dst: rr(25), fun: RefFun(parseresid_fn), arg0: rr(14), arg1: rr(38) }); // mode resource ref
    ops.push(Opcode::New { dst: rr(34) });                             // modeConfig dynobj
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(resource_str), src: rr(25) });
    ops.push(Opcode::ToVirtual { dst: rr(49), src: rr(34) });          // -> modeConfig virtual@1194
    ops.push(Opcode::Call1 { dst: rr(48), fun: RefFun(create_mode), arg0: rr(49) }); // FraymakersMode
    // ---- char/stage/assist refs: honor each `s` arg INDEPENDENTLY, falling back
    // to the baked default for any slot the caller omitted. The old all-or-nothing
    // "need 4 tokens or use ALL baked defaults" branch ignored partial args — e.g.
    // `s mario` self-bootstrapped mario but launched the baked default char/stage/
    // assist. Every slot resolves through emit_resolve (bare-name load-on-demand).
    //
    // CHAR: from g_name, which the name-driven self-bootstrap above already set to
    // parts[1] (the `s` arg) or the baked default — and loaded. So this matches the
    // char that was actually loaded, for both `s <char> …` and a bare `s`.
    // after a resolve: when nothing provides the content (built-in content is loaded on demand
    // inside the resolve, so a resource still missing here exists nowhere), report it and jump
    // past the launch. returns the jump to patch onto the end of the handler
    let emit_require = |ops: &mut Vec<Opcode>, out: u32, fail_g: usize| -> usize {
        // registered in the resource pool under its id: a lookup only, so nothing is loaded or
        // marked as wanted (asking the manager for the resource itself does that, and a load
        // later in the same launch then trips over it)
        ops.push(Opcode::Field { dst: rr(58), obj: rr(out), field: RefField(ref_ns_field) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(colon2_g) });
        ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(58), arg1: rr(53) });
        ops.push(Opcode::Field { dst: rr(53), obj: rr(out), field: RefField(ref_res_field) });
        ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(58), arg1: rr(53) });
        ops.push(Opcode::GetGlobal { dst: rm_reg, global: RefGlobal(rm_g) });
        ops.push(Opcode::Field { dst: pool_reg, obj: rm_reg, field: RefField(poolhash_field) });
        ops.push(Opcode::Call2 { dst: rr(64), fun: RefFun(sm_exists), arg0: pool_reg, arg1: rr(58) });
        let j_ok = ops.len();
        ops.push(Opcode::JTrue { cond: rr(64), offset: 0 });
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(fail_g) });
        ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(getcontentid_fn), arg0: rr(out) });
        ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(nl_g) });
        ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
        ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
        ops.push(Opcode::Null { dst: rr(15) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
        let j_fail = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });
        let ok = ops.len();
        if let Opcode::JTrue { offset, .. } = &mut ops[j_ok] { *offset = ok as i32 - j_ok as i32 - 1; }
        j_fail
    };
    let mut fail_jumps: Vec<usize> = Vec::new();
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(g_name) });
    emit_resolve(&mut ops, 55, 26, char_cmap_field);
    fail_jumps.push(emit_require(&mut ops, 26, fail_char_g));
    // STAGE: parts.length >= 3 ? parts[2] : baked stage default.
    ops.push(Opcode::Field { dst: rr(16), obj: rr(52), field: RefField(0) }); // parts.length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(three_idx) });
    let idx_stage_jdef = ops.len();
    ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });             // <3 tokens -> default
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(two_idx) });
    ops.push(Opcode::GetArray { dst: rr(55), array: rr(32), index: rr(39) }); // parts[2]
    let idx_stage_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_stage_def = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(stage_bare_g) });
    let idx_stage_done = ops.len();
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_stage_jdef] { *offset = idx_stage_def as i32 - idx_stage_jdef as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_stage_jdone] { *offset = idx_stage_done as i32 - idx_stage_jdone as i32 - 1; }
    // CUSTOM STAGE self-bootstrap (only emitted when the baked stage has a custom .fra).
    // rr(55) holds the stage name (parts[2]/baked); we DON'T touch it — the load uses the
    // baked private:: resid + path + bare name, so emit_resolve below still sees rr(55).
    if let Some(fs_exists) = fs_exists {
        // RUNTIME: whatever stage the launch names (rr(55)), if <install>/custom/<name>/<name>.fra
        // is on disk and not in the pool yet, it is loaded here, so a stage published after the
        // boot launches too. idempotent, and never touches rr(32) = parts.array
        ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(ns_prefixes[0]) });
        ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) }); // private::<name>
        ops.push(Opcode::Call1 { dst: rr(60), fun: RefFun(getpxf_fn), arg0: rr(58) });
        let idx_st_jskip = ops.len();
        ops.push(Opcode::JNotNull { reg: rr(60), offset: 0 });                 // already loaded -> skip
        ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(customdir_g) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(slash_g) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(frasuffix_g) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) }); // the path
        emit_package_path(&mut ops, 55, 56, &moved_stages);
        ops.push(Opcode::Call1 { dst: rr(64), fun: RefFun(fs_exists), arg0: rr(56) });
        let idx_st_jnofile = ops.len();
        ops.push(Opcode::JFalse { cond: rr(64), offset: 0 });                   // no such package -> skip
        ops.push(Opcode::New { dst: rr(71) });
        ops.push(Opcode::Null { dst: rr(73) });
        ops.push(Opcode::Call4 { dst: r_ret, fun: RefFun(resource_ctor), arg0: rr(71), arg1: rr(55), arg2: rr(56), arg3: rr(73) });
        ops.push(Opcode::Bool { dst: rr(64), value: ValBool(true) });
        ops.push(Opcode::SetField { obj: rr(71), field: RefField(res_isabs_field), src: rr(64) });
        ops.push(Opcode::GetGlobal { dst: rr(72), global: RefGlobal(rt_global) });
        ops.push(Opcode::Field { dst: rr(16), obj: rr(72), field: RefField(pxf_field) });
        ops.push(Opcode::SetField { obj: rr(71), field: RefField(res_type_field), src: rr(16) });
        // every piece of media preloaded now, as a fighter's is: left to load later, the engine
        // looks the media up again by a path of its own that only <id>/<id>.fra matches
        ops.push(Opcode::Type { dst: rr(31), ty: RT(ty::string()) });
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(one_idx) });
        ops.push(Opcode::Call2 { dst: media_arr, fun: RefFun(alloc_array_fn), arg0: rr(31), arg1: rr(39) });
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(star_g) });
        ops.push(Opcode::SetArray { array: media_arr, index: rr(39), src: rr(53) });
        ops.push(Opcode::Call1 { dst: media_obj, fun: RefFun(wrap_array_fn), arg0: media_arr });
        ops.push(Opcode::GetGlobal { dst: rr(65), global: RefGlobal(rm_g) });
        ops.push(Opcode::SetField { obj: rr(65), field: RefField(reqmedia_field), src: media_obj });
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(fetch_threaded), arg0: rr(71) });
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(finish_loading), arg0: rr(71) });
        ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(add_resource), arg0: rr(71) });
        let idx_st_skip = ops.len();
        if let Opcode::JNotNull { offset, .. } = &mut ops[idx_st_jskip] { *offset = idx_st_skip as i32 - idx_st_jskip as i32 - 1; }
        if let Opcode::JFalse { offset, .. } = &mut ops[idx_st_jnofile] { *offset = idx_st_skip as i32 - idx_st_jnofile as i32 - 1; }
        eprintln!("custom-stage self-bootstrap: emitted for any stage the launch names (baked {sname}: {})", if custom_stage { "custom" } else { "built in" });
        let _ = (stage_resid_g, stage_path_g, stage_bare_g);
    } else {
        eprintln!("custom-stage self-bootstrap: no file check available; only the baked stage loads ({})", custom_stage);
    }
    emit_resolve(&mut ops, 55, 25, stage_cmap_field); // stage ref (loads on demand)
    fail_jumps.push(emit_require(&mut ops, 25, fail_stage_g));
    // ASSIST: parts.length >= 4 ? parts[3] : baked assist default.
    ops.push(Opcode::Field { dst: rr(16), obj: rr(52), field: RefField(0) }); // parts.length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(four_idx) });
    let idx_assist_jdef = ops.len();
    ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });             // <4 tokens -> default
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(three_idx) });
    ops.push(Opcode::GetArray { dst: rr(55), array: rr(32), index: rr(39) }); // parts[3]
    let idx_assist_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_assist_def = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(assist_bare_g) });
    let idx_assist_done = ops.len();
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_assist_jdef] { *offset = idx_assist_def as i32 - idx_assist_jdef as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_assist_jdone] { *offset = idx_assist_done as i32 - idx_assist_jdone as i32 - 1; }
    // a CUSTOM assist: the boot never loads the custom folder, so when a package under it holds
    // the assist named in rr55 (at <id>/<id>.fra or anywhere the package table says) it is loaded
    // here the way a fighter is. a built-in assist has no such file and is left to the resolve.
    // rr55 holds the name again afterwards
    let emit_load_assist = |ops: &mut Vec<Opcode>| {
        let Some(fs_exists) = fs_exists else { return };
        ops.push(Opcode::Mov { dst: assist_name_reg, src: rr(55) });
        ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(customdir_g) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(slash_g) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(frasuffix_g) });
        ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
        emit_package_path(ops, 55, 56, &moved_packages);
        ops.push(Opcode::Call1 { dst: rr(64), fun: RefFun(fs_exists), arg0: rr(56) });
        let j_none = ops.len();
        ops.push(Opcode::JFalse { cond: rr(64), offset: 0 });
        // the fighter's sprite key is what a sprite-cache miss falls back to: keep it the fighter's
        ops.push(Opcode::GetGlobal { dst: kept_key_reg, global: RefGlobal(g_loaded_spritekey) });
        emit_load_char(ops, 55);
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_loaded_spritekey), src: kept_key_reg });
        let none = ops.len();
        if let Opcode::JFalse { offset, .. } = &mut ops[j_none] { *offset = none as i32 - j_none as i32 - 1; }
        ops.push(Opcode::Mov { dst: rr(55), src: assist_name_reg });
    };
    emit_load_assist(&mut ops);
    emit_resolve(&mut ops, 55, 42, assist_cmap_field); // assist ref (loads on demand)
    fail_jumps.push(emit_require(&mut ops, 42, fail_assist_g));
    // patch the line-reader jumps
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_s_jslt] { *offset = idx_s_build as i32 - idx_s_jslt as i32 - 1; }
    if let Opcode::JEq { offset, .. } = &mut ops[idx_s_jeq] { *offset = idx_s_build as i32 - idx_s_jeq as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_s_jback] { *offset = idx_s_drain as i32 - idx_s_jback as i32 - 1; }
    // ---- player config data { character: rr26, assist: rr42, port: 0 } ----
    ops.push(Opcode::New { dst: rr(27) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(character_str), src: rr(26) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(assist_str), src: rr(42) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(port_str), src: rr(28) });
    // team = port (0). MUST be >=0: sanitizePlayerConfig@6250 op112 only skips its getPlayerPortColor
    // branch (which hangs for index>=1) when team>=0. team=port also gives free-for-all distinct teams.
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(team_str), src: rr(28) }); // rr28 = boxed 0
    ops.push(Opcode::ToVirtual { dst: rr(29), src: rr(27) });          // -> player virtual@1957 (player 1)
    // characters = [player1, player2, …, playerN] — ALL roster members go into the INITIAL
    // startMatch array so the engine natively constructs + registers every fighter via
    // _offlineMatchStart@6251 (its per-char loop runs the full PlayerConfig path for each).
    // Player count N = 1 + (parts.length - 4): player0 is parts[1], each extra is parts[4..].
    // Player1 (rr29, self-bootstrapped above) is index 0; each extra name is resolved by id
    // (emit_resolve = load-on-demand) and built into a player virtual with port=team=index.
    //
    // CRITICAL: every array element MUST share the t1957 type rr29 carries. A differently-typed
    // element makes _offlineMatchStart's per-char ToVirtual choke (hang). So store player1 first,
    // then REUSE rr29 for each extra (the array already holds the prior ref, so reuse is safe).
    // rr19=N, rr20=loop index (both Int, untouched by emit_resolve which scratches rr16/rr39).
    // rr32=chars native array (survives resolve). Single-player (length<5) -> N=1 and the loop
    // body never runs, byte-identical to the old size-1 build; a 2-char roster reproduces the old
    // mirror exactly (N=2). 3-4 players is the new path (Fraymakers has 4 ports).
    //
    // N = (length >= 5) ? length - 3 : 1
    ops.push(Opcode::Int { dst: rr(19), ptr: RefInt(one_idx) });             // N = 1 (player0 only)
    ops.push(Opcode::Field { dst: rr(16), obj: rr(52), field: RefField(0) }); // parts.length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(five_idx) });
    let idx_arr_jsolo = ops.len();
    ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });               // length<5 -> N stays 1
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(three_idx) });
    ops.push(Opcode::Sub { dst: rr(19), a: rr(16), b: rr(39) });             // N = length - 3
    let idx_arr_nset = ops.len();
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_arr_jsolo] { *offset = idx_arr_nset as i32 - idx_arr_jsolo as i32 - 1; }
    // alloc chars[N] into rr67 — a register neither emit_load_char nor emit_resolve clobbers, so
    // the array survives each extra's synchronous self-bootstrap below; store player0 at [0].
    ops.push(Opcode::Type { dst: rr(31), ty: RT(player_virt_t) });
    ops.push(Opcode::Call2 { dst: rr(67), fun: RefFun(alloc_array_fn), arg0: rr(31), arg1: rr(19) }); // alloc[N]
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::SetArray { array: rr(67), index: rr(39), src: rr(29) }); // [0]=player0
    // Build players 2..N as UNROLLED, guarded straight-line blocks (Fraymakers has 4 ports, so at
    // most 3 extras). A runtime loop does NOT work here: emitting emit_resolve inside a back-branch
    // corrupts the loop counter at runtime (the static bytecode looks correct, but only one pass
    // runs), so each extra is its own block. For extra k (2..4) the player lands at characters[k-1]
    // from parts[k+2]; the block runs only when N >= k. Each extra is SYNCHRONOUSLY self-bootstrapped
    // (emit_load_char) before it is resolved, so a DISTINCT custom char (not baked as player0) has
    // its media + content map fully loaded before startMatch — without it Match.spawnPlayer
    // null-derefs characterPxfContentMap. emit_load_char is idempotent: a same-as-p0 or base-game
    // char is already loaded and the load is skipped.
    // index pools keyed by extra-player k (k = 2,3,4): guard value k, parts index k+2, slot/port k-1.
    let pk_guard = [two_idx, three_idx, four_idx];   // k    = 2,3,4
    let pk_parts = [four_idx, five_idx, six_idx];     // k+2  = 4,5,6 (parts index)
    let pk_slot  = [one_idx, two_idx, three_idx];     // k-1  = 1,2,3 (port / slot)
    for j in 0..3usize {
        // guard: N (rr19) >= k ? build : skip
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(pk_guard[j]) });
        let idx_skip = ops.len();
        ops.push(Opcode::JSLt { a: rr(19), b: rr(39), offset: 0 });           // N < k -> skip this player
        // name = parts[k+2]  (k=2 -> parts[4])
        ops.push(Opcode::Field { dst: rr(31), obj: rr(52), field: RefField(1) }); // parts.array (native)
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(pk_parts[j]) });
        ops.push(Opcode::GetArray { dst: rr(55), array: rr(31), index: rr(39) }); // parts[k+2] -> rr55
        // `fighter@assist`: this player's own assist. without one it plays player 1's
        ops.push(Opcode::Mov { dst: extra_name_reg, src: rr(55) });
        ops.push(Opcode::Mov { dst: extra_assist_ref, src: rr(42) });
        ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(at_g) });
        ops.push(Opcode::Null { dst: rr(59) });
        ops.push(Opcode::Call3 { dst: rr(16), fun: RefFun(indexof_fn), arg0: rr(55), arg1: rr(53), arg2: rr(59) });
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
        let j_no_at = ops.len();
        ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });
        ops.push(Opcode::ToDyn { dst: rr(59), src: rr(16) });
        ops.push(Opcode::Call3 { dst: extra_name_reg, fun: RefFun(substr_fn), arg0: rr(55), arg1: rr(39), arg2: rr(59) });
        ops.push(Opcode::Incr { dst: rr(16) });
        ops.push(Opcode::Null { dst: rr(59) });
        ops.push(Opcode::Call3 { dst: extra_assist_reg, fun: RefFun(substr_fn), arg0: rr(55), arg1: rr(16), arg2: rr(59) });
        ops.push(Opcode::Mov { dst: rr(55), src: extra_assist_reg });
        emit_load_assist(&mut ops);
        emit_resolve(&mut ops, 55, 26, assist_cmap_field);
        fail_jumps.push(emit_require(&mut ops, 26, fail_assist_g));
        ops.push(Opcode::Mov { dst: extra_assist_ref, src: rr(26) });
        let no_at = ops.len();
        if let Opcode::JSLt { offset, .. } = &mut ops[j_no_at] { *offset = no_at as i32 - j_no_at as i32 - 1; }
        ops.push(Opcode::Mov { dst: rr(55), src: extra_name_reg });
        // synchronously load this char (idempotent). scratches rr31/32/33/39/55/...
        // Skipped when the session's character is BASE content: the load builds a
        // custom/<name>/<name>.fra path, which does not exist for a base-roster fighter, and the
        // resource it hands back is null by the time finishLoading preloads it. base content is
        // already loaded by the ordinary boot this session does anyway.
        // (per player: the baked roster says which of its fighters are custom; a player the
        // bake did not name goes by player 1's kind, as every extra used to)
        if let Some(fs_exists) = fs_exists {
            // a player whose package is on disk (at its own path or where the table says) is
            // loaded; any other is built in. decided as the launch runs
            ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(customdir_g) });
            ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
            ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(slash_g) });
            ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
            ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(55) });
            ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(frasuffix_g) });
            ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(56), arg1: rr(53) });
            emit_package_path(&mut ops, 55, 56, &moved_packages);
            ops.push(Opcode::Call1 { dst: rr(64), fun: RefFun(fs_exists), arg0: rr(56) });
            let j_none = ops.len();
            ops.push(Opcode::JFalse { cond: rr(64), offset: 0 });
            emit_load_char(&mut ops, 55);
            let none = ops.len();
            if let Opcode::JFalse { offset, .. } = &mut ops[j_none] { *offset = none as i32 - j_none as i32 - 1; }
        } else if roster.get(j + 1).map_or(char_is_custom, |c| is_custom(c)) {
            emit_load_char(&mut ops, 55);
        }
        // the name again (emit_load_char scratched rr55/rr31/rr39), then resolve it -> rr26
        ops.push(Opcode::Mov { dst: rr(55), src: extra_name_reg });
        emit_resolve(&mut ops, 55, 26, char_cmap_field);                     // char ref -> rr26
        fail_jumps.push(emit_require(&mut ops, 26, fail_char_g));
        // player virtual { character: rr26, assist: rr42, port: k-1, team: k-1 } -> REUSE rr29
        ops.push(Opcode::New { dst: rr(27) });
        ops.push(Opcode::DynSet { obj: rr(27), field: RS(character_str), src: rr(26) });
        ops.push(Opcode::DynSet { obj: rr(27), field: RS(assist_str), src: extra_assist_ref });
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(pk_slot[j]) });
        ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });                // port = k-1
        ops.push(Opcode::DynSet { obj: rr(27), field: RS(port_str), src: rr(28) });
        // team=port=k-1 (>=1): skips sanitizePlayerConfig's player-border branch; distinct ffa team.
        ops.push(Opcode::DynSet { obj: rr(27), field: RS(team_str), src: rr(28) });
        ops.push(Opcode::ToVirtual { dst: rr(29), src: rr(27) });             // REUSE rr29 (t1957)
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(pk_slot[j]) });
        ops.push(Opcode::SetArray { array: rr(67), index: rr(39), src: rr(29) }); // characters[k-1]
        let idx_after = ops.len();
        if let Opcode::JSLt { offset, .. } = &mut ops[idx_skip] { *offset = idx_after as i32 - idx_skip as i32 - 1; }
    }
    ops.push(Opcode::Call1 { dst: rr(33), fun: RefFun(wrap_array_fn), arg0: rr(67) }); // wrap -> ArrayObj
    // matchSettings = { stage: rr25, matchRules: defaultMatchRules } (virtual@675)
    ops.push(Opcode::New { dst: rr(34) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(stage_str), src: rr(25) });
    ops.push(Opcode::GetGlobal { dst: rr(41), global: RefGlobal(ms_global) });
    ops.push(Opcode::Field { dst: rr(40), obj: rr(41), field: RefField(dmr_field) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(matchrules_str), src: rr(40) });
    // lives + timer from match_settings.conf. Same Int->ToDyn->DynSet path the
    // `port` field uses above; rr39 = int scratch, rr28 = dyn scratch (free here).
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(lives_idx) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(lives_str), src: rr(28) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(time_idx) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(time_str), src: rr(28) });
    // remaining config — same const->ToDyn->DynSet path; values baked from
    // match_settings.conf (interpreter.rs). itemFrequency (Int) + teamAttack (Bool)
    // are the fields the engine's TrainingMode start-flow accepts on a programmatic
    // match. The float fields (damageRatio/startDamage/sizeRatio) are intentionally
    // NOT applied on Fraymakers: TrainingMode's startMatch silently rejects them
    // (they belong to the versus-rules path, which our minimal self-bootstrap launch
    // doesn't drive), so setting them aborts the whole launch. They remain active on
    // SSF2 (versus mode). This is the same "apply the subset each engine supports"
    // OOP outcome as assists being a no-op on SSF2 and stamina a no-op on Fraymakers.
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(itemfreq_idx) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(itemfreq_str), src: rr(28) });
    // teamAttack: rr(64) is the function's Bool scratch (type 7), free past the
    // self-bootstrap load above.
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(cfg_team_damage) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(64) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(teamattack_str), src: rr(28) });
    // hazards: the switch a stage reads to decide what of itself to run. Replacing matchConfig
    // wholesale means an unset field is FALSE, so leaving this out launched every match with
    // hazards off -- and a converted stage that honours the switch then looked broken rather than
    // obedient. Both engines have the switch, so it lives in the shared match settings.
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(cfg_hazards) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(64) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(hazards_str), src: rr(28) });
    // teams=false (free-for-all): MatchSettingsConfig.teams (field 23, Bool) drives prepTeams@6237.
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(false) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(64) });
    ops.push(Opcode::DynSet { obj: rr(34), field: RS(teams_str), src: rr(28) });
    // the netcode a match runs under: set only when asked for, so an ordinary launch is untouched.
    // a match that rolls back as an online one does, with no network, is how a port is checked
    // against rollback
    if cfg.netcode != 0 {
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(netcode_idx) });
        ops.push(Opcode::ToDyn { dst: rr(28), src: rr(39) });
        ops.push(Opcode::DynSet { obj: rr(34), field: RS(netcode_str), src: rr(28) });
    }
    ops.push(Opcode::ToVirtual { dst: rr(35), src: rr(34) });          // -> matchSettings virtual@675
    // config = { characters, matchSettings, pauseMenu: null } (virtual@4482)
    ops.push(Opcode::New { dst: rr(27) });                             // dynobj (4366)
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(characters_str), src: rr(33) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(matchsettings_str), src: rr(35) });
    ops.push(Opcode::DynSet { obj: rr(27), field: RS(pausemenu_str), src: rr(38) }); // pauseMenu = null
    ops.push(Opcode::ToVirtual { dst: rr(50), src: rr(27) });          // -> config virtual@4482
    // HEADLESS ONLY: show FM's native pre-match loading screen. The menus normally set
    // MatchController.loadingScreenFactory before startMatch; the fast boot skips them, so
    // startMatch's `if (loadingScreenFactory != null)` gate fails and no screen shows.
    // Set the factory to the engine's own createLoadingScreen so startMatch builds + shows
    // it (parity with SSF2's loadingMenu). Gated on `headless` so a manual `s` in a --full
    // link boot doesn't force it.
    if headless {
        ops.push(Opcode::GetGlobal { dst: ls_mc_reg, global: RefGlobal(mc_g) });
        ops.push(Opcode::StaticClosure { dst: ls_fac_reg, fun: RefFun(create_loading_screen) });
        ops.push(Opcode::SetField { obj: ls_mc_reg, field: RefField(lsf_field), src: ls_fac_reg });
    }
    // mode.startMatch(config)  — runs the engine's offline-match flow (gates, menu suspend/restore).
    ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(mode_start_match), arg0: rr(48), arg1: rr(50) });
    if FM_MULTIPLAYER {
    // reset the p1 stash for this new match — a prior 2-player p1 must not leak in. r_ret is
    // type 0 (= g_live_p1's type) and free here (mode_start_match's return is unused).
    ops.push(Opcode::Null { dst: r_ret });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_live_p1), src: r_ret });
    // For a 2-player initial-array launch (length>=5) set g_live_p1 to a non-null sentinel so the
    // eval hook binds p1 = currentMatch.characters[1] (the real, natively-constructed player 2) via
    // its reliable native-array path. Single-char stays null (characters[1] would read OOB).
    ops.push(Opcode::Field { dst: rr(16), obj: rr(52), field: RefField(0) }); // parts.length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(five_idx) });
    let idx_p1sent_jskip = ops.len();
    ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });               // length<5 -> leave null
    ops.push(Opcode::ToDyn { dst: r_ret, src: rr(48) });                      // sentinel = mode (non-null)
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_live_p1), src: r_ret });
    let idx_p1sent_skip = ops.len();
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_p1sent_jskip] { *offset = idx_p1sent_skip as i32 - idx_p1sent_jskip as i32 - 1; }
    // ---- extra players: ALL roster members are now in the INITIAL characters array (the
    // N-player loop above), so the initial spawn needs NO deferred work. Set g_pending_idx =
    // parts.length so the per-frame deferred-spawn loop sees `idx >= length` and stays idle.
    // The stash (g_saved_parts + g_pending_assist + g_pending_port) is still kept so the
    // on-demand `addCharacter` (#3) command can re-arm the deferred path to add one more
    // fighter to the LIVE match later. g_pending_parts stays null = idle until then.
    ops.push(Opcode::Null { dst: rr(33) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_parts), src: rr(33) }); // idle (all players in initial array)
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_saved_parts), src: rr(52) });  // keep a copy for addCharacter (#3)
    ops.push(Opcode::Field { dst: rr(39), obj: rr(52), field: RefField(0) });        // parts.length
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_idx), src: rr(39) });   // idx = length -> deferred loop drained
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_port), src: rr(19) });  // next addChar port = N (free-for-all slot past the roster)
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_assist), src: rr(42) }); // resolved assist ref (rr42) for addCharacter
    }
    let _ = (one_idx, launched_g, getresid_fn, spawn_char_fn, five_idx, pxf_entities_field,
             cache_sprite_entity_data, queued_g, pend_g, mr_g, mi_g, sp_ok_g, sp_null_g,
             g_pending_parts, g_pending_idx, g_pending_port, spawn_player_fn, pc_import_json,
             cfg_pc_reg, star_g, reqmedia_field);
    // ack: "LAUNCHED <charId> <stageId> <assistId>\n" — echoes resolved content ids
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(launched2_g) });
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(getcontentid_fn), arg0: rr(26) }); // char id
    ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(space_g) });
    ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(getcontentid_fn), arg0: rr(25) }); // stage id
    ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(space_g) });
    ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(getcontentid_fn), arg0: rr(42) }); // assist id
    ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(nl_g) });
    ops.push(Opcode::Call2 { dst: rr(14), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });

    // 'q' query -> report whether MatchController.currentMatch is live.
    let idx_q_check = ops.len();
    for j in fail_jumps.drain(..) {
        if let Opcode::JAlways { offset } = &mut ops[j] { *offset = idx_q_check as i32 - j as i32 - 1; }
    }
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(q_idx) });
    let idx_jne_q = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'q' -> L_ORIG
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    // DIAGNOSTIC: report the buried-VFX key's cache status every q, to watch the
    // post-startMatch eviction timeline frame-by-frame (q is callable repeatedly).
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let l_null = a.label();
        let l_done = a.label();
        a.op(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(ns_sandbag_g) });
        a.op(Opcode::Call1 { dst: rr(28), fun: RefFun(get_sprite_entity), arg0: rr(55) });
        a.jnull(rr(28), l_null);
        a.op(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(nspr_ok_g) });
        a.jalways(l_done);
        a.place(l_null);
        a.op(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(nspr_null_g) });
        a.place(l_done);
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
        a.op(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) }); // currentMatch
    let idx_q_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });                 // null -> NO_MATCH write
    // live:
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(q_live_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_q_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> L_ORIG
    // currentMatch null: check _matches.length to tell "match exists" from "none".
    let idx_q_nomatch = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(45), obj: rr(43), field: RefField(matches_field) }); // _matches (ArrayObj)
    let idx_q_jm_null = ops.len();
    ops.push(Opcode::JNull { reg: rr(45), offset: 0 });                 // _matches null -> NO_MATCH
    ops.push(Opcode::Field { dst: rr(46), obj: rr(45), field: RefField(0) }); // ArrayObj.length
    ops.push(Opcode::Int { dst: rr(47), ptr: RefInt(zero_idx) });
    let idx_q_jm_empty = ops.len();
    ops.push(Opcode::JSLte { a: rr(46), b: rr(47), offset: 0 });        // length<=0 -> NO_MATCH
    // _matches non-empty: a Match object exists even though currentMatch is null.
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(q_matches_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_q_jm_done = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> L_ORIG
    // truly no match:
    let idx_q_truly_none = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(q_nomatch_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });

    // ---- 'k' command: dump pool keys to find actual namespace ----
    // Iterate RM.pool (ArrayObj f12), call getFullyQualifiedResourceId on each element,
    // write "K:<fqid>\n" for each. Uses GetArray into dynobj register (type 9 = rr(28))
    // + UnsafeCast to absres_t (394 = rr(68)) before calling getfqid — the same pattern
    // used by addDirToLoadQueue ops 47-50 (GetArray→dynobj→UnsafeCast→concrete call).
    let idx_k_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(k_idx) });
    let idx_jne_k = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'k' -> L_ORIG
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    // diagnostic: UgcUtil.directoriesToLoad (g3449 f11, ArrayObj) length > 0?
    ops.push(Opcode::GetGlobal { dst: rr(65), global: RefGlobal(ugc_statics_g) });
    ops.push(Opcode::Field { dst: rr(66), obj: rr(65), field: RefField(11) }); // directoriesToLoad
    let idx_k_dirs_null = ops.len();
    ops.push(Opcode::JNull { reg: rr(66), offset: 0 });                  // null -> skip dirs report
    ops.push(Opcode::Field { dst: rr(16), obj: rr(66), field: RefField(0) }); // .length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    let idx_k_dirs_jle = ops.len();
    ops.push(Opcode::JSLte { a: rr(16), b: rr(39), offset: 0 });          // <=0 -> dirs_zero
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(k_dirs_pos_g) });
    let idx_k_dirs_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_k_dirs_zero = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(k_dirs_zero_g) });
    let idx_k_dirs_done = ops.len();
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    let idx_k_after_dirs = ops.len();
    // pool = RM.pool (field 12)
    ops.push(Opcode::GetGlobal { dst: rr(65), global: RefGlobal(rm_g) });
    ops.push(Opcode::Field { dst: rr(66), obj: rr(65), field: RefField(pool_field) });
    let idx_k_jnull_pool = ops.len();
    ops.push(Opcode::JNull { reg: rr(66), offset: 0 });                   // null pool -> k_done
    ops.push(Opcode::Field { dst: rr(39), obj: rr(66), field: RefField(0) }); // pool.length
    ops.push(Opcode::Field { dst: rr(67), obj: rr(66), field: RefField(1) }); // pool.array
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(zero_idx) });          // counter=0
    let idx_k_loop = ops.len();
    let idx_k_jge = ops.len();
    ops.push(Opcode::JSGte { a: rr(16), b: rr(39), offset: 0 });          // done -> k_done
    ops.push(Opcode::GetArray { dst: rr(28), array: rr(67), index: rr(16) }); // pool[i] → dynobj
    ops.push(Opcode::Incr { dst: rr(16) });                               // counter++
    let idx_k_jnull_elem = ops.len();
    ops.push(Opcode::JNull { reg: rr(28), offset: 0 });                   // null elem -> loop
    // UnsafeCast dynobj → AbstractResource (type 394 = absres_t), safe since pool has AbstractResource
    ops.push(Opcode::UnsafeCast { dst: rr(68), src: rr(28) });
    ops.push(Opcode::Call1 { dst: rr(57), fun: RefFun(getfqid_fn), arg0: rr(68) }); // getfqid
    let idx_k_jnull_fqid = ops.len();
    ops.push(Opcode::JNull { reg: rr(57), offset: 0 });                   // null fqid -> loop
    // write "K:" + fqid + "\n"
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(k_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(53), arg1: rr(57) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(nl_g) });
    ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(58), arg1: rr(53) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(58), arg2: rr(15) });
    let idx_k_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                              // -> k_loop
    let idx_k_done = ops.len();
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // k handler done; fall through to the 'w' check.

    // ---- 'w' command: FM live tree walk (the SSF2 `tree` analog) ----
    // hl ArrayObj doesn't reflect length/index in hscript, so this is bytecode: read
    // currentMatch.gameObjects (length=field0, native array=field1) and emit one line per entity —
    // "  <class> @(x,y)\n" (class via Type.getClassName(Type.getClass(el)), pos via Entity.getX/Y).
    // ---- 'y' command: the engine screenshots ITSELF and returns the PNG as hex ----
    // Any display object reaches the scene, so this reuses the same StageApi -> container ->
    // h2d.Object hop the walk uses, then asks Heaps to read its own framebuffer back.
    let idx_y_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(y_idx) });
    let idx_jne_y = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'y' -> 'w' check
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let fail = a.label();
        let end = a.label();
        let r_out2 = a.reg(output_t);
        let r_mc = a.reg(mc_statics_t);
        let r_cm = a.reg(match_t);
        let r_st = a.reg(stage_entity_t);
        let r_api = a.reg(stage_api_t);
        let r_capi = a.reg(container_api_t);
        let r_cont = a.reg(disp_container_t);
        let r_h2d = a.reg(h2d_object_t);
        let r_scene = a.reg(h2d_scene_t);
        let r_bmp = a.reg(h2d_bitmap_t);
        let r_tile = a.reg(h2d_tile_t);
        let r_tex = a.reg(texture_t);
        let r_px = a.reg(pixels_t);
        let r_bytes = a.reg(iobytes_t);
        let r_hex = a.reg(str_t);
        let r_lay = a.reg(cap_layer_t);
        let r_bnd = a.reg(cap_bounds_t);
        let r_lvl = a.reg(png_level_t);
        let r_acc = a.reg(str_t);
        let r_lbl = a.reg(str_t);
        let r_ret2 = a.reg(ty::dynamic());
        let r_void = a.reg(ty::void());
        let r_blk = a.reg(ty::boolean()); // bool, as the socket flag above
        a.op(Opcode::Field { dst: r_out2, obj: r_sock2, field: RefField(out_field) });
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, fail);
        a.op(Opcode::Field { dst: r_st, obj: r_cm, field: RefField(stage_field) });
        a.jnull(r_st, fail);
        // stage -> its characters layer -> the heaps object that owns the scene
        a.op(Opcode::New { dst: r_api });
        a.op(Opcode::Call2 { dst: r_void, fun: RefFun(stage_api_ctor), arg0: r_api, arg1: r_st });
        a.op(Opcode::Call1 { dst: r_capi, fun: RefFun(layer_getters[5]), arg0: r_api });
        a.jnull(r_capi, fail);
        a.op(Opcode::Field { dst: r_cont, obj: r_capi, field: RefField(capi_container_field) });
        a.jnull(r_cont, fail);
        a.op(Opcode::Field { dst: r_h2d, obj: r_cont, field: RefField(cont_display_field) });
        a.jnull(r_h2d, fail);
        a.op(Opcode::Call1 { dst: r_scene, fun: RefFun(h2d_getscene), arg0: r_h2d });
        a.jnull(r_scene, fail);
        // captureBitmap(null target) allocates its own render target sized to the scene
        a.op(Opcode::Null { dst: r_tile });
        a.op(Opcode::Call2 { dst: r_bmp, fun: RefFun(scene_capturebitmap), arg0: r_scene, arg1: r_tile });
        a.jnull(r_bmp, fail);
        a.op(Opcode::Field { dst: r_tile, obj: r_bmp, field: RefField(bitmap_tile_field) });
        a.jnull(r_tile, fail);
        a.op(Opcode::Call1 { dst: r_tex, fun: RefFun(tile_gettexture), arg0: r_tile });
        a.jnull(r_tex, fail);
        // read the framebuffer back: whole surface (null layer / mip / crop)
        a.op(Opcode::Null { dst: r_lay });
        a.op(Opcode::Null { dst: r_bnd });
        a.op(Opcode::Call4 { dst: r_px, fun: RefFun(tex_capturepixels), arg0: r_tex, arg1: r_lay, arg2: r_lay, arg3: r_bnd });
        a.jnull(r_px, fail);
        a.op(Opcode::Null { dst: r_lvl });
        a.op(Opcode::Call2 { dst: r_bytes, fun: RefFun(pixels_topng), arg0: r_px, arg1: r_lvl });
        a.jnull(r_bytes, fail);
        a.op(Opcode::Call1 { dst: r_hex, fun: RefFun(bytes_tohex), arg0: r_bytes });
        a.jnull(r_hex, fail);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(shot_hdr_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_hex });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_nl_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Null { dst: r_lbl });
        // the picture is one write of a few megabytes on a socket kept non-blocking for the
        // per-frame poll, and a write the buffer cannot take at once throws (a stage whose
        // backdrop covers the whole scene fills more than the buffer holds). blocking for the
        // one write; the host reads without pause, so it completes.
        a.op(Opcode::Bool { dst: r_blk, value: ValBool(true) });
        a.op(Opcode::Call2 { dst: r_void, fun: RefFun(set_blocking), arg0: r_sock2, arg1: r_blk });
        a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
        a.op(Opcode::Call1 { dst: r_ret2, fun: RefFun(flush), arg0: r_out2 });
        a.op(Opcode::Bool { dst: r_blk, value: ValBool(false) });
        a.op(Opcode::Call2 { dst: r_void, fun: RefFun(set_blocking), arg0: r_sock2, arg1: r_blk });
        a.jalways(end);
        a.place(fail);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(shot_fail_g) });
        a.op(Opcode::Null { dst: r_lbl });
        a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
        a.place(end);
        a.op(Opcode::Call1 { dst: r_ret2, fun: RefFun(flush), arg0: r_out2 });
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    let y_skip = (ops.len() - idx_jne_y - 1) as i32;
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_y] { *offset = y_skip; }

    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(w_idx) });
    let idx_jne_w = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'w' -> 'l' check (patched)
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let nomatch = a.label();
        let end = a.label();
        let r_out2 = a.reg(output_t);
        let r_mc   = a.reg(mc_statics_t);
        let r_cm   = a.reg(match_t);
        let r_go   = a.reg(ty::array_obj());              // ArrayObj
        let r_ts   = a.reg(tickstack_t);     // Match.tickStack
        let r_len  = a.reg(ty::int());
        let r_i    = a.reg(ty::int());
        let r_arr  = a.reg(ty::array());              // native array
        let r_el   = a.reg(ty::dynamic());               // dynobj element
        let r_ent  = a.reg(entity_t);
        let r_cls  = a.reg(ty::dynamic());               // Class<Dynamic>, passed by pointer
        let r_str  = a.reg(str_t);           // class name / Std.string scratch
        let r_f    = a.reg(ty::float());               // Float
        let r_dyn  = a.reg(ty::dynamic());               // boxed Float
        let r_acc  = a.reg(str_t);
        let r_lbl  = a.reg(str_t);
        let r_ret2 = a.reg(ty::dynamic());               // call-result throwaway
        let r_blkw = a.reg(ty::boolean());               // socket blocking flag, for the walk's writes
        let r_voidw = a.reg(ty::void());
        // out = socket.output
        a.op(Opcode::Field { dst: r_out2, obj: r_sock2, field: RefField(out_field) });
        // the walk is thousands of rows written in chunks on a socket kept non-blocking for the
        // per-frame poll; a chunk the buffer cannot take is lost, and a stage with a few hundred
        // structures lost every row after them. blocking for the walk; the host reads without
        // pause, so it completes.
        a.op(Opcode::Bool { dst: r_blkw, value: ValBool(true) });
        a.op(Opcode::Call2 { dst: r_voidw, fun: RefFun(set_blocking), arg0: r_sock2, arg1: r_blkw });
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, nomatch);
        // header "TREE:\n"
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_hdr_g) });
        a.op(Opcode::Null { dst: r_lbl });
        a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
        // Sweep the specific collections AND the gameObjects union. gameObjects alone isn't the
        // union of the specific ones, and the specific ones don't cover vfx, so both are needed;
        // entries that appear twice are labelled by their group header.
        // UNROLLED over fixed slot indices: a bytecode loop whose body makes resolve/alloc calls
        // corrupts its counter at runtime (the looped version dropped characters[1] and over-ran
        // customGameObjects[2], killing the handler on an out-of-bounds GetArray) — the same
        // phenomenon the multiplayer extra-builds hit; fixed indices + forward jumps sidestep it.
        for (grp, (fld, slots)) in [
            (characters_field, 8usize), (cgo_field, 8), (proj_field, 8),
            (structures_field, 16), (gameobjects_field, 24),
            // headers only: what matters is whether these are non-empty, and their elements are
            // not Entities, so the per-row reader would not know how to print them.
            (lights_field, 0), (shadowlayers_field, 0),
        ].into_iter().enumerate() {
            // group header: "  [<name>] n=<true length>\n"
            {
                let skip_hdr = a.label();
                a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
                a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
                a.jnull(r_cm, skip_hdr);
                a.op(Opcode::Field { dst: r_go, obj: r_cm, field: RefField(fld) });
                a.jnull(r_go, skip_hdr);
                a.op(Opcode::Field { dst: r_len, obj: r_go, field: RefField(0) });
                a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_grp_g[grp]) });
                a.op(Opcode::ToDyn { dst: r_dyn, src: r_len });
                a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_nl_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                a.op(Opcode::Null { dst: r_lbl });
                a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
                a.place(skip_hdr);
            }
            for &slot_idx in &tree_slot_idx[..slots] {
                let skip = a.label();
                // re-derive the collection chain fresh per slot (nothing persists across calls).
                a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
                a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
                a.jnull(r_cm, skip);
                a.op(Opcode::Field { dst: r_go, obj: r_cm, field: RefField(fld) });
                a.jnull(r_go, skip);
                a.op(Opcode::Field { dst: r_len, obj: r_go, field: RefField(0) }); // length
                a.op(Opcode::Field { dst: r_arr, obj: r_go, field: RefField(1) }); // native array
                let in_range = a.label();
                a.op(Opcode::Int { dst: r_i, ptr: RefInt(slot_idx) });
                a.jslt(r_i, r_len, in_range);                              // slot < len -> read it
                a.jalways(skip);
                a.place(in_range);
                a.op(Opcode::GetArray { dst: r_el, array: r_arr, index: r_i });
                a.jnull(r_el, skip);                                       // empty slot -> next
                // class name = Type.getClassName(Type.getClass(el))
                a.op(Opcode::Call1 { dst: r_cls, fun: RefFun(type_getclass), arg0: r_el });
                a.op(Opcode::Call1 { dst: r_str, fun: RefFun(type_getclassname), arg0: r_cls });
                // acc = "  " + class + " @("
                a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_indent_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_at_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                // x = el.getX()
                // SafeCast, not UnsafeCast: a tickable's `value` is Dynamic, and reinterpreting
                // that as an object pointer reads garbage (it produced 3.1e-314 / NaN). The
                // class-name guard above has already established this is a Vfx, so the checked
                // cast succeeds.
                a.op(Opcode::SafeCast { dst: r_ent, src: r_el });
                a.op(Opcode::Call1 { dst: r_f, fun: RefFun(entity_getx), arg0: r_ent });
                a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
                a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_comma_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                // y = el.getY() (el survives the calls; re-cast for the typed call)
                a.op(Opcode::SafeCast { dst: r_ent, src: r_el });
                a.op(Opcode::Call1 { dst: r_f, fun: RefFun(entity_gety), arg0: r_ent });
                a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
                a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_close_g) }); // ")\n"
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                a.op(Opcode::Null { dst: r_lbl });
                a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
                a.place(skip);
            }
        }
        // ---- the stage's display layers (the FM counterpart of the SSF2 display list) ----
        // One line per named layer with its child count, so a converted backdrop element that
        // never got created, or landed in the wrong layer, is visible as a count mismatch.
        {
            let r_st   = a.reg(stage_entity_t);
            let r_api  = a.reg(stage_api_t);
            let r_capi = a.reg(container_api_t);
            let r_cont = a.reg(disp_container_t);
            let r_h2d  = a.reg(h2d_object_t);
            let r_kids = a.reg(ty::array_obj());              // ArrayObj
            let r_bool = a.reg(ty::boolean());               // visible flag
            let r_bounds = a.reg(bounds_t);
            let r_f2 = a.reg(ty::float());
            let r_void = a.reg(ty::void());
            for (li, getter) in layer_getters.iter().enumerate() {
                let skip = a.label();
                a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
                a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
                a.jnull(r_cm, skip);
                a.op(Opcode::Field { dst: r_st, obj: r_cm, field: RefField(stage_field) });
                a.jnull(r_st, skip);
                // a fresh api handle per layer — nothing persists across the calls in between
                a.op(Opcode::New { dst: r_api });
                a.op(Opcode::Call2 { dst: r_void, fun: RefFun(stage_api_ctor), arg0: r_api, arg1: r_st });
                a.op(Opcode::Call1 { dst: r_capi, fun: RefFun(*getter), arg0: r_api });
                a.jnull(r_capi, skip);
                a.op(Opcode::Field { dst: r_cont, obj: r_capi, field: RefField(capi_container_field) });
                a.jnull(r_cont, skip);
                a.op(Opcode::Field { dst: r_h2d, obj: r_cont, field: RefField(cont_display_field) });
                a.jnull(r_h2d, skip);
                a.op(Opcode::Field { dst: r_kids, obj: r_h2d, field: RefField(h2d_children_field) });
                a.jnull(r_kids, skip);
                a.op(Opcode::Field { dst: r_len, obj: r_kids, field: RefField(0) });   // children.length
                a.op(Opcode::Field { dst: r_arr, obj: r_kids, field: RefField(1) });   // children.array
                a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_layer_g[li]) });
                a.op(Opcode::ToDyn { dst: r_dyn, src: r_len });
                a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_nl_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                a.op(Opcode::Null { dst: r_lbl });
                a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });

                // one row per child: "      <class> \"<name>\" @(x,y)[ HIDDEN]"
                for &kid_idx in &layer_child_idx {
                    let next_kid = a.label();
                    a.op(Opcode::Int { dst: r_i, ptr: RefInt(kid_idx) });
                    a.jslt(r_i, r_len, next_kid);          // slot < len -> read it
                    a.jalways(skip);                       // past the end: whole layer done
                    a.place(next_kid);
                    a.op(Opcode::GetArray { dst: r_el, array: r_arr, index: r_i });
                    let after = a.label();
                    a.jnull(r_el, after);
                    a.op(Opcode::UnsafeCast { dst: r_h2d, src: r_el });
                    // class
                    a.op(Opcode::Call1 { dst: r_cls, fun: RefFun(type_getclass), arg0: r_el });
                    a.op(Opcode::Call1 { dst: r_str, fun: RefFun(type_getclassname), arg0: r_cls });
                    a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_kid_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    // name (may be null -> "-")
                    a.op(Opcode::Field { dst: r_str, obj: r_h2d, field: RefField(h2d_name_field) });
                    let have_name = a.label();
                    a.jnotnull(r_str, have_name);
                    a.op(Opcode::GetGlobal { dst: r_str, global: RefGlobal(tree_unnamed_g) });
                    a.place(have_name);
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    // x, y as fields
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    a.op(Opcode::Field { dst: r_f, obj: r_h2d, field: RefField(h2d_x_field) });
                    a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
                    a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    a.op(Opcode::Field { dst: r_f, obj: r_h2d, field: RefField(h2d_y_field) });
                    a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
                    a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    // an invisible object is a real porting outcome, so say so
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    a.op(Opcode::Field { dst: r_bool, obj: r_h2d, field: RefField(h2d_vis_field) });
                    let vis_done = a.label();
                    let vis_set = a.label();
                    a.jtrue(r_bool, vis_set);
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_hidden_g) });
                    a.jalways(vis_done);
                    a.place(vis_set);
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_visible_g) });
                    a.place(vis_done);
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    // No animation clock on a display child: it's a transform wrapper. The
                    // per-element clock comes from the tick-stack walk below, which reaches
                    // the Vfx entities themselves.
                    // frame/total/label are empty for a display child (a transform wrapper
                    // has no clock); the SIZE slots carry absX/absY instead, which is the one
                    // thing a display child knows that the entity doesn't: where it actually
                    // renders. The LAYER is stamped last. Field positions stay identical to a
                    // tickable row so ONE host parser reads both.
                    for _ in 0..3 {
                        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    }
                    // pixel size, from the display object's own bounds
                    a.op(Opcode::Null { dst: r_bounds });
                    a.op(Opcode::Call2 { dst: r_bounds, fun: RefFun(h2d_getsize), arg0: r_h2d, arg1: r_bounds });
                    for (lo, hi) in [(b_xmin, b_xmax), (b_ymin, b_ymax)] {
                        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                        let bskip = a.label();
                        a.jnull(r_bounds, bskip);
                        a.op(Opcode::Field { dst: r_f, obj: r_bounds, field: RefField(hi) });
                        a.op(Opcode::Field { dst: r_f2, obj: r_bounds, field: RefField(lo) });
                        a.op(Opcode::Sub { dst: r_f, a: r_f, b: r_f2 });
                        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
                        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                        a.place(bskip);
                    }
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_layername_g[li]) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    // absolute render position, its own pair of fields
                    for fld in [disp_absx_field, disp_absy_field] {
                        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                        a.op(Opcode::Field { dst: r_f, obj: r_h2d, field: RefField(fld) });
                        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
                        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
                        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    }
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_nl_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    a.op(Opcode::Null { dst: r_lbl });
                    a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
                    a.place(after);
                }
                a.place(skip);
            }
        }
        // ---- the tick stack: where the Vfx actually live ----
        {
            let r_list = a.reg(dllist_t);
            let r_node = a.reg(dlnode_t);
            let r_dynb = a.reg(ty::dynamic());   // body, as Dynamic
            let r_dyna = a.reg(ty::dynamic());   // animation component, as Dynamic
            let r_dynv = a.reg(ty::dynamic());   // a field value, as Dynamic
            let done = a.label();

            a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
            a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
            a.jnull(r_cm, done);
            a.op(Opcode::Field { dst: r_ts, obj: r_cm, field: RefField(tickstack_field) });
            a.jnull(r_ts, done);
            a.op(Opcode::Field { dst: r_list, obj: r_ts, field: RefField(tickables_field) });
            a.jnull(r_list, done);

            // header with the TRUE length
            a.op(Opcode::Field { dst: r_len, obj: r_list, field: RefField(dl_len_field) });
            a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_tick_g) });
            a.op(Opcode::ToDyn { dst: r_dyn, src: r_len });
            a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
            a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
            a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_nl_g) });
            a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
            a.op(Opcode::Null { dst: r_lbl });
            a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });

            // one loop over the list, the node kept in a global across the body's calls (a
            // register counter in such a loop was corrupted, which is what the collection sweep
            // and the multiplayer builds hit)
            a.op(Opcode::Field { dst: r_node, obj: r_list, field: RefField(dl_first_field) });
            a.op(Opcode::SetGlobal { global: RefGlobal(g_tick_node), src: r_node });
            let top = a.label();
            a.place(top);
            {
                a.op(Opcode::GetGlobal { dst: r_node, global: RefGlobal(g_tick_node) });
                a.jnull(r_node, done);
                a.op(Opcode::Field { dst: r_el, obj: r_node, field: RefField(dl_value_field) });
                let step = a.label();
                a.jnull(r_el, step);
                a.op(Opcode::Call1 { dst: r_cls, fun: RefFun(type_getclass), arg0: r_el });
                a.op(Opcode::Call1 { dst: r_str, fun: RefFun(type_getclassname), arg0: r_cls });
                a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_kid_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                // name field: unused for tickables, kept so the row shape matches the display
                // walk and both parse with the same host-side reader.
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                // x, y via body (null-safe: a non-entity simply yields empty fields)
                a.op(Opcode::DynGet { dst: r_dynb, obj: r_el, field: RefString(f_body) });
                for fname in [f_x, f_y] {
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    let bskip = a.label();
                    a.jnull(r_dynb, bskip);
                    a.op(Opcode::DynGet { dst: r_dynv, obj: r_dynb, field: RefString(fname) });
                    a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dynv });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    a.place(bskip);
                }
                // visible: not tracked per tickable; emit the field so the shape holds
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_visible_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                // the animation clock — frame, total, label
                a.op(Opcode::DynGet { dst: r_dyna, obj: r_el, field: RefString(f_animation) });
                for fname in [f_currentframe, f_totalframes, f_currentanim] {
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    let askip = a.label();
                    a.jnull(r_dyna, askip);
                    a.op(Opcode::DynGet { dst: r_dynv, obj: r_dyna, field: RefString(fname) });
                    a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dynv });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    a.place(askip);
                }
                // pixel size, from the dimensions component (null-safe, like the rest)
                a.op(Opcode::DynGet { dst: r_dynb, obj: r_el, field: RefString(f_dimensions) });
                for fname in [f_width, f_height] {
                    a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_space_g) });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                    let dskip = a.label();
                    a.jnull(r_dynb, dskip);
                    a.op(Opcode::DynGet { dst: r_dynv, obj: r_dynb, field: RefString(fname) });
                    a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dynv });
                    a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
                    a.place(dskip);
                }
                // No layer field here: the engine leaves its layer containers UNNAMED, so
                // walking Vfx -> view -> rootContainer -> parent -> name comes back empty.
                // The layer is known at patch time by the display walk instead (it visits one
                // container at a time), so it's stamped on those rows and joined to this
                // clock by position.
                a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(tree_nl_g) });
                a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
                a.op(Opcode::Null { dst: r_lbl });
                a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
                a.place(step);
                a.op(Opcode::GetGlobal { dst: r_node, global: RefGlobal(g_tick_node) });
                a.op(Opcode::Field { dst: r_node, obj: r_node, field: RefField(dl_next_field) });
                a.op(Opcode::SetGlobal { global: RefGlobal(g_tick_node), src: r_node });
                a.jalways(top);
            }
            a.place(done);
        }

        // re-fetch the output (r_out2 may be stale after the writes) and flush once.
        a.op(Opcode::Field { dst: r_out2, obj: r_sock2, field: RefField(out_field) });
        a.op(Opcode::Call1 { dst: r_ret2, fun: RefFun(flush), arg0: r_out2 });
        a.jalways(end);
        a.place(nomatch);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(tree_nomatch_g) });
        a.op(Opcode::Null { dst: r_lbl });
        a.op(Opcode::Call3 { dst: r_ret2, fun: RefFun(write_str), arg0: r_out2, arg1: r_acc, arg2: r_lbl });
        a.op(Opcode::Call1 { dst: r_ret2, fun: RefFun(flush), arg0: r_out2 });
        a.place(end);
        a.op(Opcode::Bool { dst: r_blkw, value: ValBool(false) });
        a.op(Opcode::Call2 { dst: r_voidw, fun: RefFun(set_blocking), arg0: r_sock2, arg1: r_blkw });
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    // w handler done; fall through to the 'l' check.

    // ---- 'l' command: synchronous custom-.fra load (sandbag), bypassing the worker thread ----
    // Build a PXF Resource for custom/sandbag/sandbag.fra and call fetchThreaded directly
    // (sync read+decode+set_DataAsPxf), then finishLoading + addResource. Ack "L:<fqid>" if
    // getPXFResource then finds it, else "L:FAIL".
    let idx_l_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(l_idx) });
    let idx_jne_l = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'l' -> m-check
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    // r71 = new Resource("sandbag", <abs .fra path>, null)
    ops.push(Opcode::New { dst: rr(71) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_id_g) });
    ops.push(Opcode::GetGlobal { dst: rr(56), global: RefGlobal(sandbag_path_g) });
    ops.push(Opcode::Null { dst: rr(73) });                              // null enc (t241)
    ops.push(Opcode::Call4 { dst: r_ret, fun: RefFun(resource_ctor), arg0: rr(71), arg1: rr(55), arg2: rr(56), arg3: rr(73) });
    // force _isAbsolute = true (use _filePath verbatim) and _type = ResourceType.PXF
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(true) });
    ops.push(Opcode::SetField { obj: rr(71), field: RefField(res_isabs_field), src: rr(64) });
    ops.push(Opcode::GetGlobal { dst: rr(72), global: RefGlobal(rt_global) });
    ops.push(Opcode::Field { dst: rr(16), obj: rr(72), field: RefField(pxf_field) }); // PXF (Int)
    ops.push(Opcode::SetField { obj: rr(71), field: RefField(res_type_field), src: rr(16) });
    let _ = res_filepath_field; // (ctor already set _filePath from arg2)
    // set RM.requiredMediaIds = ["*"] so loadMedia's preload closure (run by finishLoading)
    // actually preloads our entities into _data.entityMap (empty headless otherwise -> SPR:0).
    ops.push(Opcode::Type { dst: rr(31), ty: RT(ty::string()) });                  // String element type
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(one_idx) });
    ops.push(Opcode::Call2 { dst: rr(32), fun: RefFun(alloc_array_fn), arg0: rr(31), arg1: rr(39) }); // alloc_array<String>(1)
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(star_g) });
    ops.push(Opcode::SetArray { array: rr(32), index: rr(39), src: rr(53) });
    ops.push(Opcode::Call1 { dst: rr(33), fun: RefFun(wrap_array_fn), arg0: rr(32) }); // wrap -> ArrayObj
    ops.push(Opcode::GetGlobal { dst: rr(65), global: RefGlobal(rm_g) });    // RM statics
    ops.push(Opcode::SetField { obj: rr(65), field: RefField(reqmedia_field), src: rr(33) });
    // synchronous read+decode (main thread): fetchThreaded -> File.getBytes -> createFromBytes -> set_DataAsPxf
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(fetch_threaded), arg0: rr(71) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(finish_loading), arg0: rr(71) }); // runs preload closure
    // Deterministically build every sprite entity into PXFResource.entityMap (the flaky
    // requiredMediaIds=["*"] preload sometimes leaves it empty -> SPR:0 -> crash). Loop
    // cacheSpriteEntityData(pxf, idx) over entities[0..len]; each call sets entityMap[entity.#2].
    ops.push(Opcode::Call1 { dst: rr(60), fun: RefFun(get_data_as_pxf), arg0: rr(71) }); // PXFResource
    ops.push(Opcode::Field { dst: rr(66), obj: rr(60), field: RefField(pxf_entities_field) }); // entities (ArrayObj)
    ops.push(Opcode::Field { dst: rr(39), obj: rr(66), field: RefField(0) }); // .length (Int)
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(zero_idx) });            // idx = 0
    let idx_l_bld_loop = ops.len();
    let idx_l_bld_jge = ops.len();
    ops.push(Opcode::JSGte { a: rr(16), b: rr(39), offset: 0 });             // idx >= len -> build_done
    ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(cache_sprite_entity_data), arg0: rr(60), arg1: rr(16) });
    ops.push(Opcode::Incr { dst: rr(16) });
    let idx_l_bld_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                                 // -> build_loop
    let idx_l_bld_done = ops.len();
    // entity = entityMap.get("sandbag")  (built above; "sandbag" = the main sprite's id)
    ops.push(Opcode::Field { dst: rr(63), obj: rr(60), field: RefField(pxf_entitymap_field) }); // entityMap
    let idx_l_emap_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(63), offset: 0 });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_id_g) });
    ops.push(Opcode::Call2 { dst: rr(28), fun: RefFun(sm_get), arg0: rr(63), arg1: rr(55) }); // entity (dyn)
    let idx_l_ent_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(28), offset: 0 });
    ops.push(Opcode::UnsafeCast { dst: rr(74), src: rr(28) });           // -> PXFSpriteEntity (t746)
    ops.push(Opcode::Null { dst: rr(75) });                              // 3rd arg (t108)
    // re-cache under all 3 candidate spriteContent key formats (the buried-vfx uses the namespaced
    // "private::sandbag.sandbag"; the other two are harmless); cacheSpriteEntity just sets a map entry.
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_id_g) });    // "sandbag"
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: rr(55), arg1: rr(74), arg2: rr(75) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_pkgid_g) }); // "sandbag.sandbag"
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: rr(55), arg1: rr(74), arg2: rr(75) });
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(ns_sandbag_g) });    // "private::sandbag.sandbag"
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(cache_sprite_entity), arg0: rr(55), arg1: rr(74), arg2: rr(75) });
    let idx_l_skip_recache = ops.len();
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(add_resource), arg0: rr(71) });
    // verify: getPXFResource(getFullyQualifiedResourceId(res)) non-null?
    ops.push(Opcode::Call1 { dst: rr(57), fun: RefFun(getfqid_fn), arg0: rr(71) }); // fqid string
    ops.push(Opcode::Call1 { dst: rr(60), fun: RefFun(getpxf_fn), arg0: rr(57) });  // PXFResource | null
    let idx_l_jfail = ops.len();
    ops.push(Opcode::JNull { reg: rr(60), offset: 0 });                  // null -> L:FAIL
    // L:OK -> "L:" + fqid + (" CMAP:OK" | " CMAP:NULL") + already-newlined status
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(l_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(53), arg1: rr(57) });
    // diagnostic: is the loaded PXFResource's characterPxfContentMap populated?
    ops.push(Opcode::Field { dst: rr(63), obj: rr(60), field: RefField(char_cmap_field) });
    let idx_l_cmap_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(63), offset: 0 });                  // null cmap -> CMAP:NULL
    // probe the actual content key: exists(cmap,"sandbag")? then exists(cmap,"sandbag.sandbag")?
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_id_g) });
    ops.push(Opcode::Call2 { dst: rr(64), fun: RefFun(sm_exists), arg0: rr(63), arg1: rr(55) });
    let idx_l_probe1_jfalse = ops.len();
    ops.push(Opcode::JFalse { cond: rr(64), offset: 0 });                // not "sandbag" -> probe2
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(key_sb_g) });
    let idx_l_probe1_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_l_probe2 = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_pkgid_g) });
    ops.push(Opcode::Call2 { dst: rr(64), fun: RefFun(sm_exists), arg0: rr(63), arg1: rr(55) });
    let idx_l_probe2_jfalse = ops.len();
    ops.push(Opcode::JFalse { cond: rr(64), offset: 0 });                // not "sandbag.sandbag" -> unknown
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(key_sbsb_g) });
    let idx_l_probe2_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_l_probe_unknown = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(key_unknown_g) });
    let idx_l_probe_unknown_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_l_cmap_null = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(l_cmapnull_g) });
    let idx_l_cmap_done = ops.len();
    ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(58), arg1: rr(53) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(58), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // probe: did the media-preload populate pxfSpriteEntityCache for "sandbag"? (the
    // buried-character Vfx in Character ctor null-crashes when getSprite(id) is null)
    ops.push(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(sandbag_id_g) });
    ops.push(Opcode::Call1 { dst: rr(28), fun: RefFun(get_sprite_entity), arg0: rr(55) });
    let idx_l_spr_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(28), offset: 0 });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(spr_ok_g) });
    let idx_l_spr_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_l_spr_null = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(spr_null_g) });
    let idx_l_spr_done = ops.len();
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // NSPR probe (built via the Asm label helper — first adoption): is the namespaced
    // buried-VFX key cached after load? Self-contained block, reuses scratch regs, no
    // new registers; all jumps internal so it splices into the op stream cleanly.
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let l_null = a.label();
        let l_done = a.label();
        a.op(Opcode::GetGlobal { dst: rr(55), global: RefGlobal(ns_sandbag_g) });
        a.op(Opcode::Call1 { dst: rr(28), fun: RefFun(get_sprite_entity), arg0: rr(55) });
        a.jnull(rr(28), l_null);
        a.op(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(nspr_ok_g) });
        a.jalways(l_done);
        a.place(l_null);
        a.op(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(nspr_null_g) });
        a.place(l_done);
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
        a.op(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs); // no reg() calls -> empty, no-op (keeps the pattern explicit)
        ops.extend(a_ops);
    }
    let idx_l_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                             // -> m-check (continue chain)
    let idx_l_fail = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(l_fail_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // (l_fail falls through into the 'm' check, which rejects 'l')

    // ---- 'm' command: drive a move BY NAME on the live player-0 Character ----
    // Wire form: `m <letter>` where letter = 'A' + ordinal (ordinal indexes
    // interpreter::MOVES; the link does the name→letter mapping). Bare `m` (no
    // arg) = JAB. We walk MatchController.currentMatch -> Match.characters[0],
    // drain the rest of the line to read the selector byte, pick the CState via a
    // GENERATED jump table (one JEq arm per move, built from move_fields above),
    // and call the Character's own state machine toState(char, CState.X, null) —
    // internal dispatch, NOT key-press. Reports M:OK / M:NOMATCH.
    let idx_m_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(m_idx) });
    let idx_jne_m = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'm' -> t-check
    {
        // Self-contained Asm block: all branches are internal labels (Asm resolves
        // every offset at build time, so a mis-jump is a compile error, not an
        // engine crash). On completion it falls off its end into the 't' check,
        // which rejects the still-'m' command byte and routes to L_ORIG.
        let mut a = Asm::new(f.regs.len() as u32);
        let nomatch = a.label();
        let dispatch = a.label();
        let drain_loop = a.label();
        let drain_done = a.label();
        let after = a.label();
        let r_mc    = a.reg(mc_statics_t);
        let r_cm    = a.reg(match_t);
        let r_chars = a.reg(ty::array_obj());             // ArrayObj
        let r_len   = a.reg(ty::int());
        let r_one   = a.reg(ty::int());
        let r_z     = a.reg(ty::int());
        let r_arr   = a.reg(ty::array());             // NativeArray
        let r_elem  = a.reg(ty::dynamic());              // dyn
        let r_char  = a.reg(char_entity_t);
        let r_sel   = a.reg(ty::int());              // selector byte (-1 = none)
        let r_chr   = a.reg(ty::int());              // recv scratch
        let r_tmp   = a.reg(ty::int());
        let r_cs    = a.reg(cstate_statics_t);
        let r_state = a.reg(ty::int());
        // output = sock2.output
        a.op(Opcode::Field { dst: rr(5), obj: rr(10), field: RefField(out_field) });
        // walk to player-0 Character
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, nomatch);
        a.op(Opcode::Field { dst: r_chars, obj: r_cm, field: RefField(characters_field) });
        a.jnull(r_chars, nomatch);
        a.op(Opcode::Field { dst: r_len, obj: r_chars, field: RefField(0) }); // .length
        a.op(Opcode::Int { dst: r_one, ptr: RefInt(one_idx) });
        a.jslt(r_len, r_one, nomatch);       // length < 1 -> no player
        a.op(Opcode::Field { dst: r_arr, obj: r_chars, field: RefField(1) }); // .array
        a.op(Opcode::Int { dst: r_z, ptr: RefInt(zero_idx) });
        a.op(Opcode::GetArray { dst: r_elem, array: r_arr, index: r_z });
        a.jnull(r_elem, nomatch);
        a.op(Opcode::UnsafeCast { dst: r_char, src: r_elem });
        // drain the rest of the line, keeping the last non-space byte as the selector
        a.op(Opcode::Int { dst: r_sel, ptr: RefInt(negone_idx) });
        a.place(drain_loop);
        a.op(Opcode::Call1 { dst: r_chr, fun: RefFun(recv_char), arg0: rr(11) });
        a.op(Opcode::Int { dst: r_tmp, ptr: RefInt(zero_idx) });
        a.jslt(r_chr, r_tmp, drain_done);    // <0 (no more data) -> done
        a.op(Opcode::Int { dst: r_tmp, ptr: RefInt(nl_idx) });
        a.jeq(r_chr, r_tmp, drain_done);     // '\n' -> done
        a.op(Opcode::Int { dst: r_tmp, ptr: RefInt(space_idx) });
        a.jeq(r_chr, r_tmp, drain_loop);     // ' ' -> skip
        a.op(Opcode::Mov { dst: r_sel, src: r_chr }); // record selector
        a.jalways(drain_loop);
        a.place(drain_done);
        // default state = CState.JAB, then the generated selector chain may override
        a.op(Opcode::GetGlobal { dst: r_cs, global: RefGlobal(cstate_global) });
        a.op(Opcode::Field { dst: r_state, obj: r_cs, field: RefField(jab_field) });
        let set_labels: Vec<_> = move_fields.iter().map(|_| a.label()).collect();
        for ((letter_idx, _fld), &lbl) in move_fields.iter().zip(set_labels.iter()) {
            a.op(Opcode::Int { dst: r_tmp, ptr: RefInt(*letter_idx) });
            a.jeq(r_sel, r_tmp, lbl);        // selector == 'A'+i -> set move i
        }
        a.jalways(dispatch);                 // no match -> keep JAB default
        for ((_letter, fld), &lbl) in move_fields.iter().zip(set_labels.iter()) {
            a.place(lbl);
            a.op(Opcode::Field { dst: r_state, obj: r_cs, field: RefField(*fld) });
            a.jalways(dispatch);
        }
        a.place(dispatch);
        a.op(Opcode::Null { dst: rr(38) });  // null animName (String)
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(to_state), arg0: r_char, arg1: r_state, arg2: rr(38) });
        a.op(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(m_ok_g) });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: rr(14), arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.jalways(after);
        a.place(nomatch);
        a.op(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(m_nomatch_g) });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: rr(14), arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.place(after);
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    // (m handler falls through into the 't' check, which rejects 'm' -> L_ORIG)
    let _ = (m_ack_g, jab_field); // m_ack_g retained for ABI stability; jab_field used above

    // ---- 't' command: telemetry — report player-0 Character state name ----
    // currentMatch -> characters[0] -> getStateName(char). Reports T:<state> /
    // T:NOMATCH. Sampled across frames, this detects progress vs. a frozen state.
    let idx_t_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(t_idx) });
    let idx_jne_t = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 't' -> L_ORIG
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) });
    let idx_t_jnomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });
    ops.push(Opcode::Field { dst: rr(66), obj: rr(44), field: RefField(characters_field) });
    let idx_t_jnochars = ops.len();
    ops.push(Opcode::JNull { reg: rr(66), offset: 0 });
    ops.push(Opcode::Field { dst: rr(16), obj: rr(66), field: RefField(0) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    let idx_t_jempty = ops.len();
    ops.push(Opcode::JSLte { a: rr(16), b: rr(39), offset: 0 });
    ops.push(Opcode::Field { dst: rr(67), obj: rr(66), field: RefField(1) });
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetArray { dst: rr(28), array: rr(67), index: rr(16) });
    let idx_t_jnull_elem = ops.len();
    ops.push(Opcode::JNull { reg: rr(28), offset: 0 });
    ops.push(Opcode::UnsafeCast { dst: rr(69), src: rr(28) });
    ops.push(Opcode::Call1 { dst: rr(57), fun: RefFun(get_state_name), arg0: rr(69) }); // String
    let idx_t_jnull_name = ops.len();
    ops.push(Opcode::JNull { reg: rr(57), offset: 0 });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(t_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(53), arg1: rr(57) });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(nl_g) });
    ops.push(Opcode::Call2 { dst: rr(58), fun: RefFun(str_add), arg0: rr(58), arg1: rr(53) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(58), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_t_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                             // -> L_ORIG
    let idx_t_nomatch = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(t_nomatch_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    // t handler done; fall through to the 'v' (physics) check.

    // ---- 'v' command: physics/vitals readback ----
    let idx_v_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(v_idx) });
    let idx_jne_v = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'v' -> L_ORIG
    {
        // Self-contained Asm block: walk to player 0, format five Floats via
        // Std.string, write one "P: x=.. y=.. vx=.. vy=.. dmg=..\n" line.
        let mut a = Asm::new(f.regs.len() as u32);
        let nomatch = a.label();
        let after = a.label();
        let r_mc   = a.reg(mc_statics_t);
        let r_cm   = a.reg(match_t);
        let r_chs  = a.reg(ty::array_obj());
        let r_len  = a.reg(ty::int());
        let r_one  = a.reg(ty::int());
        let r_z    = a.reg(ty::int());
        let r_arr  = a.reg(ty::array());
        let r_el   = a.reg(ty::dynamic());
        let r_char = a.reg(char_entity_t);
        // One correctly-typed reg per component: HL computes a Field's byte offset from
        // the reg's STATIC type, so a Body-typed reg can't be reused to read Physics/Damage
        // fields (it read uninitialized memory → garbage velocities).
        let r_body = a.reg(body_t);
        let r_phys = a.reg(physics_t);
        let r_dmg  = a.reg(damage_t);
        let r_f    = a.reg(ty::float());               // Float scratch
        let r_dyn  = a.reg(ty::dynamic());               // boxed Float
        let r_str  = a.reg(str_t);           // Std.string result
        let r_acc  = a.reg(str_t);           // accumulator
        let r_lbl  = a.reg(str_t);
        a.op(Opcode::Field { dst: rr(5), obj: rr(10), field: RefField(out_field) });
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, nomatch);
        a.op(Opcode::Field { dst: r_chs, obj: r_cm, field: RefField(characters_field) });
        a.jnull(r_chs, nomatch);
        a.op(Opcode::Field { dst: r_len, obj: r_chs, field: RefField(0) });
        a.op(Opcode::Int { dst: r_one, ptr: RefInt(one_idx) });
        a.jslt(r_len, r_one, nomatch);
        a.op(Opcode::Field { dst: r_arr, obj: r_chs, field: RefField(1) });
        a.op(Opcode::Int { dst: r_z, ptr: RefInt(zero_idx) });
        a.op(Opcode::GetArray { dst: r_el, array: r_arr, index: r_z });
        a.jnull(r_el, nomatch);
        a.op(Opcode::UnsafeCast { dst: r_char, src: r_el });
        // acc = "P:"
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(p_pre_g) });
        // helper closure: append `label` then Std.string(<comp>.field)
        // (emitted inline below per value; Rust can't borrow `a` in a closure cleanly here)
        // x = body.x
        a.op(Opcode::Field { dst: r_body, obj: r_char, field: RefField(char_body_f) });
        a.op(Opcode::Field { dst: r_f, obj: r_body, field: RefField(body_x_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(p_x_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        // y = body.y
        a.op(Opcode::Field { dst: r_f, obj: r_body, field: RefField(body_y_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(p_y_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        // vx = physics.currentVelocityX
        a.op(Opcode::Field { dst: r_phys, obj: r_char, field: RefField(char_physics_f) });
        a.op(Opcode::Field { dst: r_f, obj: r_phys, field: RefField(phys_vx_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(p_vx_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        // vy = physics.currentVelocityY
        a.op(Opcode::Field { dst: r_f, obj: r_phys, field: RefField(phys_vy_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(p_vy_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        // dmg = damage._damage
        a.op(Opcode::Field { dst: r_dmg, obj: r_char, field: RefField(char_damage_f) });
        a.op(Opcode::Field { dst: r_f, obj: r_dmg, field: RefField(dmg_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_f });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(p_dmg_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        // + "\n" and write
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(nl_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.jalways(after);
        a.place(nomatch);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(p_nomatch_g) });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.place(after);
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    // (v handler falls through to the 'a' (animation) check)

    // ---- 'a' command: animation introspection ----
    let idx_a_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(a_idx) });
    let idx_jne_a = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'a' -> L_ORIG
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let nomatch = a.label();
        let after = a.label();
        let r_mc   = a.reg(mc_statics_t);
        let r_cm   = a.reg(match_t);
        let r_chs  = a.reg(ty::array_obj());
        let r_len  = a.reg(ty::int());
        let r_one  = a.reg(ty::int());
        let r_z    = a.reg(ty::int());
        let r_arr  = a.reg(ty::array());
        let r_el   = a.reg(ty::dynamic());
        let r_char = a.reg(char_entity_t);
        let r_anim = a.reg(anim_t);
        let r_name = a.reg(str_t);
        let r_int  = a.reg(ty::int());
        let r_dyn  = a.reg(ty::dynamic());
        let r_str  = a.reg(str_t);
        let r_acc  = a.reg(str_t);
        let r_lbl  = a.reg(str_t);
        a.op(Opcode::Field { dst: rr(5), obj: rr(10), field: RefField(out_field) });
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, nomatch);
        a.op(Opcode::Field { dst: r_chs, obj: r_cm, field: RefField(characters_field) });
        a.jnull(r_chs, nomatch);
        a.op(Opcode::Field { dst: r_len, obj: r_chs, field: RefField(0) });
        a.op(Opcode::Int { dst: r_one, ptr: RefInt(one_idx) });
        a.jslt(r_len, r_one, nomatch);
        a.op(Opcode::Field { dst: r_arr, obj: r_chs, field: RefField(1) });
        a.op(Opcode::Int { dst: r_z, ptr: RefInt(zero_idx) });
        a.op(Opcode::GetArray { dst: r_el, array: r_arr, index: r_z });
        a.jnull(r_el, nomatch);
        a.op(Opcode::UnsafeCast { dst: r_char, src: r_el });
        // anim = char.animation; name = anim.currentAnimation
        a.op(Opcode::Field { dst: r_anim, obj: r_char, field: RefField(char_anim_f) });
        a.jnull(r_anim, nomatch);
        a.op(Opcode::Field { dst: r_name, obj: r_anim, field: RefField(anim_name_f) });
        a.jnull(r_name, nomatch);
        // acc = "A:" + name + " frame " + str(currentFrame) + "/" + str(totalFrames) + "\n"
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(a_pre_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_name });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(a_frame_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Field { dst: r_int, obj: r_anim, field: RefField(anim_cur_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_int });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(a_slash_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Field { dst: r_int, obj: r_anim, field: RefField(anim_total_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_int });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(nl_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.jalways(after);
        a.place(nomatch);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(a_nomatch_g) });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.place(after);
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    // (a handler falls through to the 'f' (frame-step) check)

    // ---- 'f' command: animation frame-step (pause + advance one frame + report) ----
    let idx_f_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(f_idx) });
    let idx_jne_f = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'f' -> g-check
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let nomatch = a.label();
        let after = a.label();
        let r_mc = a.reg(mc_statics_t); let r_cm = a.reg(match_t); let r_chs = a.reg(ty::array_obj());
        let r_len = a.reg(ty::int()); let r_one = a.reg(ty::int()); let r_z = a.reg(ty::int());
        let r_arr = a.reg(ty::array()); let r_el = a.reg(ty::dynamic()); let r_char = a.reg(char_entity_t);
        let r_anim = a.reg(anim_t); let r_name = a.reg(str_t); let r_int = a.reg(ty::int());
        let r_dyn = a.reg(ty::dynamic()); let r_str = a.reg(str_t); let r_acc = a.reg(str_t); let r_lbl = a.reg(str_t);
        let r_true = a.reg(ty::boolean()); let r_rv = a.reg(ty::void());
        a.op(Opcode::Field { dst: rr(5), obj: rr(10), field: RefField(out_field) });
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, nomatch);
        a.op(Opcode::Field { dst: r_chs, obj: r_cm, field: RefField(characters_field) });
        a.jnull(r_chs, nomatch);
        a.op(Opcode::Field { dst: r_len, obj: r_chs, field: RefField(0) });
        a.op(Opcode::Int { dst: r_one, ptr: RefInt(one_idx) });
        a.jslt(r_len, r_one, nomatch);
        a.op(Opcode::Field { dst: r_arr, obj: r_chs, field: RefField(1) });
        a.op(Opcode::Int { dst: r_z, ptr: RefInt(zero_idx) });
        a.op(Opcode::GetArray { dst: r_el, array: r_arr, index: r_z });
        a.jnull(r_el, nomatch);
        a.op(Opcode::UnsafeCast { dst: r_char, src: r_el });
        // pause playback, then advance one frame via playFrame(anim, currentFrame+1)
        a.op(Opcode::Bool { dst: r_true, value: ValBool(true) });
        a.op(Opcode::SetField { obj: r_char, field: RefField(pause_field), src: r_true });
        a.op(Opcode::Field { dst: r_anim, obj: r_char, field: RefField(char_anim_f) });
        a.jnull(r_anim, nomatch);
        a.op(Opcode::Field { dst: r_int, obj: r_anim, field: RefField(anim_cur_f) });
        a.op(Opcode::Incr { dst: r_int });
        a.op(Opcode::Call2 { dst: r_rv, fun: RefFun(play_frame), arg0: r_anim, arg1: r_int });
        // report A:<name> frame <cur>/<total> (re-read after the step)
        a.op(Opcode::Field { dst: r_name, obj: r_anim, field: RefField(anim_name_f) });
        a.jnull(r_name, nomatch);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(a_pre_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_name });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(a_frame_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Field { dst: r_int, obj: r_anim, field: RefField(anim_cur_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_int });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(a_slash_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Field { dst: r_int, obj: r_anim, field: RefField(anim_total_f) });
        a.op(Opcode::ToDyn { dst: r_dyn, src: r_int });
        a.op(Opcode::Call1 { dst: r_str, fun: RefFun(std_string), arg0: r_dyn });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_str });
        a.op(Opcode::GetGlobal { dst: r_lbl, global: RefGlobal(nl_g) });
        a.op(Opcode::Call2 { dst: r_acc, fun: RefFun(str_add), arg0: r_acc, arg1: r_lbl });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.jalways(after);
        a.place(nomatch);
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(a_nomatch_g) });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.place(after);
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    // ---- 'g' command: resume animation playback ----
    let idx_g_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(g_idx) });
    let idx_jne_g = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });            // not 'g' -> L_ORIG
    {
        let mut a = Asm::new(f.regs.len() as u32);
        let nomatch = a.label();
        let after = a.label();
        let r_mc = a.reg(mc_statics_t); let r_cm = a.reg(match_t); let r_chs = a.reg(ty::array_obj());
        let r_len = a.reg(ty::int()); let r_one = a.reg(ty::int()); let r_z = a.reg(ty::int());
        let r_arr = a.reg(ty::array()); let r_el = a.reg(ty::dynamic()); let r_char = a.reg(char_entity_t);
        let r_false = a.reg(ty::boolean()); let r_acc = a.reg(str_t);
        a.op(Opcode::Field { dst: rr(5), obj: rr(10), field: RefField(out_field) });
        a.op(Opcode::GetGlobal { dst: r_mc, global: RefGlobal(mc_g) });
        a.op(Opcode::Field { dst: r_cm, obj: r_mc, field: RefField(cm_field) });
        a.jnull(r_cm, nomatch);
        a.op(Opcode::Field { dst: r_chs, obj: r_cm, field: RefField(characters_field) });
        a.jnull(r_chs, nomatch);
        a.op(Opcode::Field { dst: r_len, obj: r_chs, field: RefField(0) });
        a.op(Opcode::Int { dst: r_one, ptr: RefInt(one_idx) });
        a.jslt(r_len, r_one, nomatch);
        a.op(Opcode::Field { dst: r_arr, obj: r_chs, field: RefField(1) });
        a.op(Opcode::Int { dst: r_z, ptr: RefInt(zero_idx) });
        a.op(Opcode::GetArray { dst: r_el, array: r_arr, index: r_z });
        a.jnull(r_el, nomatch);
        a.op(Opcode::UnsafeCast { dst: r_char, src: r_el });
        a.op(Opcode::Bool { dst: r_false, value: ValBool(false) });
        a.op(Opcode::SetField { obj: r_char, field: RefField(pause_field), src: r_false });
        a.place(nomatch);   // either way, just ack PLAY (resume is idempotent / no-match harmless)
        a.op(Opcode::GetGlobal { dst: r_acc, global: RefGlobal(g_ack_g) });
        a.op(Opcode::Null { dst: rr(15) });
        a.op(Opcode::Call3 { dst: rr(6), fun: RefFun(write_str), arg0: rr(5), arg1: r_acc, arg2: rr(15) });
        a.op(Opcode::Call1 { dst: rr(6), fun: RefFun(flush), arg0: rr(5) });
        a.place(after);
        let _ = after;
        let (a_ops, a_regs) = a.finish();
        add_regs(f, &a_regs);
        ops.extend(a_ops);
    }
    // (g handler falls through to the 'n' check)

    // ---- 'n' command: addCharacter (#3) — re-arm the deferred spawn from g_saved_parts so the
    // per-frame loop drops one more fighter (the last roster char) into the LIVE match on demand,
    // no relaunch. Reuses the proven deferred-spawn path; only re-arms the pending globals. ----
    let idx_n_check = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(n_idx) });
    let idx_jne_n = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });        // not 'n' -> 'e' check (patched below)
    ops.push(Opcode::GetGlobal { dst: rr(33), global: RefGlobal(g_saved_parts) });
    let idx_n_jnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(33), offset: 0 });               // no match started -> n_done
    ops.push(Opcode::Field { dst: rr(16), obj: rr(33), field: RefField(0) });         // parts.length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(five_idx) });
    let idx_n_jslt = ops.len();
    ops.push(Opcode::JSLt { a: rr(16), b: rr(39), offset: 0 });       // length<5 (no extra char) -> n_done
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_parts), src: rr(33) }); // re-arm parts
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(one_idx) });
    ops.push(Opcode::Sub { dst: rr(16), a: rr(16), b: rr(39) });      // length - 1 = last extra index
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_pending_idx), src: rr(16) });    // re-arm idx -> spawns next frame
    let idx_n_done = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_n_jnull] { *offset = idx_n_done as i32 - idx_n_jnull as i32 - 1; }
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_n_jslt] { *offset = idx_n_done as i32 - idx_n_jslt as i32 - 1; }
    // (n handler falls through to the 'e' check, which rejects 'n')

    // ---- 'e' (eval) APPENDED at the end of the dispatch chain (after 'g'), so the
    // proven x->p->c->s->...->g chain is byte-identical to baseline. 'e' no-match -> L_ORIG. ----
    let idx_e_check = ops.len();
    // ---- 'e' (eval): parse + execute an hscript string, write "E:<result>\n". SPIKE:
    // a hardcoded script ("1 + 2") proves the in-engine hscript pipeline end-to-end;
    // the socket-driven arbitrary-script form follows once this is green. This single
    // hook is the foundation that replaces the per-command bytecode handlers. ----
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(e_idx) });
    let idx_jne_e = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'e' -> L_AFTER_E ('x' check)
    let _ = eval_script_g;
    // ---- read the rest of the line ("e <script…>") into g_buf, then getString -> rr14 ----
    // (mirrors the proven `s`-handler drain: accumulate bytes until '\n' or EOF.)
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_blen), src: rr(39) });
    let idx_e_drain = ops.len();
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Int { dst: r_zero, ptr: RefInt(zero_idx) });
    let idx_e_jslt = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: r_zero, offset: 0 });            // no more data -> getString
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(nl_idx) });
    let idx_e_jeq = ops.len();
    ops.push(Opcode::JEq { a: r_c, b: rr(16), offset: 0 });             // '\n' -> getString
    ops.push(Opcode::GetGlobal { dst: rr(51), global: RefGlobal(g_buf) });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_blen) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(bytes_set), arg0: rr(51), arg1: rr(39), arg2: r_c });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_blen) });
    ops.push(Opcode::Incr { dst: rr(39) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_blen), src: rr(39) });
    let idx_e_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> drain
    let idx_e_getstr = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(51), global: RefGlobal(g_buf) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetGlobal { dst: rr(16), global: RefGlobal(g_blen) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call4 { dst: rr(14), fun: RefFun(bytes_getstring), arg0: rr(51), arg1: rr(39), arg2: rr(16), arg3: rr(15) });
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_e_jslt] { *offset = idx_e_getstr as i32 - idx_e_jslt as i32 - 1; }
    if let Opcode::JEq  { offset, .. } = &mut ops[idx_e_jeq]  { *offset = idx_e_getstr as i32 - idx_e_jeq as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_e_jback] { *offset = idx_e_drain as i32 - idx_e_jback as i32 - 1; }
    // Save the command line: rr14 is reused by commands.hsx load + p0/characters bindings
    // below, so we parse the command AFTER the interp is ready, from this saved copy.
    ops.push(Opcode::Mov { dst: rr(55), src: rr(14) });
    // ---- get-or-create the PERSISTENT top-scope interp, loaded with the engine's global
    // API via applyInterpreterGlobals (CState/HitboxStats/events/… — exactly how Main::init
    // readies every script). Created once, reused for every eval; this is the single
    // engine-linked interp all commands eventually move into as one hscript file. ----
    let _ = (hs_execute, eval_cs_g);
    ops.push(Opcode::GetGlobal { dst: cached_interp_reg, global: RefGlobal(g_interp) });
    ops.push(Opcode::GetGlobal { dst: rr(64), global: RefGlobal(g_interp_is_content) });
    ops.push(Opcode::Mov { dst: e_interp, src: cached_interp_reg });
    let idx_e_haveinterp = ops.len();
    ops.push(Opcode::JTrue { cond: rr(64), offset: 0 });                // content interp cached -> reuse
    // Prefer a LIVE content interpreter: currentMatch -> stageEntity -> its ApiScript -> runner ->
    // interpreter. That one already holds the content bindings, so the sandbox surface is present
    // by construction rather than reconstructed. Falls back to building our own when there is no
    // match or the stage carries no script.
    ops.push(Opcode::Null { dst: e_interp });
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) });
    let idx_bi_nomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });
    ops.push(Opcode::Field { dst: stage_reg, obj: rr(44), field: RefField(stage_field) });
    let idx_bi_nostage = ops.len();
    ops.push(Opcode::JNull { reg: stage_reg, offset: 0 });
    ops.push(Opcode::Field { dst: apiscript_reg, obj: stage_reg, field: RefField(stage_apiscript_field) });
    let idx_bi_noscript = ops.len();
    ops.push(Opcode::JNull { reg: apiscript_reg, offset: 0 });
    ops.push(Opcode::Field { dst: runner_iface_reg, obj: apiscript_reg, field: RefField(apiscript_runner_field) });
    let idx_bi_norunner = ops.len();
    ops.push(Opcode::JNull { reg: runner_iface_reg, offset: 0 });
    // The cast is GUARDED: only content authored as hscript runs on an HscriptRunner. A built-in
    // stage is compiled haxescript and runs on a different runner entirely, so an unguarded cast
    // throws and takes the engine down -- `e` would crash on every shipped stage. On a failed cast
    // the trap leaves the interpreter null and the fallback below builds our own.
    ops.push(Opcode::Null { dst: hscript_runner_reg });
    let idx_bi_trap = ops.len();
    ops.push(Opcode::Trap { exc: rr(28), offset: 0 });
    ops.push(Opcode::SafeCast { dst: hscript_runner_reg, src: runner_iface_reg });
    ops.push(Opcode::EndTrap { exc: rr(28) });
    let idx_bi_castdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_bi_castfail = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(28) });
    ops.push(Opcode::Null { dst: hscript_runner_reg });
    let idx_bi_castjoin = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[idx_bi_trap] { *offset = idx_bi_castfail as i32 - idx_bi_trap as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_bi_castdone] { *offset = idx_bi_castjoin as i32 - idx_bi_castdone as i32 - 1; }
    let idx_bi_nocast = ops.len();
    ops.push(Opcode::JNull { reg: hscript_runner_reg, offset: 0 });
    ops.push(Opcode::Field { dst: e_interp, obj: hscript_runner_reg, field: RefField(runner_interp_field) });
    let idx_bi_done = ops.len();
    for j in [idx_bi_nomatch, idx_bi_nostage, idx_bi_noscript, idx_bi_norunner, idx_bi_nocast] {
        if let Opcode::JNull { offset, .. } = &mut ops[j] { *offset = idx_bi_done as i32 - j as i32 - 1; }
    }
    // borrowed successfully? mark the cache as content-backed and skip building
    // Second source: a live CHARACTER's script. Converted characters are hscript, so this covers
    // every built-in stage, which is most of them.
    let idx_c_haveinterp = ops.len();
    ops.push(Opcode::JNotNull { reg: e_interp, offset: 0 });    // stage gave us one -> done
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) });
    let idx_c_nomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });
    ops.push(Opcode::Field { dst: rr(33), obj: rr(44), field: RefField(characters_field) });
    let idx_c_noarr = ops.len();
    ops.push(Opcode::JNull { reg: rr(33), offset: 0 });
    ops.push(Opcode::Field { dst: rr(16), obj: rr(33), field: RefField(0) });   // length
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    let idx_c_empty = ops.len();
    ops.push(Opcode::JSGte { a: rr(39), b: rr(16), offset: 0 });                // 0 >= length -> none
    ops.push(Opcode::Field { dst: rr(32), obj: rr(33), field: RefField(1) });   // native array
    ops.push(Opcode::GetArray { dst: rr(28), array: rr(32), index: rr(39) });   // characters[0]
    ops.push(Opcode::Null { dst: borrow_entity_reg });
    let idx_c_trap = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: borrow_entity_reg, src: rr(28) });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let idx_c_castok = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_c_castfail = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: borrow_entity_reg });
    let idx_c_castjoin = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[idx_c_trap] { *offset = idx_c_castfail as i32 - idx_c_trap as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_c_castok] { *offset = idx_c_castjoin as i32 - idx_c_castok as i32 - 1; }
    let idx_c_nocast = ops.len();
    ops.push(Opcode::JNull { reg: borrow_entity_reg, offset: 0 });
    ops.push(Opcode::Field { dst: apiscript_reg, obj: borrow_entity_reg, field: RefField(stage_apiscript_field) });
    let idx_c_noscript = ops.len();
    ops.push(Opcode::JNull { reg: apiscript_reg, offset: 0 });
    ops.push(Opcode::Field { dst: runner_iface_reg, obj: apiscript_reg, field: RefField(apiscript_runner_field) });
    let idx_c_norunner = ops.len();
    ops.push(Opcode::JNull { reg: runner_iface_reg, offset: 0 });
    ops.push(Opcode::Null { dst: hscript_runner_reg });
    let idx_c_trap2 = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: hscript_runner_reg, src: runner_iface_reg });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let idx_c_cast2ok = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_c_cast2fail = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: hscript_runner_reg });
    let idx_c_cast2join = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[idx_c_trap2] { *offset = idx_c_cast2fail as i32 - idx_c_trap2 as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_c_cast2ok] { *offset = idx_c_cast2join as i32 - idx_c_cast2ok as i32 - 1; }
    let idx_c_nocast2 = ops.len();
    ops.push(Opcode::JNull { reg: hscript_runner_reg, offset: 0 });
    ops.push(Opcode::Field { dst: e_interp, obj: hscript_runner_reg, field: RefField(runner_interp_field) });
    let idx_c_done = ops.len();
    for j in [idx_c_nomatch, idx_c_noarr, idx_c_nocast, idx_c_noscript, idx_c_norunner, idx_c_nocast2] {
        if let Opcode::JNull { offset, .. } = &mut ops[j] { *offset = idx_c_done as i32 - j as i32 - 1; }
    }
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_c_haveinterp] { *offset = idx_c_done as i32 - idx_c_haveinterp as i32 - 1; }
    if let Opcode::JSGte { offset, .. } = &mut ops[idx_c_empty] { *offset = idx_c_done as i32 - idx_c_empty as i32 - 1; }

    let idx_bi_have = ops.len();
    ops.push(Opcode::JNull { reg: e_interp, offset: 0 });      // nothing borrowed -> fall through
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(true) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_interp_is_content), src: rr(64) });
    let idx_bi_borrowed = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                   // -> prepare
    // nothing to borrow: keep the fallback interp we built earlier, if any
    ops.push(Opcode::Mov { dst: e_interp, src: cached_interp_reg });
    let idx_bi_reuse_fallback = ops.len();
    ops.push(Opcode::JNotNull { reg: e_interp, offset: 0 });
    ops.push(Opcode::New { dst: e_interp });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_interp_ctor), arg0: e_interp });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_apply_globals), arg0: e_interp }); // load engine API
    // a fallback interp is NOT final: leaving the flag false means the next eval tries the borrow
    // again, so `e` upgrades itself to the content interpreter as soon as a match is running.
    ops.push(Opcode::Bool { dst: rr(64), value: ValBool(false) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_interp_is_content), src: rr(64) });
    // Fallback path only: declare `match` as null so commands.hsx can test for a real one without
    // throwing on an unset name. On the borrowed path the runner's own `match` must survive.
    ops.push(Opcode::Null { dst: rr(28) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_match_facade_probe_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    let idx_bi_built = ops.len();
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_bi_have] { *offset = idx_bi_built as i32 - idx_bi_have as i32 - 1; }
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_interp), src: e_interp });
    // load the hscript command script (commands.hsx) (the ported command implementations) into the interp, once.
    ops.push(Opcode::New { dst: e_parser });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_parser_ctor), arg0: e_parser });
    // the engine's own drawing classes, by name, so a script can draw: `new Graphics(parent)`,
    // `new Text(DefaultFont.get(), parent)`. a class this build does not have is left out.
    // and the classes this launch's injections import. before any script loads, so a script can
    // use one as it loads.
    // the pictures read so far (nothing, the first time)
    ops.push(Opcode::GetGlobal { dst: picture_store_reg, global: RefGlobal(g_picture_store) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(picture_store_name_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: picture_store_reg });
    for ((name_g, class_g, _), class_reg) in drawing_classes.iter().zip(&drawing_regs) {
        ops.push(Opcode::GetGlobal { dst: *class_reg, global: RefGlobal(*class_g) });
        // as the object it is: boxed, a script's call through it takes the game down
        ops.push(Opcode::UnsafeCast { dst: rr(28), src: *class_reg });
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(*name_g) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    }
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(commands_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: e_expr, fun: RefFun(hs_parse), arg0: e_parser, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call2 { dst: e_result, fun: RefFun(hs_interp_script), arg0: e_expr, arg1: e_interp });
    // bind __interp = the interp itself, __parser = this parser (both reused by __eval()).
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_interp_g) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: e_interp });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_parser_g) });
    ops.push(Opcode::ToDyn { dst: rr(28), src: e_parser });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    // bind __td = Tildebugger statics (so commands.hsx's Engine.log can call __td.log).
    ops.push(Opcode::GetGlobal { dst: rr(23), global: RefGlobal(tilde_global) });
    // as the object it is: boxed, a script's call through it takes the game down
    ops.push(Opcode::UnsafeCast { dst: rr(28), src: rr(23) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_td_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    // the injections' scripts, each under its own trap: what one throws is kept in `__injectionError`
    for g in &injection_scripts {
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(*g) });
        ops.push(Opcode::Null { dst: rr(15) });
        let trap_at = ops.len();
        ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
        ops.push(Opcode::Call3 { dst: e_expr, fun: RefFun(hs_parse), arg0: e_parser, arg1: rr(14), arg2: rr(15) });
        ops.push(Opcode::Call2 { dst: e_result, fun: RefFun(hs_interp_script), arg0: e_expr, arg1: e_interp });
        ops.push(Opcode::EndTrap { exc: rr(29) });
        let over_at = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });
        let fail_at = ops.len();
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(injection_error_g) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(29) });
        let next_at = ops.len();
        if let Opcode::Trap { offset, .. } = &mut ops[trap_at] { *offset = fail_at as i32 - trap_at as i32 - 1; }
        if let Opcode::JAlways { offset } = &mut ops[over_at] { *offset = next_at as i32 - over_at as i32 - 1; }
    }
    // keep the pictures the scripts read, for the next interpreter
    ops.push(Opcode::Field { dst: interp_vars_reg, obj: e_interp, field: RefField(interp_vars_f) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(picture_store_name_g) });
    ops.push(Opcode::Call2 { dst: picture_store_reg, fun: RefFun(interp_vars_get), arg0: interp_vars_reg, arg1: rr(14) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_picture_store), src: picture_store_reg });
    let idx_e_interp_ready = ops.len();
    if let Opcode::JTrue { offset, .. } = &mut ops[idx_e_haveinterp] { *offset = idx_e_interp_ready as i32 - idx_e_haveinterp as i32 - 1; }
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_bi_reuse_fallback] { *offset = idx_e_interp_ready as i32 - idx_bi_reuse_fallback as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_bi_have] { *offset = idx_bi_borrowed as i32 - idx_bi_have as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_bi_borrowed] { *offset = idx_bi_built as i32 - idx_bi_borrowed as i32 - 1; }
    // ---- bind p0 = MatchController.currentMatch.characters[0] (as Dynamic; null if no match) ----
    // so scripts can reach the live character: `p0.toState(...)`, `p0.body.x`, etc.
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) });   // currentMatch
    // NOTE: `match` is an hscript facade defined in commands.hsx (pxf.core.Match has no
    // RTTI so its fields/methods don't reflect); we bind the reliable `characters` array
    // below and the facade reads it. eval_match_g kept for reference.
    let _ = eval_match_g;
    let idx_e_p0null = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });                                // no match -> p0 = null
    ops.push(Opcode::Field { dst: rr(33), obj: rr(44), field: RefField(characters_field) }); // ArrayObj
    // bind `characters` = the live character ArrayObj (reliable: field-index nav, hscript
    // handles Array natively — characters[0], characters.length, characters[0].getStateName()).
    ops.push(Opcode::ToDyn { dst: rr(28), src: rr(33) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_chars_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    let idx_e_chnull = ops.len();
    ops.push(Opcode::JNull { reg: rr(33), offset: 0 });
    ops.push(Opcode::Field { dst: rr(32), obj: rr(33), field: RefField(1) });          // .array (native)
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetArray { dst: rr(28), array: rr(32), index: rr(39) });          // characters[0] -> Dynamic
    let idx_e_p0done = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                                           // -> setVar
    let idx_e_bindnull = ops.len();
    ops.push(Opcode::Null { dst: rr(28) });
    let idx_e_setp0 = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_p0_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    if let Opcode::JNull { offset, .. } = &mut ops[idx_e_p0null] { *offset = idx_e_bindnull as i32 - idx_e_p0null as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_e_chnull] { *offset = idx_e_bindnull as i32 - idx_e_chnull as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_e_p0done] { *offset = idx_e_setp0 as i32 - idx_e_p0done as i32 - 1; }
    // bind p1, p2, p3 = the live match's extra players (slots 1..3). We read the real
    // currentMatch.characters ArrayObj LENGTH in bytecode (field 0 — works fine; only hscript
    // lacks RTTI on this ArrayObj) and bind p<slot> = characters[slot] when slot < length, else
    // null. getCharacters() in commands.hsx drops the nulls, so each p<slot> appears only once the
    // match actually has that many players. Each bound p<slot> has the full Character API.
    // currentMatch.characters -> rr33 (ArrayObj), length -> rr16, native array -> rr32. Defensive:
    // no match / no array -> all extras null.
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(zero_idx) });                      // default length 0
    ops.push(Opcode::Null { dst: rr(32) });                                            // default no native array
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) });   // currentMatch
    let idx_px_jnomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });                                // no match -> extras null
    ops.push(Opcode::Field { dst: rr(33), obj: rr(44), field: RefField(characters_field) }); // ArrayObj
    let idx_px_jnoarr = ops.len();
    ops.push(Opcode::JNull { reg: rr(33), offset: 0 });                                // no array -> extras null
    ops.push(Opcode::Field { dst: rr(16), obj: rr(33), field: RefField(0) });          // characters.length
    ops.push(Opcode::Field { dst: rr(32), obj: rr(33), field: RefField(1) });          // characters.array (native)
    let idx_px_ready = ops.len();
    if let Opcode::JNull { offset, .. } = &mut ops[idx_px_jnomatch] { *offset = idx_px_ready as i32 - idx_px_jnomatch as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_px_jnoarr]   { *offset = idx_px_ready as i32 - idx_px_jnoarr as i32 - 1; }
    // for slot in 1..=3: p<slot> = (slot < length && array != null) ? array[slot] : null
    for (slot_idx, name_g) in [(one_idx, eval_p1_g), (two_idx, eval_p2_g), (three_idx, eval_p3_g)] {
        ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(slot_idx) });                  // slot
        let idx_s_jnull = ops.len();
        ops.push(Opcode::JSGte { a: rr(39), b: rr(16), offset: 0 });                   // slot >= length -> null
        let idx_s_jnoarr = ops.len();
        ops.push(Opcode::JNull { reg: rr(32), offset: 0 });                            // no array -> null
        ops.push(Opcode::GetArray { dst: rr(28), array: rr(32), index: rr(39) });      // characters[slot]
        let idx_s_jset = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });                                       // -> setVar
        let idx_s_null = ops.len();
        ops.push(Opcode::Null { dst: rr(28) });
        let idx_s_set = ops.len();
        if let Opcode::JSGte   { offset, .. } = &mut ops[idx_s_jnull]  { *offset = idx_s_null as i32 - idx_s_jnull as i32 - 1; }
        if let Opcode::JNull   { offset, .. } = &mut ops[idx_s_jnoarr] { *offset = idx_s_null as i32 - idx_s_jnoarr as i32 - 1; }
        if let Opcode::JAlways { offset, .. } = &mut ops[idx_s_jset]   { *offset = idx_s_set as i32 - idx_s_jset as i32 - 1; }
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(name_g) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    }
    // ---- bind stageEntity = the live stage entity (null if no match) ----
    // Deliberately NOT named `stage`: the script API's ambient `stage` is the StageApi
    // sandbox, a different object with a smaller surface, and calling one `stage` would
    // imply a parity with converted scripts that doesn't hold (see the note at stage_field).
    // This is the raw entity, for tooling that needs what's actually in the match rather
    // than what content is allowed to touch — placement diffing against SSF2's display list.
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    emit_guarded_chain(&mut ops, rr(43), rr(28), &[
        Hop { field: cm_field, reg: rr(44) },        // currentMatch
        Hop { field: stage_field, reg: stage_reg },  // .stageEntity
    ]);
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_stage_ent_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    // ---- crash-proof eval: parse + run inside a Trap. On ANY error (parse OR runtime)
    // log to the engine (Sys.println -> engine log) AND return "ERR: <msg>" to Peptide.
    // Uses exprReturn (throws on error, unlike interpretScript which swallows) with the
    // same depth/declared reset, so the interpreter can never crash the game frame. ----
    let _ = (hs_interp_script, eval_interp_g, eval_parser_g, eval_cmd_g);
    let idx_eval_trap = ops.len();
    ops.push(Opcode::Trap { exc: e_result, offset: 0 });                 // exception -> L_CATCH (patched)
    ops.push(Opcode::New { dst: e_parser });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_parser_ctor), arg0: e_parser });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: e_expr, fun: RefFun(hs_parse), arg0: e_parser, arg1: rr(55), arg2: rr(15) });
    // guard: a null expr would make exprReturn segfault (uncatchable) — skip it.
    let idx_eval_jnotnull = ops.len();
    ops.push(Opcode::JNotNull { reg: e_expr, offset: 0 });               // expr != null -> run it
    ops.push(Opcode::Null { dst: e_result });                            // null/empty -> result null
    let idx_eval_jrun_done = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                             // -> after run
    let idx_eval_run = ops.len();
    // reset interp (depth=0, declared=new ArrayObj) — same as ApiScript.interpretScript
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::SetField { obj: e_interp, field: RefField(hs_depth_f), src: rr(39) });   // .depth = 0
    ops.push(Opcode::New { dst: rr(33) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_arr_ctor), arg0: rr(33) });
    ops.push(Opcode::SetField { obj: e_interp, field: RefField(hs_declared_f), src: rr(33) });   // .declared = new
    ops.push(Opcode::Call2 { dst: e_result, fun: RefFun(hs_expr_return), arg0: e_interp, arg1: e_expr });
    let idx_eval_after_run = ops.len();
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(std_string), arg0: e_result }); // rr53 = result string
    ops.push(Opcode::EndTrap { exc: e_result });                         // normal path: pop trap
    let idx_eval_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                             // -> L_WRITE (patched)
    let idx_eval_catch = ops.len();
    ops.push(Opcode::EndTrap { exc: e_result });                         // catch: pop trap (e_result = exception)
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(std_string), arg0: e_result }); // exception -> string
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(err_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(53), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) }); // "ERR: " + msg
    // engine-log it to the in-game console: Tildebugger.log("[peptide] eval error: "+msg, null, null)
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(err_log_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(tilde_log), arg0: rr(56), arg1: rr(15), arg2: rr(15) });
    let idx_eval_write = ops.len();
    // wire the internal jumps
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_eval_jnotnull] { *offset = idx_eval_run as i32 - idx_eval_jnotnull as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_eval_jrun_done] { *offset = idx_eval_after_run as i32 - idx_eval_jrun_done as i32 - 1; }
    if let Opcode::Trap { offset, .. } = &mut ops[idx_eval_trap] { *offset = idx_eval_catch as i32 - idx_eval_trap as i32; } // catch = trap + offset
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_eval_jdone] { *offset = idx_eval_write as i32 - idx_eval_jdone as i32 - 1; }
    // out = "E:" + rr53 + "\n"  (rr53 = result or "ERR: ..." string)
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(53), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_nl_g) });
    ops.push(Opcode::Call2 { dst: rr(53), fun: RefFun(str_add), arg0: rr(53), arg1: rr(14) });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(53), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_e_jdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> L_ORIG (patched in the n-block)

    // ---- 'i' (input): override player held controls — drives the engine's OWN
    // input→action mapping, not a synthetic keypress. APPENDED at the END of the
    // dispatch chain (after 'e') per the JIT-fragility rule: the proven
    // x->p->c->s->...->g->e prefix (and its register indices) stays byte-identical,
    // so s/e don't mis-JIT. Parses a decimal button bitmask from the rest of the line
    // into g_inject_held; the Character.updateGameInput epilogue applies it every
    // frame. 'i' no-match -> L_ORIG; a handled 'i' also falls through to L_ORIG (its
    // byte + the rest of the line are consumed by the digit loop). ----
    let idx_i_check = ops.len();
    let i_b = add_regs(f, &[ty::int(), ty::int(), ty::int()]); // acc, digit, tmp (all Int)
    let (r_acc, r_dig, r_tmp) = (Reg(i_b), Reg(i_b + 1), Reg(i_b + 2));
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(i_idx) });
    let idx_jne_i = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'i' -> L_ORIG
    ops.push(Opcode::Int { dst: r_acc, ptr: RefInt(zero_idx) });        // acc = 0
    let idx_i_loop = ops.len();
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Int { dst: r_tmp, ptr: RefInt(zero_idx) });
    let idx_i_jneg = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: r_tmp, offset: 0 });             // c<0 (EOF) -> done
    ops.push(Opcode::Int { dst: r_tmp, ptr: RefInt(nl_idx) });
    let idx_i_jnl = ops.len();
    ops.push(Opcode::JEq { a: r_c, b: r_tmp, offset: 0 });              // '\n' -> done
    ops.push(Opcode::Int { dst: r_tmp, ptr: RefInt(i_zero_char) });
    let idx_i_jlt0 = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: r_tmp, offset: 0 });             // c<'0' -> loop (skip non-digit)
    ops.push(Opcode::Int { dst: r_tmp, ptr: RefInt(i_nine_char) });
    let idx_i_jgt9 = ops.len();
    ops.push(Opcode::JSGt { a: r_c, b: r_tmp, offset: 0 });             // c>'9' -> loop (skip non-digit)
    // acc = acc*10 + (c - '0')
    ops.push(Opcode::Int { dst: r_tmp, ptr: RefInt(i_zero_char) });
    ops.push(Opcode::Sub { dst: r_dig, a: r_c, b: r_tmp });
    ops.push(Opcode::Int { dst: r_tmp, ptr: RefInt(i_ten) });
    ops.push(Opcode::Mul { dst: r_acc, a: r_acc, b: r_tmp });
    ops.push(Opcode::Add { dst: r_acc, a: r_acc, b: r_dig });
    let idx_i_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> loop
    let idx_i_done = ops.len();
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_inject_held), src: r_acc });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(i_ok_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_i_after = ops.len(); // 'i' done: falls through to the 'u' check below
    if let Opcode::JNotEq  { offset, .. } = &mut ops[idx_jne_i]  { *offset = idx_i_after as i32 - idx_jne_i as i32 - 1; }
    // ---- 'u' (speed) command: a decimal frames-per-tick into g_turbo. Same parser as 'i',
    // appended after it for the same reason it was appended after 'e'. ----
    let idx_u_check = ops.len();
    let u_b = add_regs(f, &[ty::int(), ty::int(), ty::int()]);
    let (u_acc, u_dig, u_tmp) = (Reg(u_b), Reg(u_b + 1), Reg(u_b + 2));
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(u_idx) });
    let idx_jne_u = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'u' -> L_ORIG
    ops.push(Opcode::Int { dst: u_acc, ptr: RefInt(zero_idx) });
    let idx_u_loop = ops.len();
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Int { dst: u_tmp, ptr: RefInt(zero_idx) });
    let idx_u_jneg = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: u_tmp, offset: 0 });
    ops.push(Opcode::Int { dst: u_tmp, ptr: RefInt(nl_idx) });
    let idx_u_jnl = ops.len();
    ops.push(Opcode::JEq { a: r_c, b: u_tmp, offset: 0 });
    ops.push(Opcode::Int { dst: u_tmp, ptr: RefInt(i_zero_char) });
    let idx_u_jlt0 = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: u_tmp, offset: 0 });
    ops.push(Opcode::Int { dst: u_tmp, ptr: RefInt(i_nine_char) });
    let idx_u_jgt9 = ops.len();
    ops.push(Opcode::JSGt { a: r_c, b: u_tmp, offset: 0 });
    ops.push(Opcode::Int { dst: u_tmp, ptr: RefInt(i_zero_char) });
    ops.push(Opcode::Sub { dst: u_dig, a: r_c, b: u_tmp });
    ops.push(Opcode::Int { dst: u_tmp, ptr: RefInt(i_ten) });
    ops.push(Opcode::Mul { dst: u_acc, a: u_acc, b: u_tmp });
    ops.push(Opcode::Add { dst: u_acc, a: u_acc, b: u_dig });
    let idx_u_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_u_done = ops.len();
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_turbo), src: u_acc });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(u_ok_g) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(14), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_u_after = ops.len(); // 'u' handled / not 'u' -> the 'j' check
    // ---- 'j' (eval in an entity): `j<t><hscript>` runs the script in the interpreter that
    // entity's OWN script runs on -- its locals, its `self`, its `match` -- rather than the
    // console's. 't' is 's' for the stage or a slot digit for a character. Nothing is cached
    // and nothing is loaded into that interpreter (the console's helpers would shadow the
    // script's own names), so what runs is exactly what the script could have written. ----
    let j_regs = add_regs(f, &[ty::int(), ty::int(), ty::dynamic(), ty::int(), ty::interp()]);
    let (j_tgt, j_n, j_entdyn, j_slot, j_cached) = (Reg(j_regs), Reg(j_regs + 1), Reg(j_regs + 2), Reg(j_regs + 3), Reg(j_regs + 4));
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(j_idx) });
    let idx_jne_j = ops.len();
    ops.push(Opcode::JNotEq { a: r_c, b: rr(16), offset: 0 });          // not 'j' -> L_ORIG
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Mov { dst: j_tgt, src: r_c });
    // the rest of the line -> rr55 (the same drain the 'e' handler proves)
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_blen), src: rr(39) });
    let idx_j_drain = ops.len();
    ops.push(Opcode::Call1 { dst: r_c, fun: RefFun(recv_char), arg0: r_handle });
    ops.push(Opcode::Int { dst: r_zero, ptr: RefInt(zero_idx) });
    let idx_j_jslt = ops.len();
    ops.push(Opcode::JSLt { a: r_c, b: r_zero, offset: 0 });
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(nl_idx) });
    let idx_j_jeq = ops.len();
    ops.push(Opcode::JEq { a: r_c, b: rr(16), offset: 0 });
    ops.push(Opcode::GetGlobal { dst: rr(51), global: RefGlobal(g_buf) });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_blen) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(bytes_set), arg0: rr(51), arg1: rr(39), arg2: r_c });
    ops.push(Opcode::GetGlobal { dst: rr(39), global: RefGlobal(g_blen) });
    ops.push(Opcode::Incr { dst: rr(39) });
    ops.push(Opcode::SetGlobal { global: RefGlobal(g_blen), src: rr(39) });
    let idx_j_jback = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_getstr = ops.len();
    ops.push(Opcode::GetGlobal { dst: rr(51), global: RefGlobal(g_buf) });
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::GetGlobal { dst: rr(16), global: RefGlobal(g_blen) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call4 { dst: rr(14), fun: RefFun(bytes_getstring), arg0: rr(51), arg1: rr(39), arg2: rr(16), arg3: rr(15) });
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_j_jslt] { *offset = idx_j_getstr as i32 - idx_j_jslt as i32 - 1; }
    if let Opcode::JEq  { offset, .. } = &mut ops[idx_j_jeq]  { *offset = idx_j_getstr as i32 - idx_j_jeq as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_jback] { *offset = idx_j_drain as i32 - idx_j_jback as i32 - 1; }
    ops.push(Opcode::Mov { dst: rr(55), src: rr(14) });
    // ---- the entity's interpreter -> e_interp, or null ----
    ops.push(Opcode::Null { dst: e_interp });
    ops.push(Opcode::GetGlobal { dst: rr(43), global: RefGlobal(mc_g) });
    ops.push(Opcode::Field { dst: rr(44), obj: rr(43), field: RefField(cm_field) });
    let idx_j_nomatch = ops.len();
    ops.push(Opcode::JNull { reg: rr(44), offset: 0 });
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(s_idx) });
    let idx_j_notstage = ops.len();
    ops.push(Opcode::JNotEq { a: j_tgt, b: rr(16), offset: 0 });      // not 's' -> a character slot
    ops.push(Opcode::Field { dst: borrow_entity_reg, obj: rr(44), field: RefField(stage_field) });
    ops.push(Opcode::Mov { dst: j_entdyn, src: borrow_entity_reg });
    ops.push(Opcode::Int { dst: j_slot, ptr: RefInt(four_idx) });
    let idx_j_tochain = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> the script chain
    let idx_j_slot = ops.len();
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(i_zero_char) });
    ops.push(Opcode::Sub { dst: j_n, a: j_tgt, b: rr(16) });           // slot = t - '0'
    ops.push(Opcode::Int { dst: r_zero, ptr: RefInt(zero_idx) });
    let idx_j_neg = ops.len();
    ops.push(Opcode::JSLt { a: j_n, b: r_zero, offset: 0 });            // below '0' -> none
    ops.push(Opcode::Field { dst: rr(33), obj: rr(44), field: RefField(characters_field) });
    let idx_j_noarr = ops.len();
    ops.push(Opcode::JNull { reg: rr(33), offset: 0 });
    ops.push(Opcode::Field { dst: rr(16), obj: rr(33), field: RefField(0) });   // length
    let idx_j_past = ops.len();
    ops.push(Opcode::JSGte { a: j_n, b: rr(16), offset: 0 });           // slot >= length -> none
    ops.push(Opcode::Field { dst: rr(32), obj: rr(33), field: RefField(1) });   // native array
    ops.push(Opcode::GetArray { dst: rr(28), array: rr(32), index: j_n });
    ops.push(Opcode::Mov { dst: j_entdyn, src: rr(28) });
    ops.push(Opcode::Mov { dst: j_slot, src: j_n });
    ops.push(Opcode::Null { dst: borrow_entity_reg });
    let idx_j_trap = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: borrow_entity_reg, src: rr(28) });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let idx_j_castok = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_castfail = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: borrow_entity_reg });
    let idx_j_castjoin = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[idx_j_trap] { *offset = idx_j_castfail as i32 - idx_j_trap as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_castok] { *offset = idx_j_castjoin as i32 - idx_j_castok as i32 - 1; }
    // the script chain, from whichever entity: its ApiScript -> runner -> (an hscript runner) -> interpreter
    let idx_j_chain = ops.len();
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_tochain] { *offset = idx_j_chain as i32 - idx_j_tochain as i32 - 1; }
    let idx_j_noent = ops.len();
    ops.push(Opcode::JNull { reg: borrow_entity_reg, offset: 0 });
    ops.push(Opcode::Field { dst: apiscript_reg, obj: borrow_entity_reg, field: RefField(stage_apiscript_field) });
    let idx_j_noscript = ops.len();
    ops.push(Opcode::JNull { reg: apiscript_reg, offset: 0 });
    ops.push(Opcode::Field { dst: runner_iface_reg, obj: apiscript_reg, field: RefField(apiscript_runner_field) });
    let idx_j_norunner = ops.len();
    ops.push(Opcode::JNull { reg: runner_iface_reg, offset: 0 });
    ops.push(Opcode::Null { dst: hscript_runner_reg });
    let idx_j_trap2 = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: hscript_runner_reg, src: runner_iface_reg });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let idx_j_cast2ok = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_cast2fail = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: hscript_runner_reg });
    let idx_j_cast2join = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[idx_j_trap2] { *offset = idx_j_cast2fail as i32 - idx_j_trap2 as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_cast2ok] { *offset = idx_j_cast2join as i32 - idx_j_cast2ok as i32 - 1; }
    let idx_j_nocast = ops.len();
    ops.push(Opcode::JNull { reg: hscript_runner_reg, offset: 0 });
    ops.push(Opcode::Field { dst: e_interp, obj: hscript_runner_reg, field: RefField(runner_interp_field) });
    let idx_j_have = ops.len();
    for jj in [idx_j_nomatch, idx_j_noarr, idx_j_noent, idx_j_noscript, idx_j_norunner, idx_j_nocast] {
        if let Opcode::JNull { offset, .. } = &mut ops[jj] { *offset = idx_j_have as i32 - jj as i32 - 1; }
    }
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_j_notstage] { *offset = idx_j_slot as i32 - idx_j_notstage as i32 - 1; }
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_j_neg] { *offset = idx_j_have as i32 - idx_j_neg as i32 - 1; }
    if let Opcode::JSGte { offset, .. } = &mut ops[idx_j_past] { *offset = idx_j_have as i32 - idx_j_past as i32 - 1; }
    // ---- run it there, or say why not ----
    let idx_j_jrun = ops.len();
    ops.push(Opcode::JNotNull { reg: e_interp, offset: 0 });
    // which of the two it is: no entity at all, or one whose script is compiled
    let idx_j_jent = ops.len();
    ops.push(Opcode::JNotNull { reg: borrow_entity_reg, offset: 0 });
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(j_noent_g) });
    let idx_j_jwrite1 = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> write
    let idx_j_compiled = ops.len();
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_j_jent] { *offset = idx_j_compiled as i32 - idx_j_jent as i32 - 1; }
    // A COMPILED SCRIPT GETS AN INTERPRETER MADE FOR IT: a fresh one, given the engine's globals
    // (an object goes into the interpreter by a plain move: boxing a typed register carries the
    // register's static type, and a value boxed that way prints as its base class, is not equal
    // to itself, and calls through the wrong layout)
    // and then bound to the objects the compiled script was written against, read off the
    // script object its runner holds. `self` is the script's own api object, so the script-side
    // surface is all there; `script` is the compiled object itself, whose state is named fields.
    // Made per call: nothing of the console's is loaded, and nothing is cached.
    let j_hr = Reg(add_regs(f, &[haxe_runner_t]));
    let j_hs = Reg(add_regs(f, &[haxe_script_t]));
    let j_fregs: Vec<Reg> = script_bindings.iter().map(|(_, _, t)| Reg(add_regs(f, &[*t]))).collect();
    ops.push(Opcode::Null { dst: j_hr });
    let idx_j_trap3 = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: j_hr, src: runner_iface_reg });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let idx_j_cast3ok = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_cast3fail = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: j_hr });
    let idx_j_cast3join = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[idx_j_trap3] { *offset = idx_j_cast3fail as i32 - idx_j_trap3 as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_cast3ok] { *offset = idx_j_cast3join as i32 - idx_j_cast3ok as i32 - 1; }
    let idx_j_nohr = ops.len();
    ops.push(Opcode::JNull { reg: j_hr, offset: 0 });                   // not a compiled runner -> the message
    ops.push(Opcode::Field { dst: j_hs, obj: j_hr, field: RefField(haxe_runner_script_field) });
    let idx_j_nohs = ops.len();
    ops.push(Opcode::JNull { reg: j_hs, offset: 0 });
    // one already made for this entity (the same object, in the same slot) is the one to use
    let mut idx_j_reuse_jumps: Vec<usize> = Vec::new();
    for k in 0..5usize {
        ops.push(Opcode::Int { dst: rr(16), ptr: RefInt([zero_idx, one_idx, two_idx, three_idx, four_idx][k]) });
        let not_k = ops.len();
        ops.push(Opcode::JNotEq { a: j_slot, b: rr(16), offset: 0 });
        ops.push(Opcode::GetGlobal { dst: j_cached, global: RefGlobal(g_made_interp[k]) });
        let no_cache = ops.len();
        ops.push(Opcode::JNull { reg: j_cached, offset: 0 });
        ops.push(Opcode::GetGlobal { dst: rr(28), global: RefGlobal(g_made_entity[k]) });
        let other_entity = ops.len();
        ops.push(Opcode::JNotEq { a: rr(28), b: j_entdyn, offset: 0 });
        ops.push(Opcode::Mov { dst: e_interp, src: j_cached });
        let reuse = ops.len();
        ops.push(Opcode::JAlways { offset: 0 });                        // -> run, on the kept interpreter
        idx_j_reuse_jumps.push(reuse);
        let after_k = ops.len();
        for jj in [not_k, other_entity] {
            if let Opcode::JNotEq { offset, .. } = &mut ops[jj] { *offset = after_k as i32 - jj as i32 - 1; }
        }
        if let Opcode::JNull { offset, .. } = &mut ops[no_cache] { *offset = after_k as i32 - no_cache as i32 - 1; }
    }
    ops.push(Opcode::New { dst: e_interp });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_interp_ctor), arg0: e_interp });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(apiscript_apply_globals), arg0: e_interp });
    // `self`: the api a scripted fighter would have, made by the engine's factory from this
    // entity; the stage gets its api the same way the console builds one for the screenshot
    let j_char = Reg(add_regs(f, &[char_entity_t]));
    let j_capi = Reg(add_regs(f, &[fm_char_api_t]));
    let j_sapi_stage = Reg(add_regs(f, &[stage_api_t]));
    let j_mapi = Reg(add_regs(f, &[fm_match_api_t]));
    ops.push(Opcode::Null { dst: rr(28) });
    ops.push(Opcode::Int { dst: rr(16), ptr: RefInt(s_idx) });
    let idx_j_self_notstage = ops.len();
    ops.push(Opcode::JNotEq { a: j_tgt, b: rr(16), offset: 0 });
    ops.push(Opcode::Field { dst: stage_reg, obj: rr(44), field: RefField(stage_field) });
    ops.push(Opcode::New { dst: j_sapi_stage });
    ops.push(Opcode::Call2 { dst: r_ret, fun: RefFun(stage_api_ctor), arg0: j_sapi_stage, arg1: stage_reg });
    ops.push(Opcode::Mov { dst: rr(28), src: j_sapi_stage });
    let idx_j_self_done = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_self_char = ops.len();
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_j_self_notstage] { *offset = idx_j_self_char as i32 - idx_j_self_notstage as i32 - 1; }
    ops.push(Opcode::Null { dst: j_char });
    let tr_c = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: j_char, src: borrow_entity_reg });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let ok_c = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let fail_c = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: j_char });
    let join_c = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[tr_c] { *offset = fail_c as i32 - tr_c as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[ok_c] { *offset = join_c as i32 - ok_c as i32 - 1; }
    let idx_j_nochar = ops.len();
    ops.push(Opcode::JNull { reg: j_char, offset: 0 });
    ops.push(Opcode::Call1 { dst: j_capi, fun: RefFun(factory_char_api), arg0: j_char });
    ops.push(Opcode::Mov { dst: rr(28), src: j_capi });
    let idx_j_bindself = ops.len();
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_self_done] { *offset = idx_j_bindself as i32 - idx_j_self_done as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_j_nochar] { *offset = idx_j_bindself as i32 - idx_j_nochar as i32 - 1; }
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(j_self_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    // `match`: the same, from the current match
    ops.push(Opcode::Call1 { dst: j_mapi, fun: RefFun(factory_match_api), arg0: rr(44) });
    ops.push(Opcode::Mov { dst: rr(28), src: j_mapi });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(j_match_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    // `script`: the compiled script object itself (its state is named fields), which the
    // runner's script slot holds one level down, in the wrapper's Common slot
    let j_inner = Reg(add_regs(f, &[haxe_script_t]));
    ops.push(Opcode::Field { dst: rr(28), obj: j_hs, field: RefField(common_fi) });
    ops.push(Opcode::Null { dst: j_inner });
    let tr_in = ops.len();
    ops.push(Opcode::Trap { exc: rr(29), offset: 0 });
    ops.push(Opcode::SafeCast { dst: j_inner, src: rr(28) });
    ops.push(Opcode::EndTrap { exc: rr(29) });
    let ok_in = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let fail_in = ops.len();
    ops.push(Opcode::EndTrap { exc: rr(29) });
    ops.push(Opcode::Null { dst: j_inner });
    let join_in = ops.len();
    if let Opcode::Trap { offset, .. } = &mut ops[tr_in] { *offset = fail_in as i32 - tr_in as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[ok_in] { *offset = join_in as i32 - ok_in as i32 - 1; }
    let idx_j_noinner = ops.len();
    ops.push(Opcode::JNotNull { reg: j_inner, offset: 0 });
    ops.push(Opcode::Mov { dst: j_inner, src: j_hs });               // no inner object: the wrapper itself
    let idx_j_haveinner = ops.len();
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_j_noinner] { *offset = idx_j_haveinner as i32 - idx_j_noinner as i32 - 1; }
    ops.push(Opcode::Mov { dst: rr(28), src: j_inner });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(j_script_g) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    for (k, (_, fi, ty)) in script_bindings.iter().enumerate() {
        ops.push(Opcode::Field { dst: j_fregs[k], obj: j_hs, field: RefField(*fi) });
        let _ = ty;
        ops.push(Opcode::Mov { dst: rr(28), src: j_fregs[k] });
        ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(j_bind_names[k]) });
        ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(hs_setvar), arg0: e_interp, arg1: rr(14), arg2: rr(28) });
    }
    for k in 0..5usize {
        ops.push(Opcode::Int { dst: rr(16), ptr: RefInt([zero_idx, one_idx, two_idx, three_idx, four_idx][k]) });
        let not_k = ops.len();
        ops.push(Opcode::JNotEq { a: j_slot, b: rr(16), offset: 0 });
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_made_interp[k]), src: e_interp });
        ops.push(Opcode::SetGlobal { global: RefGlobal(g_made_entity[k]), src: j_entdyn });
        let after_k = ops.len();
        if let Opcode::JNotEq { offset, .. } = &mut ops[not_k] { *offset = after_k as i32 - not_k as i32 - 1; }
    }
    let idx_j_built = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> run
    let idx_j_nointerp = ops.len();
    for jj in [idx_j_nohr, idx_j_nohs] {
        if let Opcode::JNull { offset, .. } = &mut ops[jj] { *offset = idx_j_nointerp as i32 - jj as i32 - 1; }
    }
    ops.push(Opcode::GetGlobal { dst: rr(53), global: RefGlobal(j_noint_g) });
    let idx_j_jwrite0 = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });                            // -> write
    let idx_j_run = ops.len();
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_built] { *offset = idx_j_run as i32 - idx_j_built as i32 - 1; }
    for jmp in &idx_j_reuse_jumps {
        if let Opcode::JAlways { offset, .. } = &mut ops[*jmp] { *offset = idx_j_run as i32 - *jmp as i32 - 1; }
    }
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_j_jrun] { *offset = idx_j_run as i32 - idx_j_jrun as i32 - 1; }
    let idx_j_evtrap = ops.len();
    ops.push(Opcode::Trap { exc: e_result, offset: 0 });
    ops.push(Opcode::New { dst: e_parser });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_parser_ctor), arg0: e_parser });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: e_expr, fun: RefFun(hs_parse), arg0: e_parser, arg1: rr(55), arg2: rr(15) });
    let idx_j_evnn = ops.len();
    ops.push(Opcode::JNotNull { reg: e_expr, offset: 0 });
    ops.push(Opcode::Null { dst: e_result });
    let idx_j_evskip = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_evrun = ops.len();
    ops.push(Opcode::Int { dst: rr(39), ptr: RefInt(zero_idx) });
    ops.push(Opcode::SetField { obj: e_interp, field: RefField(hs_depth_f), src: rr(39) });   // .depth = 0
    ops.push(Opcode::New { dst: rr(33) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(hs_arr_ctor), arg0: rr(33) });
    ops.push(Opcode::SetField { obj: e_interp, field: RefField(hs_declared_f), src: rr(33) });   // .declared = new
    ops.push(Opcode::Call2 { dst: e_result, fun: RefFun(hs_expr_return), arg0: e_interp, arg1: e_expr });
    let idx_j_evafter = ops.len();
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(std_string), arg0: e_result });
    ops.push(Opcode::EndTrap { exc: e_result });
    let idx_j_evdone = ops.len();
    ops.push(Opcode::JAlways { offset: 0 });
    let idx_j_evcatch = ops.len();
    ops.push(Opcode::EndTrap { exc: e_result });
    ops.push(Opcode::Call1 { dst: rr(53), fun: RefFun(std_string), arg0: e_result });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(err_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(53), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(err_log_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(56), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(tilde_log), arg0: rr(56), arg1: rr(15), arg2: rr(15) });
    let idx_j_write = ops.len();
    if let Opcode::JNotNull { offset, .. } = &mut ops[idx_j_evnn] { *offset = idx_j_evrun as i32 - idx_j_evnn as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_evskip] { *offset = idx_j_evafter as i32 - idx_j_evskip as i32 - 1; }
    if let Opcode::Trap { offset, .. } = &mut ops[idx_j_evtrap] { *offset = idx_j_evcatch as i32 - idx_j_evtrap as i32; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_evdone] { *offset = idx_j_write as i32 - idx_j_evdone as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_jwrite0] { *offset = idx_j_write as i32 - idx_j_jwrite0 as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_j_jwrite1] { *offset = idx_j_write as i32 - idx_j_jwrite1 as i32 - 1; }
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_prefix_g) });
    ops.push(Opcode::Call2 { dst: rr(53), fun: RefFun(str_add), arg0: rr(14), arg1: rr(53) });
    ops.push(Opcode::GetGlobal { dst: rr(14), global: RefGlobal(eval_nl_g) });
    ops.push(Opcode::Call2 { dst: rr(53), fun: RefFun(str_add), arg0: rr(53), arg1: rr(14) });
    ops.push(Opcode::Field { dst: r_out, obj: r_sock2, field: RefField(out_field) });
    ops.push(Opcode::Null { dst: rr(15) });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: rr(53), arg2: rr(15) });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let idx_j_after = ops.len(); // = L_ORIG (n)
    if let Opcode::JNotEq  { offset, .. } = &mut ops[idx_jne_u]  { *offset = idx_u_after as i32 - idx_jne_u as i32 - 1; }
    if let Opcode::JNotEq  { offset, .. } = &mut ops[idx_jne_j]  { *offset = idx_j_after as i32 - idx_jne_j as i32 - 1; }
    if let Opcode::JSLt    { offset, .. } = &mut ops[idx_u_jneg] { *offset = idx_u_done as i32 - idx_u_jneg as i32 - 1; }
    if let Opcode::JEq     { offset, .. } = &mut ops[idx_u_jnl]  { *offset = idx_u_done as i32 - idx_u_jnl as i32 - 1; }
    if let Opcode::JSLt    { offset, .. } = &mut ops[idx_u_jlt0] { *offset = idx_u_loop as i32 - idx_u_jlt0 as i32 - 1; }
    if let Opcode::JSGt    { offset, .. } = &mut ops[idx_u_jgt9] { *offset = idx_u_loop as i32 - idx_u_jgt9 as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_u_jback]{ *offset = idx_u_loop as i32 - idx_u_jback as i32 - 1; }
    let _ = idx_u_check;
    if let Opcode::JSLt    { offset, .. } = &mut ops[idx_i_jneg] { *offset = idx_i_done as i32 - idx_i_jneg as i32 - 1; }
    if let Opcode::JEq     { offset, .. } = &mut ops[idx_i_jnl]  { *offset = idx_i_done as i32 - idx_i_jnl as i32 - 1; }
    if let Opcode::JSLt    { offset, .. } = &mut ops[idx_i_jlt0] { *offset = idx_i_loop as i32 - idx_i_jlt0 as i32 - 1; }
    if let Opcode::JSGt    { offset, .. } = &mut ops[idx_i_jgt9] { *offset = idx_i_loop as i32 - idx_i_jgt9 as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_i_jback]{ *offset = idx_i_loop as i32 - idx_i_jback as i32 - 1; }

    // L_ORIG = first original op after the prepended block (index n).
    let n = ops.len() as i32;
    if let Opcode::JTrue { offset, .. } = &mut ops[1] { *offset = idx_recv as i32 - 2; }
    if let Opcode::JFalse { offset, .. } = &mut ops[idx_jready] { *offset = n - idx_jready as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_jnull] { *offset = n - idx_jnull as i32 - 1; }
    if let Opcode::JSLt { offset, .. } = &mut ops[idx_jslt] { *offset = n - idx_jslt as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_e_jdone] { *offset = n - idx_e_jdone as i32 - 1; } // 'e' eval done -> L_ORIG
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_p] { *offset = idx_c_check as i32 - idx_jne_p as i32 - 1; }
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_c] { *offset = idx_s_check as i32 - idx_jne_c as i32 - 1; }
    // 's' falls through to the 'q' check; route 'not s' there too; 'q' routes to 'k'; 'k' to L_ORIG.
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_s] { *offset = idx_q_check as i32 - idx_jne_s as i32 - 1; }
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_q] { *offset = idx_k_check as i32 - idx_jne_q as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_q_jnull] { *offset = idx_q_nomatch as i32 - idx_q_jnull as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_q_jdone] { *offset = n - idx_q_jdone as i32 - 1; }
    // _matches diagnostic branch wiring: null/empty -> truly-none; non-empty path
    // falls through then JAlways -> L_ORIG.
    if let Opcode::JNull { offset, .. } = &mut ops[idx_q_jm_null] { *offset = idx_q_truly_none as i32 - idx_q_jm_null as i32 - 1; }
    if let Opcode::JSLte { offset, .. } = &mut ops[idx_q_jm_empty] { *offset = idx_q_truly_none as i32 - idx_q_jm_empty as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_q_jm_done] { *offset = n - idx_q_jm_done as i32 - 1; }
    // k-command jumps ('k' no-match now routes to the 'l' check, not L_ORIG)
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_k] { *offset = idx_y_check as i32 - idx_jne_k as i32 - 1; }
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_w] { *offset = idx_l_check as i32 - idx_jne_w as i32 - 1; }
    // l-command jumps ('l' no-match -> m-check; getPXFResource null -> L:FAIL; done -> m-check)
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_l] { *offset = idx_m_check as i32 - idx_jne_l as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_l_jfail] { *offset = idx_l_fail as i32 - idx_l_jfail as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_l_cmap_jnull] { *offset = idx_l_cmap_null as i32 - idx_l_cmap_jnull as i32 - 1; }
    if let Opcode::JFalse { offset, .. } = &mut ops[idx_l_probe1_jfalse] { *offset = idx_l_probe2 as i32 - idx_l_probe1_jfalse as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_l_probe1_jdone] { *offset = idx_l_cmap_done as i32 - idx_l_probe1_jdone as i32 - 1; }
    if let Opcode::JFalse { offset, .. } = &mut ops[idx_l_probe2_jfalse] { *offset = idx_l_probe_unknown as i32 - idx_l_probe2_jfalse as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_l_probe2_jdone] { *offset = idx_l_cmap_done as i32 - idx_l_probe2_jdone as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_l_probe_unknown_jdone] { *offset = idx_l_cmap_done as i32 - idx_l_probe_unknown_jdone as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_l_spr_jnull] { *offset = idx_l_spr_null as i32 - idx_l_spr_jnull as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_l_spr_jdone] { *offset = idx_l_spr_done as i32 - idx_l_spr_jdone as i32 - 1; }
    // entity-build loop jumps (idx>=len -> done; tail -> loop)
    if let Opcode::JSGte { offset, .. } = &mut ops[idx_l_bld_jge] { *offset = idx_l_bld_done as i32 - idx_l_bld_jge as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_l_bld_jback] { *offset = idx_l_bld_loop as i32 - idx_l_bld_jback as i32 - 1; }
    // bare sprite re-cache guards (null entityMap / missing entity -> skip)
    if let Opcode::JNull { offset, .. } = &mut ops[idx_l_emap_jnull] { *offset = idx_l_skip_recache as i32 - idx_l_emap_jnull as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_l_ent_jnull] { *offset = idx_l_skip_recache as i32 - idx_l_ent_jnull as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_l_jdone] { *offset = idx_m_check as i32 - idx_l_jdone as i32 - 1; }
    // k diagnostic (directoriesToLoad) jumps
    if let Opcode::JNull { offset, .. } = &mut ops[idx_k_dirs_null] { *offset = idx_k_after_dirs as i32 - idx_k_dirs_null as i32 - 1; }
    if let Opcode::JSLte { offset, .. } = &mut ops[idx_k_dirs_jle] { *offset = idx_k_dirs_zero as i32 - idx_k_dirs_jle as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_k_dirs_jdone] { *offset = idx_k_dirs_done as i32 - idx_k_dirs_jdone as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_k_jnull_pool] { *offset = idx_k_done as i32 - idx_k_jnull_pool as i32 - 1; }
    if let Opcode::JSGte { offset, .. } = &mut ops[idx_k_jge] { *offset = idx_k_done as i32 - idx_k_jge as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_k_jnull_elem] { *offset = idx_k_loop as i32 - idx_k_jnull_elem as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_k_jnull_fqid] { *offset = idx_k_loop as i32 - idx_k_jnull_fqid as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_k_jback] { *offset = idx_k_loop as i32 - idx_k_jback as i32 - 1; }
    // m-command outer jump only ('m' no-match -> t-check). The handler body is now a
    // self-contained Asm block whose internal branches are resolved by Asm::finish(),
    // so there are no m_* external fixups to patch here anymore.
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_m] { *offset = idx_t_check as i32 - idx_jne_m as i32 - 1; }
    // t-command jumps ('t' no-match -> L_ORIG; failures -> T:NOMATCH; success -> L_ORIG)
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_t] { *offset = idx_v_check as i32 - idx_jne_t as i32 - 1; }
    // 'v' (physics) -> 'a' (animation) -> L_ORIG. Both bodies are self-contained Asm blocks.
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_v] { *offset = idx_a_check as i32 - idx_jne_v as i32 - 1; }
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_a] { *offset = idx_f_check as i32 - idx_jne_a as i32 - 1; }
    // 'f' (frame-step) -> 'g' (resume) -> L_ORIG. Self-contained Asm blocks.
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_f] { *offset = idx_g_check as i32 - idx_jne_f as i32 - 1; }
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_g] { *offset = idx_n_check as i32 - idx_jne_g as i32 - 1; } // g no-match -> 'n' check
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_n] { *offset = idx_e_check as i32 - idx_jne_n as i32 - 1; } // n no-match -> 'e' check
    if let Opcode::JNotEq { offset, .. } = &mut ops[idx_jne_e] { *offset = idx_i_check as i32 - idx_jne_e as i32 - 1; } // 'e' no-match -> 'i' check
    if let Opcode::JNull { offset, .. } = &mut ops[idx_t_jnomatch] { *offset = idx_t_nomatch as i32 - idx_t_jnomatch as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_t_jnochars] { *offset = idx_t_nomatch as i32 - idx_t_jnochars as i32 - 1; }
    if let Opcode::JSLte { offset, .. } = &mut ops[idx_t_jempty] { *offset = idx_t_nomatch as i32 - idx_t_jempty as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_t_jnull_elem] { *offset = idx_t_nomatch as i32 - idx_t_jnull_elem as i32 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[idx_t_jnull_name] { *offset = idx_t_nomatch as i32 - idx_t_jnull_name as i32 - 1; }
    if let Opcode::JAlways { offset, .. } = &mut ops[idx_t_jdone] { *offset = n - idx_t_jdone as i32 - 1; }
    // ---- the step multiplier, AT L_ORIG so every path through the dispatch reaches it: up to
    // seven extra runs of the engine's own per-frame update, each behind its own forward test of
    // g_turbo (unrolled: an injected counted loop is the shape that has corrupted its counter
    // here before). The tick's own run follows as the original body. ----
    let tb = add_regs(f, &[ty::int(), ty::int(), ty::void()]);
    let (t_cur, t_k, t_void) = (Reg(tb), Reg(tb + 1), Reg(tb + 2));
    let mut turbo_jumps: Vec<usize> = Vec::new();
    for k_idx in turbo_k_idx {
        ops.push(Opcode::GetGlobal { dst: t_cur, global: RefGlobal(g_turbo) });
        ops.push(Opcode::Int { dst: t_k, ptr: RefInt(k_idx) });
        turbo_jumps.push(ops.len());
        ops.push(Opcode::JSLte { a: t_cur, b: t_k, offset: 0 });            // turbo <= k -> skip
        ops.push(Opcode::Call2 { dst: t_void, fun: RefFun(core_update_fx), arg0: Reg(0), arg1: Reg(1) });
        let after = ops.len();
        if let Opcode::JSLte { offset, .. } = &mut ops[*turbo_jumps.last().unwrap()] { *offset = after as i32 - *turbo_jumps.last().unwrap() as i32 - 1; }
    }
    insert_ops_front(f, ops);
    eprintln!("connect_edit: injected {n} ops into update@{update_fx} (console+startMatch dispatch); port={port}");

    // ---- input-override epilogue: apply g_inject_held to live controls each frame ----
    // The 'i' command sets g_inject_held; this makes Character.updateGameInput consume it
    // (held |= mask, pressed |= rising-edge) right where the engine feeds m_heldControls /
    // m_pressedControls — the SAME objects the InputResolver reads to trigger moves.
    inject_input_override(code, g_inject_held)?;

    // ---- getPXFSpriteEntity self-heal (RELIABLE SPAWN) ------------------------
    // RE proof: there is NO cache reset/removal — the buried-VFX null is a populate-
    // vs-consume RACE (the async per-resource PXF preload caches the sprite key only
    // when sandbag's resource finishes loading; onMatchReady's ctor sometimes wins).
    // Our headless load reliably caches "private::sandbag.sandbag" (NSPR:1, never
    // removed). So: rewrite getPXFSpriteEntity@18289 to, on ANY cache miss, fall back
    // to that always-present entry — converting the race into a guaranteed hit for
    // sandbag's sprite. Reuses the function's own regs (0=key,1=val,2=map,3=RM,4=ret);
    // the original body becomes unreachable (we always Ret).
    {
        let mut a = Asm::new(0); // reuses the fn's own regs (0-4); allocates none
        let l_ret = a.label();
        a.op(Opcode::GetGlobal { dst: Reg(3), global: RefGlobal(rm_g) });
        a.op(Opcode::Field { dst: Reg(2), obj: Reg(3), field: RefField(spritecache_field) });
        a.op(Opcode::Call2 { dst: Reg(1), fun: RefFun(sm_get), arg0: Reg(2), arg1: Reg(0) });
        a.jnotnull(Reg(1), l_ret);                       // hit -> return it
        // miss: fall back to the loaded char's key (generic — set by the load; null if none)
        a.op(Opcode::GetGlobal { dst: Reg(0), global: RefGlobal(g_loaded_spritekey) });
        a.jnull(Reg(0), l_ret);                          // no loaded char -> return null (orig behavior)
        a.op(Opcode::Call2 { dst: Reg(1), fun: RefFun(sm_get), arg0: Reg(2), arg1: Reg(0) });
        a.place(l_ret);
        a.op(Opcode::UnsafeCast { dst: Reg(4), src: Reg(1) });
        a.op(Opcode::Ret { ret: Reg(4) });
        let (a_ops, a_regs) = a.finish();
        let gfi = function_index_by_findex(code, get_sprite_entity)
            .ok_or_else(|| anyhow::anyhow!("getPXFSpriteEntity@{get_sprite_entity} not found"))?;
        add_regs(&mut code.functions[gfi], &a_regs);
        insert_ops_front(&mut code.functions[gfi], a_ops);
        eprintln!("connect_edit: getPXFSpriteEntity@{get_sprite_entity} self-heal (miss -> private::sandbag.sandbag)");
    }

    // FAST BOOT / SKIP TITLE+MENU: no-op launchScreen@17771 (the LAST boot load-step).
    // It is the ONLY creator of the Title scene (showMenuById("Title")) AND the caller
    // of UgcUtil.loadUgc (the slow "load ALL custom content" scan). Replacing its body
    // with an immediate void Ret suppresses BOTH — no Title/MainMenu is ever built, and
    // no custom content is bulk-loaded. The match-ready signal (READY + g_ready) is now
    // emitted from the connect block on the first update() after CoreEngine.preLoad
    // (which created the game/menu containers + MatchController + set updateLoopReady),
    // so `s` dispatches without ever reaching a menu. startMatch reuses the existing
    // gameContainer (created in configLoaded, before preLoad).
    // Resolve the boot fns by name (pinned findices drift every recompile). NOTE:
    // launchScreen is a STATIC method, so its parent is the `$`-companion type
    // `fraymakers.$Main`, not the instance type `fraymakers.Main`. onLoaded is an
    // instance method on `fraymakers.Main`.
    let launchscreen_fx = require_fn(code, "launchScreen", Some("fraymakers.$Main"))?;
    let onloaded_fx = require_fn(code, "onLoaded", Some("fraymakers.Main"))?;
    // Guard: confirm we resolved the RIGHT launchScreen by checking it actually
    // calls UgcUtil::loadUgc (its defining behaviour — "show Title + bulk-load UGC").
    // A rename/refactor that moved that logic elsewhere fails loudly here.
    let loadugc_fx = require_fn(code, "loadUgc", Some("fraymakers.util.$UgcUtil"))?;
    {
        let lf = function_index_by_findex(code, launchscreen_fx)
            .ok_or_else(|| anyhow::anyhow!("launchScreen fn not found"))?;
        let calls_loadugc = code.functions[lf].ops.iter().any(|op| matches!(op,
            Opcode::Call0 { fun, .. } | Opcode::Call1 { fun, .. } if fun.0 == loadugc_fx));
        if !calls_loadugc {
            anyhow::bail!("launchScreen@{launchscreen_fx} does not call UgcUtil::loadUgc — \
                           engine boot flow changed; re-verify the fast-boot no-op target");
        }
    }
    eprintln!("boot fns (by name): launchScreen={launchscreen_fx} onLoaded={onloaded_fx}");
    // The fast boot stays fast for EVERY character. Only the part that cannot survive a base-roster
    // fighter stands down: the required-load filter, which drops public::/custom:: content, and a
    // base fighter IS that content. Skipping the title and hooking READY early cost nothing either
    // way, so they stay on.
    if headless {
        let lfi = function_index_by_findex(code, launchscreen_fx)
            .ok_or_else(|| anyhow::anyhow!("launchScreen fn not found"))?;
        let lf = &mut code.functions[lfi];
        let vreg = add_regs(lf, &[ty::void()]); // void-typed scratch reg for the early Ret
        insert_ops_front(lf, vec![Opcode::Ret { ret: Reg(vreg) }]);
        eprintln!("connect_edit: [headless] no-op'd launchScreen (skip Title + loadUgc)");
    }
    // Signal READY + set g_ready. The hook point differs by mode so the harness's
    // "wait for READY, then send commands" handshake fires at the right moment:
    //   - headless: Main.onLoaded@17746 (onComplete of the second boot-load; the Title is
    //     no-op'd, so this is the earliest point all match content exists). `s` then
    //     dispatches straight into a match with no menu ever shown — the fast-boot flow.
    //   - non-headless: the END of launchScreen@17771 — i.e. AFTER the Title has been built
    //     and shown. This guarantees a normal boot is never preempted: READY (and therefore
    //     any `s` the harness sends) only happens once the title is up. A match launches
    //     only if `s` is explicitly sent, after the title — never auto-skipped.
    let menu_ready_g = add_string_const(code, "READY\n");
    let ready_hook = if headless { onloaded_fx } else { launchscreen_fx };
    inject_ready_flag(code, ready_hook, g_ready, g_sock, out_field, write_str, flush, menu_ready_g, sock_t, out_t, str_t, enc_t)?;
    // FAST BOOT (deeper): filter the boot required-resources load to skip ALL public:: base
    // content (the ~10.6s of base-character renders we don't need for a 1-char training
    // match). Keeps global:: (hscript/vfx/vsmode) + private:: (common/fonts). The match's
    // stage/assist (also public::) are loaded on demand by the `s` handler from its args
    // (getResourceByID + fetchThreaded), so this is generic — no hardcoded resource names.
    // Headless-only: a normal boot needs the full content set for the menus/picker.
    // ...but NOT when the launch character is itself base content. the filter drops every
    // public:: resource, and a built-in fighter IS one, so it was being skipped at boot and then
    // asked for at match start: null, and the engine dies preloading. a custom character is
    // unaffected -- it lives in private:: and is loaded by its own path.
    // the ONE shortcut a base fighter cannot survive: it drops the very content the character is
    if headless {
        // A base-roster fighter no longer costs the whole filter: its own resource is spared by
        // name and every other public:: one is still skipped, so a built-in character boots at
        // the same speed a custom one does.
        let keep: Vec<String> = roster.iter().filter(|c| !is_custom(c)).map(|c| format!("public::{c}")).collect();
        inject_required_filter(code, &keep)?;
        for k in &keep {
            eprintln!("connect_edit: base-roster character, sparing {k} from the required-resource filter");
        }
    }
    // Animation/state telemetry: hook Character.toState's exit so each completed state
    // transition emits "ANIM:<state>" over the harness socket (event-driven — fires exactly
    // on a change, no per-frame polling). Pinpoints which move was active at a crash.
    inject_anim_telemetry(code, to_state, g_sock, out_field, write_str, flush,
        get_state_name, str_add, anim_prefix_g, nl_g, sock_t, out_t, str_t, enc_t)?;
    // PER-FRAME telemetry, the mirror of the SSF2 recorder. `ANIM:` above fires on a state
    // CHANGE, which can't answer "how many frames did that move actually take" — the
    // question the SSF2/Fraymakers timing comparison is built on. This emits
    // "FRAME:<state>" every frame for the driven player, exactly as SSF2's injected
    // ENTER_FRAME handler pushes FRAME: over its link socket, so both engines report the
    // same quantity by the same mechanism and the host run-length-encodes either one.
    inject_frame_telemetry(code, g_sock, out_field, write_str, flush,
        get_state_name, str_add, frame_prefix_g, nl_g, sock_t, out_t, str_t, enc_t,
        char_anim_f, anim_name_f, anim_t, bar_g, entity_getx, entity_gety, anim_cur_f, std_string)?;
    // Engine-side script-error surfacing. The engine runs every character/assist/mode/stage
    // script through ApiScript.interpretScript, which builds a rich error (Std.string + line
    // via posInfos + origin) and calls Tildebugger.error — but ONLY when ApiUtilities.
    // loggingEnabled is true, which it isn't in normal play, so trapped script errors are
    // swallowed silently (char loads, hitboxes don't arm). We force that gate on so the
    // engine's own error path fires in the in-game console. ON by default; the GUI checkbox
    // (or PEPTIDE_ENGINE_LOGGING=0) opts out. Non-fatal: a symbol drift just skips the feature.
    if std::env::var("PEPTIDE_ENGINE_LOGGING").map(|v| v != "0").unwrap_or(true) {
        if let Err(e) = inject_offline_client(code) {
            eprintln!("inject_offline_client: skipped ({e}); the engine will need its storefront");
        }
        if let Err(e) = inject_logging_override(code) {
            eprintln!("inject_logging_override: skipped ({e})");
        }
        // Un-gate the in-game Tildebugger console so errors actually render on screen
        // (production builds drop non-"important" logs).
        if let Err(e) = inject_console_display_override(code) {
            eprintln!("inject_console_display_override: skipped ({e})");
        }
        // A long log that grows every frame is laid out every few frames, not once a line.
        if let Err(e) = inject_console_batched_layout(code) {
            eprintln!("inject_console_batched_layout: skipped ({e})");
        }
        // The socket leg: prepend to the Tildebugger.error chokepoint so every script error
        // (frame scripts, per-frame fns, lifecycle runners, one-shot eval) hits the TCP stream.
        if let Err(e) = inject_error_socket_mirror(
            code, g_sock, out_field, write_str, flush, str_add, nl_g, sock_t, out_t, str_t, enc_t,
        ) {
            eprintln!("inject_error_socket_mirror: skipped ({e})");
        }
        // The same leg for what a script SAYS, not just what goes wrong with it: a converted
        // script's own logging was reaching the in-game console and nothing else.
        if let Err(e) = inject_log_socket_mirror(
            code, g_sock, out_field, write_str, flush, str_add, nl_g, sock_t, out_t, str_t, enc_t,
        ) {
            eprintln!("inject_log_socket_mirror: skipped ({e})");
        }
        // A content mistake that ENDS THE MATCH is the worst kind to debug, so the guard turns
        // one into a reported, survivable one. See `inject_animation_guard`.
        if let Err(e) = inject_animation_guard(
            code, g_sock, out_field, write_str, flush, str_add, nl_g, sock_t, out_t, str_t, enc_t,
        ) {
            eprintln!("inject_animation_guard: skipped ({e})");
        }
        // "Invalid function null" names nothing; the method the script asked for by name is said instead.
        if let Err(e) = inject_named_call_error(code, str_add) {
            eprintln!("inject_named_call_error: skipped ({e})");
        }
    }
    // Smooth motion is opt-in: off, the patch is byte for byte what it was. An injection can ask
    // for its per-object half alone (injections/native_parts.rs) and do the rest in script.
    let native = |part: &str| injections::native_parts::on("fraymakers", part);
    if native(injections::native_parts::DRAW_OBJECTS_BETWEEN_TICKS) {
        if let Err(e) = inject_smooth_motion(code, g_turbo, n as usize) {
            eprintln!("inject_smooth_motion: skipped ({e})");
            left_out.push(format!("drawing between ticks does not fit this build of the game ({e})"));
        }
    }
    // an injection that is not safe online keeps the game out of matchmaking: a match it had
    // changed would fall out of step with a stranger's, who does not have it
    if native(injections::native_parts::NO_MATCHMAKING) || injections::native_parts::not_safe_online("fraymakers") {
        match inject_no_matchmaking(code) {
            Ok(()) => eprintln!("connect_edit: matchmaking is switched off (an injection is not safe online)"),
            Err(e) => {
                eprintln!("inject_no_matchmaking: skipped ({e})");
                left_out.push(format!("matchmaking could not be switched off on this build of the game ({e})"));
            }
        }
    }
    // the frame rate asked for is the frame rate the loop runs at
    if native(injections::native_parts::FPS_LIMITER_FIX) {
        match inject_fps_limiter_fix(code) {
            Ok(()) => eprintln!("connect_edit: the frame rate asked for is the one drawn"),
            Err(e) => {
                eprintln!("inject_fps_limiter_fix: skipped ({e})");
                left_out.push(format!("the fps limiter fix does not fit this build of the game ({e})"));
            }
        }
    }
    // lost inputs are asked for sooner
    if native(injections::native_parts::ROLLBACK_RESEND) {
        let (functions, ints) = (code.functions.clone(), code.ints.len());
        match inject_rollback_resend_part(code) {
            Ok((ticks, again)) => eprintln!("connect_edit: lost inputs are asked for after {ticks} ticks (again every {again})"),
            Err(e) => {
                code.functions = functions;
                code.ints.truncate(ints);
                eprintln!("inject_rollback_resend: skipped ({e})");
                left_out.push(format!("asking sooner for lost inputs does not fit this build of the game ({e})"));
            }
        }
    }
    // packets sized by what the other players say they have
    if native(injections::native_parts::ROLLBACK_ACKS) {
        let (functions, ints, strings, types) = (code.functions.clone(), code.ints.len(), code.strings.len(), code.types.clone());
        match inject_rollback_acks(code, Some(g_interp)) {
            Ok(()) => eprintln!("connect_edit: packets are sized by what the other players say they have"),
            Err(e) => {
                code.functions = functions;
                code.ints.truncate(ints);
                code.strings.truncate(strings);
                code.types = types;
                eprintln!("inject_rollback_acks: skipped ({e})");
                left_out.push(format!("acknowledged packets do not fit this build of the game ({e})"));
            }
        }
    }
    // the match keeps in step on every tick
    if native(injections::native_parts::ROLLBACK_TIME_SYNC) {
        match inject_rollback_time_sync(code) {
            Ok(()) => eprintln!("connect_edit: the match keeps in step on every tick"),
            Err(e) => {
                eprintln!("inject_rollback_time_sync: skipped ({e})");
                left_out.push(format!("keeping in step does not fit this build of the game ({e})"));
            }
        }
    }
    // sounds carry on through a rollback
    if native(injections::native_parts::ROLLBACK_AUDIO) {
        let (functions, globals) = (code.functions.clone(), code.globals.len());
        match inject_rollback_audio(code) {
            Ok(()) => eprintln!("connect_edit: sounds carry on through a rollback"),
            Err(e) => {
                code.functions = functions;
                code.globals.truncate(globals);
                eprintln!("inject_rollback_audio: skipped ({e})");
                left_out.push(format!("sounds carrying on through a rollback does not fit this build of the game ({e})"));
            }
        }
    }
    // Rollback improvements are opt-in the same way.
    if native(injections::native_parts::ROLLBACK_IMPROVEMENTS) {
        if let Err(e) = inject_rollback_improvements(code) {
            eprintln!("inject_rollback_improvements: skipped ({e})");
            left_out.push(format!("rollback improvements do not fit this build of the game ({e})"));
        }
    }
    // test aid: a line in the game's console each time lost inputs are asked for again
    if std::env::var("PEPTIDE_ROLLBACK_RESEND_LOG").is_ok_and(|v| v == "1") {
        let (functions, strings, ints, globals) = (code.functions.clone(), code.strings.len(), code.ints.len(), code.globals.len());
        let constants = code.constants.clone();
        match inject_rollback_resend_log(code) {
            Ok(()) => eprintln!("connect_edit: each ask for lost inputs is written to the console (RBRESEND)"),
            Err(e) => {
                code.functions = functions;
                code.strings.truncate(strings);
                code.ints.truncate(ints);
                code.globals.truncate(globals);
                code.constants = constants;
                eprintln!("inject_rollback_resend_log: skipped ({e})");
            }
        }
    }
    // test aid: how many ticks a removed object is kept before it is torn down
    if let Some(n) = std::env::var("PEPTIDE_DISPOSE_WINDOW").ok().and_then(|v| v.parse::<i32>().ok()) {
        match inject_dispose_window(code, n) {
            Ok(()) => eprintln!("connect_edit: a removed object is kept {n} ticks"),
            Err(e) => eprintln!("inject_dispose_window: skipped ({e})"),
        }
    }
    // test aid: the match's random numbers start over from a set seed on the given frame, so
    // two launches given the same inputs can be compared frame for frame
    if let Some(n) = std::env::var("PEPTIDE_FIXED_SEED").ok().and_then(|v| v.parse::<i32>().ok()) {
        match inject_fixed_seed(code, n) {
            Ok(()) => eprintln!("connect_edit: random numbers are reseeded on frame {n}"),
            Err(e) => eprintln!("inject_fixed_seed: skipped ({e})"),
        }
    }
    // the hook points of hooks.jsonc and the functions this launch's injections override, after
    // every patch above: a hook at a function's start fires before anything Peptide put there,
    // and an override stands in for the whole function as Peptide leaves it (`super` runs all
    // of that). only for a launch that runs an injection or asks for hooks: otherwise no
    // function of the game gains anything, and the match plays exactly as it does unpatched
    if injections::hooks_on() {
        match inject_hooks(code, g_interp) {
            Ok((n, missing)) => {
                eprintln!("connect_edit: {n} hook point(s)");
                left_out.extend(missing);
            }
            Err(e) => {
                eprintln!("inject_hooks: skipped ({e})");
                left_out.push(format!("no events on this build of the game ({e})"));
            }
        }
        match inject_overrides(code, g_interp) {
            Ok(n) => eprintln!("connect_edit: {n} override point(s)"),
            Err(e) => eprintln!("inject_overrides: skipped ({e})"),
        }
    }
    // every patch has had its turn: say what was left out, where a script's errors are said
    if !left_out.is_empty() {
        for why in &left_out {
            eprintln!("connect_edit: left out: {why}");
        }
        let said = left_out.join("; ");
        set_string_const(code, left_out_script_g, &format!(
            "__injectionError = ((__injectionError == null) ? \"\" : __injectionError + \"; \") + {said:?};"));
    }
    // every script the game loads is parsed by a parser of its own (see the function)
    if let Err(e) = inject_own_parser(code) {
        eprintln!("inject_own_parser: skipped ({e})");
    }
    // Crash diagnostics, split per the "keep logic OUT of bytecode" convention
    // (AGENT_CONTEXT.md): the ONLY thing that must be in bytecode is pulling the one fact
    // `error.log` lacks — the resource id that was null. inject_stage_diag emits that id
    // over the socket right before the (intentional) stage crash; all interpretation +
    // formatting of the enhanced log is host-side in `interpreter::interpret_crash`.
    inject_stage_diag(code, g_sock, out_field, write_str, flush, str_add, nl_g,
        sock_t, out_t, str_t, enc_t)?;
    // DIAG (multi-char launch pinpoint): mark each function in the offline launch chain so the LAST
    // marker that fires identifies where a 2-char startMatch blocks. Resolve by name (findices shift
    // per build). Remove once the hang is fixed.
    if std::env::var("PEPTIDE_LAUNCH_DIAG").is_ok() {
        let fm = "fraymakers.core.FraymakersMode";
        for (name, parent, marker) in [
            ("_offlineMatchStart", fm, "DIAG:OMS\n"),
            ("sanitizePlayerConfig", fm, "DIAG:SPC\n"),
            ("createPlayerConfig", "fraymakers.util.$FraymakersClassFactory", "DIAG:CPC\n"),
            ("sanitizePorts", fm, "DIAG:SPORTS\n"),
            ("prepTeams", fm, "DIAG:PREPTEAMS\n"),
            ("startMatch", "pxf.controllers.$MatchController", "DIAG:MCSTART\n"),
            ("spawnPlayer", "pxf.core.Match", "DIAG:SPAWN\n"),
        ] {
            if let Some(fx) = find_fn(code, name, Some(parent)) {
                inject_entry_marker(code, fx, marker, g_sock, out_field, write_str, flush,
                    sock_t, out_t, str_t, enc_t)?;
            } else {
                eprintln!("connect_edit: launch-diag could not resolve {parent}::{name}");
            }
        }
    }
    Ok(())
}

/// MINIMAL engine-side crash diagnostic (the one fact `error.log` can't give us). The
/// match-stage crash is a null check on the stage resource the match's stage setup looked
/// up. The stack trace names the setup but NOT the id, so we insert before that check: if the
/// resource is null, emit `RESDIAG: … <stageId>` to the socket, then fall through to the (intentional)
/// crash. Everything downstream — capturing + formatting the enhanced log — is host-side
/// (`interpreter::interpret_crash`, the page's RESDIAG buffer). Op indices are asserted so
/// a Fraymakers layout change fails loudly instead of corrupting control flow.
fn inject_stage_diag(
    code: &mut Bytecode,
    g_sock: usize, out_field: usize, write_str: usize, flush: usize, str_add: usize, nl_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let diag_g = add_string_const(code,
        "RESDIAG: stage failed to load — Match.setupStage got null from getPXFResource for resource id: ");
    let setupstage_fx = require_fn(code, "setupStage", Some("pxf.core.Match"))?;
    let fi = function_index_by_findex(code, setupstage_fx)
        .ok_or_else(|| anyhow::anyhow!("Match.setupStage not found"))?;
    // the lookup's function index drifts between builds: resolve it by name and assert the
    // insertion point calls that.
    let getpxf_findex = require_fn(code, "getPXFResource", Some("pxf.io.$ResourceManager"))?;
    // Verify the op layout at the insertion point before touching it.
    match code.functions[fi].ops.get(73) {
        Some(Opcode::Call1 { dst, fun, .. }) if dst.0 == 15 && fun.0 == getpxf_findex => {}
        o => anyhow::bail!("setupStage op73 not getPXFResource->r15: {o:?}"),
    }
    match code.functions[fi].ops.get(74) {
        Some(Opcode::NullCheck { reg }) if reg.0 == 15 => {}
        o => anyhow::bail!("setupStage op74 not NullCheck r15: {o:?}"),
    }
    let base = add_regs(&mut code.functions[fi], &[sock_t, out_t, str_t, str_t, enc_t, 0]);
    let (r_sock, r_out, r_msg, r_nl, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let at = 74usize;
    let mut ins = vec![
        Opcode::JNotNull { reg: Reg(15), offset: 0 },                          // 0 -> op74 (stage ok)
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },           // 1
        Opcode::JNull { reg: r_sock, offset: 0 },                             // 2 -> op74 (not connected)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },  // 3
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(diag_g) },           // 4
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: Reg(8) }, // 5  (+ stage id)
        Opcode::GetGlobal { dst: r_nl, global: RefGlobal(nl_g) },              // 6
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_nl }, // 7
        Opcode::Null { dst: r_null },                                          // 8
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 9
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 10
    ];
    let n = ins.len() as i32; // 11 — original op74 lands at index at+n
    if let Opcode::JNotNull { offset, .. } = &mut ins[0] { *offset = n - 1; }       // -> op74
    if let Opcode::JNull   { offset, .. } = &mut ins[2] { *offset = n - 3; }        // -> op74
    let f = &mut code.functions[fi];
    // op66 JAlways spans the insertion (targets op131) -> +n.
    match &mut f.ops[66] { Opcode::JAlways { offset, .. } => *offset += n,
        o => anyhow::bail!("setupStage op66 not JAlways: {o:?}") }
    for (i, op) in ins.into_iter().enumerate() { f.ops.insert(at + i, op); }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().unwrap_or((0, 0));
        for _ in 0..(n as usize) { dbg.insert(at, fill); }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_nm, pos) in assigns.iter_mut() { if *pos >= at { *pos += n as usize; } }
    }
    eprintln!("connect_edit: Match.setupStage stage-id crash diagnostic installed");
    Ok(())
}

/// DIAG: prepend a one-line socket marker to the ENTRY of `findex` (emits `<marker>` once per
/// call). Used to pinpoint where the multi-char launch chain blocks: whichever marker is the LAST
/// to fire (with no successor) is the hang site. Front insertion is jump-safe (insert_ops_front).
#[allow(clippy::too_many_arguments)]
fn inject_entry_marker(
    code: &mut Bytecode, findex: usize, marker: &str,
    g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal, Reg};
    let marker_g = add_string_const(code, marker);
    let fi = function_index_by_findex(code, findex)
        .ok_or_else(|| anyhow::anyhow!("findex {findex} not found for entry marker {marker:?}"))?;
    let base = add_regs(&mut code.functions[fi], &[sock_t, out_t, str_t, enc_t, 0]);
    let (r_sock, r_out, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4));
    let m = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },          // 0
        Opcode::JNull { reg: r_sock, offset: 5 },                             // 1 -> op7 (skip marker)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) }, // 2
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(marker_g) },         // 3
        Opcode::Null { dst: r_null },                                          // 4
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 5
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 6
    ];
    insert_ops_front(&mut code.functions[fi], m);
    eprintln!("connect_edit: entry marker {marker:?} installed on findex {findex}");
    Ok(())
}

/// Hook the exit of a character's `toState` so every COMPLETED state transition
/// emits "ANIM:<stateName>\n" to the harness socket. Inserted before the function's final
/// Ret, so it runs on the success path (state set) — guard early-returns (rejected
/// transitions) don't reach it, which is correct (no change to report). reg0 = the Character.
fn inject_anim_telemetry(
    code: &mut Bytecode, to_state: usize, g_sock: usize, out_field: usize, write_str: usize,
    flush: usize, get_state_name: usize, str_add: usize, anim_prefix_g: usize, nl_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let fidx = function_index_by_findex(code, to_state)
        .ok_or_else(|| anyhow::anyhow!("Character.toState@{to_state} not found"))?;
    let f = &mut code.functions[fidx];
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_name, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },          // 0
        Opcode::JNull { reg: r_sock, offset: 0 },                              // 1 -> skip (not connected)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) }, // 2
        Opcode::Call1 { dst: r_name, fun: RefFun(get_state_name), arg0: Reg(0) }, // 3 (reg0 = char)
        Opcode::JNull { reg: r_name, offset: 0 },                              // 4 -> skip
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(anim_prefix_g) },     // 5
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 6
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },             // 7 (reuse r_name for "\n")
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 8
        Opcode::Null { dst: r_null },                                          // 9
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 10
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },         // 11
    ];
    let skip = ops.len() as i32; // 12 — falls through to the function's Ret
    if let Opcode::JNull { offset, .. } = &mut ops[1] { *offset = skip - 1 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[4] { *offset = skip - 4 - 1; }
    insert_ops_end(f, ops);
    eprintln!("connect_edit: anim telemetry hooked into Character.toState@{to_state}");
    Ok(())
}

/// Append PER-FRAME `FRAME:<stateName>` telemetry to the character's per-frame input update.
///
/// The Fraymakers half of the timing-parity pair. SSF2 gets the same treatment from
/// `abc_inject::inject_frame_recorder` (an ENTER_FRAME handler pushing FRAME: over its
/// link socket); this is the HashLink equivalent, so both engines report frames the same
/// way and the host can run-length-encode either stream into "<anim> xN".
///
/// Why per-frame rather than reusing the `ANIM:` hook on `toState`: that one is
/// event-driven and fires on a state CHANGE, which tells you the order of moves but not how
/// long each one lasted. Frame COUNT is the whole question — the converter's timing model is
/// a 30→60fps doubling, and confirming it needs the number of frames a move actually
/// occupied in each engine.
///
/// Why not poll from the host instead: polling races the move. A short attack lasts a few
/// hundred milliseconds, the same order as the round trip between sending the input and
/// starting to watch, so the watcher can arrive after it's over — measured on SSF2, where a
/// concurrent poll saw only `stand` in a window where the engine recorded a 7-frame attack.
///
/// the input update runs on EVERY character each frame, so this is gated to one player by
/// team (the same gate `inject_input_override` uses, and the same default) — otherwise a
/// 4-player match would emit four interleaved streams.
#[allow(clippy::too_many_arguments)]
fn inject_frame_telemetry(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize,
    flush: usize, get_state_name: usize, str_add: usize, frame_prefix_g: usize, nl_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
    char_anim_f: usize, anim_name_f: usize, anim_t: usize, bar_g: usize,
    entity_getx: usize, entity_gety: usize, anim_cur_f: usize, std_string: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let upd = require_fn(code, "updateGameInput", Some("pxf.entity.Character"))?;
    let getteam = require_fn(code, "getTeam", Some("pxf.entity.Character"))?;
    let team = std::env::var("PEPTIDE_INPUT_TEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let team_c = add_int(code, team);
    let fidx = function_index_by_findex(code, upd)
        .ok_or_else(|| anyhow::anyhow!("Character.updateGameInput@{upd} not found"))?;
    let f = &mut code.functions[fidx];
    // 6 = Float, 9 = Dynamic: POSITION rides the same line as the animation, so a frame's
    // telemetry carries where the entity was as well as what it was playing. SSF2's recorder
    // already reports `<label>|<frame>|<x>|<y>`; without the same here, per-frame displacement
    // can only be measured on one engine, and the speed/scale multipliers can't be derived from
    // observation at all -- which is what pushed measurement back onto wall-clock polling.
    let base = add_regs(f, &[ty::int(), ty::int(), sock_t, out_t, str_t, str_t, enc_t, ty::void(), anim_t, str_t, ty::float(), ty::dynamic(), str_t, ty::int()]);
    let (r_team, r_zero, r_sock, r_out, r_name, r_msg, r_null, r_ret, r_anim, r_aname) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4),
         Reg(base + 5), Reg(base + 6), Reg(base + 7), Reg(base + 8), Reg(base + 9));
    let (r_f, r_dyn, r_num, r_i) = (Reg(base + 10), Reg(base + 11), Reg(base + 12), Reg(base + 13));
    let mut ops = vec![
        Opcode::Call1 { dst: r_team, fun: RefFun(getteam), arg0: Reg(0) },      // 0
        Opcode::Int { dst: r_zero, ptr: RefInt(team_c) },                       // 1
        Opcode::JEq { a: r_team, b: r_zero, offset: 1 },                        // 2 -> run
        Opcode::JAlways { offset: 0 },                                          // 3 -> end
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },           // 4
        Opcode::JNull { reg: r_sock, offset: 0 },                               // 5 -> end
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },  // 6
        // ANIMATION name first — that's the unit SSF2's frame LABEL corresponds to.
        // A Fraymakers STATE spans several animations (one SSF2 "Jab" timeline splits
        // into jab1/jab2/jab3 by internal FrameLabel; see AGENT_CONTEXT "animations" and
        // src/anim_splitter.rs), so keying frames on the state would count a whole chain
        // as one run and could never line up with SSF2's per-label counts.
        Opcode::Field { dst: r_anim, obj: Reg(0), field: RefField(char_anim_f) },// 7
        Opcode::JNull { reg: r_anim, offset: 0 },                               // 8 -> end
        Opcode::Field { dst: r_aname, obj: r_anim, field: RefField(anim_name_f) },// 9
        Opcode::JNull { reg: r_aname, offset: 0 },                              // 10 -> end
        Opcode::Call1 { dst: r_name, fun: RefFun(get_state_name), arg0: Reg(0) },// 11
        Opcode::JNull { reg: r_name, offset: 0 },                               // 12 -> end
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(frame_prefix_g) },    // 13
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_aname }, // 14
        Opcode::GetGlobal { dst: r_aname, global: RefGlobal(bar_g) },           // 15
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_aname }, // 16
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 17
        // |<x>|<y> — the same fields SSF2's recorder emits, so both streams are diffable
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(bar_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Call1 { dst: r_f, fun: RefFun(entity_getx), arg0: Reg(0) },
        Opcode::ToDyn { dst: r_dyn, src: r_f },
        Opcode::Call1 { dst: r_num, fun: RefFun(std_string), arg0: r_dyn },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_num },
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(bar_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Call1 { dst: r_f, fun: RefFun(entity_gety), arg0: Reg(0) },
        Opcode::ToDyn { dst: r_dyn, src: r_f },
        Opcode::Call1 { dst: r_num, fun: RefFun(std_string), arg0: r_dyn },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_num },
        // |<frame>: the animation frame the fighter is on, the SSF2 record's second column,
        // so a move's label jumps line up across engines and not only its run lengths
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(bar_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Field { dst: r_i, obj: r_anim, field: RefField(anim_cur_f) },
        Opcode::ToDyn { dst: r_dyn, src: r_i },
        Opcode::Call1 { dst: r_num, fun: RefFun(std_string), arg0: r_dyn },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_num },
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },             // 18
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 19
        Opcode::Null { dst: r_null },                                           // 20
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 21
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 22
    ];
    let end = ops.len() as i32;
    if let Opcode::JAlways { offset } = &mut ops[3] { *offset = end - 3 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[5] { *offset = end - 5 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[8] { *offset = end - 8 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[10] { *offset = end - 10 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[12] { *offset = end - 12 - 1; }
    insert_ops_end(f, ops);
    eprintln!("connect_edit: per-frame FRAME: telemetry hooked into Character.updateGameInput@{upd} (team {team})");
    Ok(())
}

/// Filter the boot's required-resource queue so it skips `public::` resources (base-character
/// renders, the bulk of the slow second load): a resource whose id starts with "public::" is
/// not queued. All build-specific op indices are asserted before patching so a layout change
/// fails loudly instead of silently corrupting control flow (the layout is in
/// docs/ENGINE_INTERNALS.local.md).
fn inject_required_filter(code: &mut Bytecode, keep: &[String]) -> anyhow::Result<()> {
    use hlbc::types::{RefFun, RefGlobal, RefInt};
    let getfqid = require_fn(code, "getFullyQualifiedResourceId", Some("pxf.io.AbstractResource"))?;
    let indexof = require_fn(code, "indexOf", Some("String"))?;
    // 3rd arg (startIndex: Null<Int>) type of String.indexOf
    let startidx_t = {
        let ci = function_index_by_findex(code, indexof)
            .ok_or_else(|| anyhow::anyhow!("indexOf fn missing"))?;
        code.types[code.functions[ci].t.0].get_type_fun()
            .and_then(|tf| tf.args.get(2)).map(|a| a.0)
            .ok_or_else(|| anyhow::anyhow!("indexOf startIndex arg type missing"))?
    };
    let pub_g = add_string_const(code, "public::");
    let zero_c = add_int(code, 0);
    let qrr_findex = require_fn(code, "queueRequiredResources", Some("pxf.io.$ResourceManager"))?;
    let qfi = function_index_by_findex(code, qrr_findex)
        .ok_or_else(|| anyhow::anyhow!("queueRequiredResources not found"))?;
    // scratch regs: r_str(String), r_null(startidx_t), r_idx(Int), r_zero(Int)
    let base = add_regs(&mut code.functions[qfi], &[13, startidx_t, 3, 3]);
    let (r_str, r_null, r_idx, r_zero) = (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3));
    // SKIP if the fqid starts with "public::" (jump to loop-tail). The match's stage/assist
    // are ALSO public:: but the `s` handler loads them on demand, so we can skip the
    // entire public:: namespace generically here — no
    // hardcoded resource names. The char is private:: (loaded by the self-bootstrap).
    // ONE public:: resource may be spared: the base-roster fighter the launch actually names.
    // Without this a base fighter has to give up the whole filter -- the boot then loads every
    // built-in character's renders to get the one it wants, which is the slow boot back again.
    let keep_g: Vec<usize> = keep.iter().map(|k| add_string_const(code, k)).collect();
    let mut filt = vec![
        Opcode::Call1 { dst: Reg(13), fun: RefFun(getfqid), arg0: Reg(9) },                          // 22: fqid (reg9 = loop resource)
    ];
    for (i, &kg) in keep_g.iter().enumerate() {
        // starts with a kept id -> jump PAST the rest of the kept checks and the public:: skip,
        // so it is queued as normal
        let past = (keep_g.len() - 1 - i) as i32 * 5 + 5;
        filt.extend([
            Opcode::GetGlobal { dst: r_str, global: RefGlobal(kg) },
            Opcode::Null { dst: r_null },
            Opcode::Call3 { dst: r_idx, fun: RefFun(indexof), arg0: Reg(13), arg1: r_str, arg2: r_null },
            Opcode::Int { dst: r_zero, ptr: RefInt(zero_c) },
            Opcode::JEq { a: r_idx, b: r_zero, offset: past },
        ]);
    }
    filt.extend([
        Opcode::GetGlobal { dst: r_str, global: RefGlobal(pub_g) },                                   // 23
        Opcode::Null { dst: r_null },                                                                 // 24
        Opcode::Call3 { dst: r_idx, fun: RefFun(indexof), arg0: Reg(13), arg1: r_str, arg2: r_null }, // 25
        Opcode::Int { dst: r_zero, ptr: RefInt(zero_c) },                                             // 26
        Opcode::JEq { a: r_idx, b: r_zero, offset: 99 },                                              // 27: indexOf==0 (starts public::) -> loop-tail(127)
    ]);
    let n = filt.len() as i32;
    let f = &mut code.functions[qfi];
    // Assert + adjust the three jumps that span the insertion point (op22).
    match &mut f.ops[6]   { Opcode::JSGte  { offset, .. } => *offset += n, o => anyhow::bail!("qrr op6 not JSGte: {o:?}") }
    match &mut f.ops[21]  { Opcode::JFalse { offset, .. } => *offset += n, o => anyhow::bail!("qrr op21 not JFalse: {o:?}") }
    match &mut f.ops[121] { Opcode::JAlways{ offset, .. } => *offset -= n, o => anyhow::bail!("qrr op121 not JAlways: {o:?}") }
    let at = 22usize;
    for (i, op) in filt.into_iter().enumerate() { f.ops.insert(at + i, op); }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().unwrap_or((0, 0));
        for _ in 0..(n as usize) { dbg.insert(at, fill); }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_nm, pos) in assigns.iter_mut() { if *pos >= at { *pos += n as usize; } }
    }
    eprintln!("inject_required_filter: queueRequiredResources@18234 — skip public:: in boot load");
    Ok(())
}

/// Put each block in front of the op at its index (indices of the function as it is now), and
/// move every jump so it still lands where it did: a jump to an op that gained a block lands on
/// the block, so a jump to a return runs what was put in front of that return.
fn insert_blocks(f: &mut hlbc::types::Function, mut blocks: Vec<(usize, Vec<Opcode>)>) {
    blocks.sort_by_key(|(at, _)| *at);
    let n = f.ops.len();
    // where each old index starts in the new stream (its block first), one past the end included
    let mut starts = vec![0usize; n + 1];
    let mut added = 0usize;
    let mut bi = 0;
    for (i, start) in starts.iter_mut().enumerate() {
        *start = i + added;
        while bi < blocks.len() && blocks[bi].0 == i {
            added += blocks[bi].1.len();
            bi += 1;
        }
    }
    // an old op itself sits after its block
    let own = |i: usize| -> usize {
        let before: usize = blocks.iter().filter(|(at, _)| *at <= i).map(|(_, b)| b.len()).sum();
        i + before
    };
    for (j, op) in f.ops.iter_mut().enumerate() {
        let fix = |offset: &mut i32| {
            let target = (j as i32 + 1 + *offset) as usize;
            *offset = starts[target.min(n)] as i32 - own(j) as i32 - 1;
        };
        match op {
            Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
            | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
            | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
            | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
            | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset }
            | Opcode::Trap { offset, .. } => fix(offset),
            Opcode::Switch { offsets, end, .. } => {
                for o in offsets.iter_mut() { fix(o); }
                fix(end);
            }
            _ => {}
        }
    }
    let old = std::mem::take(&mut f.ops);
    let dbg_old = f.debug_info.take();
    let mut dbg_new = dbg_old.as_ref().map(|_| Vec::new());
    let mut it = blocks.into_iter().peekable();
    for (i, op) in old.into_iter().enumerate() {
        let d = dbg_old.as_ref().and_then(|d| d.get(i).copied()).unwrap_or((0, 0));
        while it.peek().is_some_and(|(at, _)| *at == i) {
            let (_, block) = it.next().unwrap();
            if let Some(dn) = dbg_new.as_mut() { dn.extend(std::iter::repeat_n(d, block.len())); }
            f.ops.extend(block);
        }
        if let Some(dn) = dbg_new.as_mut() { dn.push(d); }
        f.ops.push(op);
    }
    f.debug_info = dbg_new;
    if let Some(assigns) = f.assigns.as_mut() {
        for (_n, pos) in assigns.iter_mut() {
            *pos = starts[(*pos).min(n)];
        }
    }
}

/// The hook points `hooks.jsonc` lists for this engine: at each, one call hands the hook's name,
/// the object and the function's first arguments to the script function `__emit`. A hook point
/// only calls it while some script listens to that hook: commands.hsx keeps the names listened
/// to in `__listening`, as `|NAME|NAME|`. With no interpreter yet, or nobody listening to this
/// hook, a hook point is a lookup, a search of that short text and a jump. A script that throws is caught
/// here, so a listener cannot take the game down with it.
fn inject_hooks(code: &mut Bytecode, g_interp: usize) -> anyhow::Result<(usize, Vec<String>)> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let rows = injections::hook_rows("fraymakers").map_err(|e| anyhow::anyhow!("{e}"))?;
    let (t_dyn, t_interp) = (ty::dynamic(), ty::interp());
    let (vars_f, vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
    let vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
    let emit_name = RefGlobal(add_string_const(code, "__emit"));
    let listening_name = RefGlobal(add_string_const(code, "__listening"));
    let index_of = require_fn(code, "indexOf", Some("String"))?;
    // indexOf's last argument, where to start, is an Int that may be null
    let maybe_int = function_index_by_findex(code, index_of)
        .and_then(|fi| code.types[code.functions[fi].t.0].get_type_fun().and_then(|tf| tf.args.get(2)).map(|a| a.0))
        .ok_or_else(|| anyhow::anyhow!("String.indexOf has no start argument"))?;
    let zero_i = add_int(code, 0);
    let mut placed = 0;
    let mut missing = Vec::new();
    for row in &rows {
        let s = |k: &str| row.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let (name, class, func, at) = (s("name"), s("in"), s("fn"), s("at"));
        let nargs = row.get("args").and_then(|v| v.as_u64()).unwrap_or(0).min(2) as usize;
        // a row that fits no function of this build is left out and said so: the others stand
        let Some((fx, fi)) = find_fn(code, func, Some(class)).and_then(|fx| function_index_by_findex(code, fx).map(|fi| (fx, fi))) else {
            eprintln!("inject_hooks: no {class}.{func} for \"{name}\"");
            missing.push(format!("the event {name} is not on this build of the game: nothing will hear it"));
            continue;
        };
        let have = fn_sig(code, fx).map(|s| s.args.len()).unwrap_or(1);
        let hook_name = RefGlobal(add_string_const(code, name));
        let hook_needle = RefGlobal(add_string_const(code, &format!("|{name}|")));
        let plain: Vec<bool> = code.functions[fi].regs.iter().take(3).map(|r| {
            use hlbc::types::Type;
            matches!(code.types[r.0], Type::UI8 | Type::UI16 | Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool)
        }).chain(std::iter::repeat(false)).take(3).collect();
        // one block per place the hook fires: the start, or every point the function returns from
        let rets: Vec<Option<(usize, Reg)>> = if at == "end" {
            code.functions[fi].ops.iter().enumerate().filter_map(|(i, op)| match op {
                Opcode::Ret { ret } => Some(Some((i, *ret))),
                _ => None,
            }).collect()
        } else {
            vec![None]
        };
        let mut blocks: Vec<(usize, Vec<Opcode>)> = Vec::new();
        for place in &rets {
            let void_ret = place.is_some_and(|(_, r)| code.functions[fi].regs[r.0 as usize].0 == ty::void());
            let ret_plain = place.is_some_and(|(_, r)| {
                use hlbc::types::Type;
                matches!(code.types[code.functions[fi].regs[r.0 as usize].0], Type::UI8 | Type::UI16 | Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool)
            });
            let ret_string = place.is_some_and(|(_, r)| code.functions[fi].regs[r.0 as usize].0 == ty::string());
            let f = &mut code.functions[fi];
            let mut a = Asm::new(f.regs.len() as u32);
            let (interp, vars, key, emit, exc, out) = (a.reg(t_interp), a.reg(vars_t), a.reg(ty::string()), a.reg(t_dyn),
                a.reg(t_dyn), a.reg(t_dyn));
            let args: Vec<Reg> = (0..3).map(|_| a.reg(t_dyn)).collect();
            let (listening, from, at, zero) = (a.reg(ty::string()), a.reg(maybe_int), a.reg(ty::int()), a.reg(ty::int()));
            let (skip, caught) = (a.label(), a.label());
            a.op(Opcode::GetGlobal { dst: interp, global: RefGlobal(g_interp) });
            a.jnull(interp, skip);
            a.op(Opcode::Field { dst: vars, obj: interp, field: RefField(vars_f) });
            a.jnull(vars, skip);
            // is anyone listening to this hook: "|NAME|" in __listening
            a.op(Opcode::GetGlobal { dst: key, global: listening_name });
            a.op(Opcode::Call2 { dst: emit, fun: RefFun(vars_get), arg0: vars, arg1: key });
            a.jnull(emit, skip);
            a.op(Opcode::SafeCast { dst: listening, src: emit });
            a.op(Opcode::GetGlobal { dst: key, global: hook_needle });
            a.op(Opcode::Null { dst: from });
            a.op(Opcode::Call3 { dst: at, fun: RefFun(index_of), arg0: listening, arg1: key, arg2: from });
            a.op(Opcode::Int { dst: zero, ptr: RefInt(zero_i) });
            a.jslt(at, zero, skip);
            a.op(Opcode::GetGlobal { dst: key, global: emit_name });
            a.op(Opcode::Call2 { dst: emit, fun: RefFun(vars_get), arg0: vars, arg1: key });
            a.jnull(emit, skip);
            a.op(Opcode::GetGlobal { dst: key, global: hook_name });
            // a string goes as it is: boxed again it would no longer equal the name a script gave
            let mut passed = vec![key];
            for (i, r) in args.iter().enumerate() {
                if i <= nargs && i < have {
                    if f.regs[i].0 == ty::string() {
                        passed.push(Reg(i as u32));
                        continue;
                    }
                    // a number or a flag is boxed; an object goes as the object it is (boxed, a
                    // script would see it as the declared class, with none of what its own adds)
                    if plain[i] {
                        a.op(Opcode::ToDyn { dst: *r, src: Reg(i as u32) });
                    } else {
                        a.op(Opcode::UnsafeCast { dst: *r, src: Reg(i as u32) });
                    }
                } else if let (true, Some((_, ret)), false) = (i == 2 || i == nargs + 1, place, void_ret) {
                    // an end hook's next place carries what the function is giving back
                    if i != nargs + 1 {
                        a.op(Opcode::Null { dst: *r });
                    } else if ret_string {
                        passed.push(*ret);
                        continue;
                    } else if ret_plain {
                        a.op(Opcode::ToDyn { dst: *r, src: *ret });
                    } else {
                        a.op(Opcode::UnsafeCast { dst: *r, src: *ret });
                    }
                } else {
                    a.op(Opcode::Null { dst: *r });
                }
                passed.push(*r);
            }
            a.trap(exc, caught);
            a.op(Opcode::CallClosure { dst: out, fun: emit, args: passed });
            a.op(Opcode::EndTrap { exc });
            a.place(caught);
            a.place(skip);
            let (ops, regs) = a.finish();
            add_regs(f, &regs);
            blocks.push((place.map(|(i, _)| i).unwrap_or(0), ops));
        }
        insert_blocks(&mut code.functions[fi], blocks);
        placed += 1;
    }
    Ok((placed, missing))
}

/// The override points this launch's injections ask for (`injections/overrides.rs`). Each
/// overridden function gets:
///
/// - a copy of itself as the game wrote it, which is what `super` runs. It is a function of its
///   own, so running it needs no flag and passes no override point.
/// - an override point at its top: the script's function is called in the game function's place,
///   handed the object, that copy bound to the object, and the arguments, and what it gives back
///   is what the game function gives back.
///
/// The script's function is looked up by name once and kept in a global of its own, with the
/// interpreter it came from, so a call costs no lookups; a new interpreter is looked up again.
/// A function that throws is caught here and the game's own code runs.
/// Give a string global made with `add_string_const` other text.
fn set_string_const(code: &mut Bytecode, global: usize, text: &str) {
    let (string, length) = (add_string(code, text), add_int(code, text.chars().count() as i32));
    if let Some(constant) = code.constants.as_mut().and_then(|all| all.iter_mut().find(|c| c.global.0 == global)) {
        constant.fields = vec![string, length];
    }
}

/// A class's static side is a type of its own, named with a `$` before the short name.
fn statics_name(class: &str) -> String {
    match class.rsplit_once('.') {
        Some((package, short)) => format!("{package}.${short}"),
        None => format!("${class}"),
    }
}

/// The type a member of type `t` gives, following one step of a wrapper's path: a member read
/// (a field, or what its getter gives back) or a function called. `None` is "something, but
/// not a class whose members can be checked from here".
fn step_type(code: &Bytecode, t: usize, step: &injections::wrappers::PathStep) -> Result<Option<usize>, String> {
    let class_of = |t: usize| code.types[t].get_type_obj().is_some().then_some(t);
    // a function of this class or one it extends
    let function = |name: &str| {
        let mut at = Some(t);
        while let Some(ti) = at {
            let class = code.types[ti].get_type_obj()?;
            if let Some(fx) = find_fn(code, name, Some(s(code, class.name))) {
                return Some(fx);
            }
            at = class.super_.map(|parent| parent.0);
        }
        None
    };
    if step.is_call {
        let fx = function(step.member).ok_or_else(|| format!("nothing called {}()", step.member))?;
        return Ok(fn_ret_type(code, fx).ok().and_then(class_of));
    }
    if let Some(field) = find_field(code, t, step.member) {
        let held = code.types[t].get_type_obj().and_then(|class| class.fields.get(field)).map(|f| f.t.0);
        return Ok(held.and_then(class_of));
    }
    let getter = function(&format!("get_{}", step.member)).ok_or_else(|| format!("no member {}", step.member))?;
    Ok(fn_ret_type(code, getter).ok().and_then(class_of))
}

/// Whether each wrapper's path is in this build of the game: its name, and why not if not.
fn wrappers_fit(code: &Bytecode) -> Vec<(&'static str, Result<(), String>)> {
    injections::wrappers::paths("fraymakers").into_iter().map(|(name, class, steps)| {
        let walked = (|| {
            let mut at = Some(find_type(code, &statics_name(class)).ok_or_else(|| format!("no class {class}"))?);
            for step in &steps {
                // past something that is not a class there is nothing more to check
                let Some(t) = at else { break };
                at = step_type(code, t, step).map_err(|why| format!("{why} on the way from {class}"))?;
            }
            Ok(())
        })();
        (name, walked)
    }).collect()
}

/// The part of `doctor` that is about injections: whether this build of the game still has a
/// place for every event, every wrapper and every native part. Nothing here stops Peptide
/// working; each line that fails is something an injection would find missing, and is what to
/// look at after a game update.
fn report_injection_fit(code: &Bytecode, game_file: &str) -> anyhow::Result<()> {
    ty::resolve(code)?;
    let line = |fits: bool, what: &str, why: &str| {
        let mark = if fits { "ok     " } else { "MISSING" };
        let reason = if why.is_empty() { String::new() } else { format!(" ({why})") };
        eprintln!("  {mark}  {what}{reason}");
    };
    eprintln!("\ninjections on this build of the game:");
    let mut missing = 0;
    for (event, fits) in events_fit(code) {
        line(fits, &format!("event {event}"), "");
        missing += usize::from(!fits);
    }
    for (name, fit) in wrappers_fit(code) {
        line(fit.is_ok(), &format!("Peptide.{name}()"), fit.as_ref().err().map(String::as_str).unwrap_or(""));
        missing += usize::from(fit.is_err());
    }
    // a native part is tried on a copy of the game read afresh, and thrown away
    type Part = fn(&mut Bytecode) -> anyhow::Result<()>;
    let objects: Part = |scratch| {
        // the patch reads a counter the rest of Peptide's patch would have made
        scratch.globals.push(hlbc::types::RefType(ty::int()));
        inject_smooth_motion(scratch, scratch.globals.len() - 1, 0)
    };
    let parts: [(&str, Part); 8] = [
        (injections::native_parts::NO_MATCHMAKING, inject_no_matchmaking),
        (injections::native_parts::ROLLBACK_AUDIO, inject_rollback_audio),
        (injections::native_parts::ROLLBACK_IMPROVEMENTS, inject_rollback_improvements),
        (injections::native_parts::ROLLBACK_RESEND, |scratch| inject_rollback_resend_part(scratch).map(|_| ())),
        (injections::native_parts::ROLLBACK_ACKS, |scratch| inject_rollback_acks(scratch, None)),
        (injections::native_parts::ROLLBACK_TIME_SYNC, inject_rollback_time_sync),
        (injections::native_parts::DRAW_OBJECTS_BETWEEN_TICKS, objects),
        (injections::native_parts::FPS_LIMITER_FIX, inject_fps_limiter_fix),
    ];
    for (name, apply) in parts {
        let mut reader = std::io::BufReader::new(std::fs::File::open(game_file)?);
        let mut scratch = Bytecode::deserialize(&mut reader).map_err(|e| anyhow::anyhow!("deserialize: {e:?}"))?;
        let fit = apply(&mut scratch);
        line(fit.is_ok(), &format!("native part {name}"), &fit.as_ref().err().map(|e| e.to_string()).unwrap_or_default());
        missing += usize::from(fit.is_err());
    }
    if missing == 0 {
        eprintln!("doctor: everything an injection can use is on this build");
    } else {
        eprintln!("doctor: {missing} thing(s) an injection can use are not on this build (see MISSING above)");
    }
    Ok(())
}

/// Whether each event of `hooks.jsonc` has its place in this build of the game.
fn events_fit(code: &Bytecode) -> Vec<(String, bool)> {
    let rows = injections::hook_rows("fraymakers").unwrap_or_default();
    rows.iter().map(|row| {
        let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or("");
        (text("name").to_string(), find_fn(code, text("fn"), Some(text("in"))).is_some())
    }).collect()
}

/// Where an override of this launch fits the game: its function, or why it has none.
fn override_place(code: &Bytecode, wanted: &injections::Override) -> Result<(usize, usize), String> {
    let (class, func) = (wanted.class.as_str(), wanted.function.as_str());
    // a copy made for an earlier override has the same name and class: the game's own is first
    let found = find_fn(code, func, Some(class)).and_then(|fx| function_index_by_findex(code, fx).map(|fi| (fx, fi)));
    let (fx, fi) = found.ok_or_else(|| format!("override: this game has no {class}.{func}"))?;
    let taken = fn_sig(code, fx).map(|sig| sig.args.len()).unwrap_or(0);
    if taken == 0 || taken > injections::MOST_ARGS + 1 {
        return Err(format!("override: {class}.{func} is not a method of at most {} arguments", injections::MOST_ARGS));
    }
    // `super` hands the game's function what the script names, so the counts have to agree
    if wanted.args.len() != taken - 1 {
        return Err(format!("override: {class}.{func} takes {} argument(s), the script names {}", taken - 1, wanted.args.len()));
    }
    Ok((fx, fi))
}

/// Why each override this launch asks for was left out, if any was.
fn override_problems(code: &Bytecode) -> Vec<String> {
    injections::overrides("fraymakers").iter().filter_map(|wanted| override_place(code, wanted).err()).collect()
}

fn inject_overrides(code: &mut Bytecode, g_interp: usize) -> anyhow::Result<usize> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefType, Type};
    let (t_dyn, t_interp) = (ty::dynamic(), ty::interp());
    let (vars_f, vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
    let vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
    let is_plain = |code: &Bytecode, t: usize| {
        matches!(code.types[t], Type::UI8 | Type::UI16 | Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool)
    };
    let mut placed = 0;
    for wanted in injections::overrides("fraymakers") {
        // one that fits no function of this build is left out and said so (override_problems)
        let Ok((fx, fi)) = override_place(code, &wanted) else { continue };
        let sig = fn_sig(code, fx)?;
        let (taken, ret_t) = (sig.args.len(), sig.ret.0);
        let arg_plain: Vec<bool> = code.functions[fi].regs.iter().take(taken).map(|r| is_plain(code, r.0)).collect();
        let ret_plain = is_plain(code, ret_t);

        // the game's own function, kept whole under a number of its own
        let own = RefFun(code.functions.len() + code.natives.len());
        let mut copy = code.functions[fi].clone();
        copy.findex = own;
        code.functions.push(copy);

        let key_name = RefGlobal(add_string_const(code, &wanted.key()));
        let new_global = |code: &mut Bytecode, t: usize| {
            code.globals.push(RefType(t));
            RefGlobal(code.globals.len() - 1)
        };
        let (g_script, g_from) = (new_global(code, t_dyn), new_global(code, t_interp));

        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (interp, from, vars, key, script) = (a.reg(t_interp), a.reg(t_interp), a.reg(vars_t), a.reg(ty::string()), a.reg(t_dyn));
        let (original, exc, out, given) = (a.reg(t_dyn), a.reg(t_dyn), a.reg(t_dyn), a.reg(ret_t));
        let handed: Vec<Reg> = (0..taken).map(|_| a.reg(t_dyn)).collect();
        let (skip, caught, look_up, have) = (a.label(), a.label(), a.label(), a.label());

        // the script's function: the one kept from last time, if the interpreter is the same one
        a.op(Opcode::GetGlobal { dst: interp, global: RefGlobal(g_interp) });
        a.jnull(interp, skip);
        a.op(Opcode::GetGlobal { dst: from, global: g_from });
        a.jnoteq(interp, from, look_up);
        a.op(Opcode::GetGlobal { dst: script, global: g_script });
        a.jnotnull(script, have);
        a.place(look_up);
        a.op(Opcode::Field { dst: vars, obj: interp, field: RefField(vars_f) });
        a.jnull(vars, skip);
        a.op(Opcode::GetGlobal { dst: key, global: key_name });
        a.op(Opcode::Call2 { dst: script, fun: RefFun(vars_get), arg0: vars, arg1: key });
        a.jnull(script, skip);
        a.op(Opcode::SetGlobal { global: g_script, src: script });
        a.op(Opcode::SetGlobal { global: g_from, src: interp });
        a.place(have);

        // the object and the arguments, as a script holds them (see inject_hooks)
        for (i, r) in handed.iter().enumerate() {
            if arg_plain[i] {
                a.op(Opcode::ToDyn { dst: *r, src: Reg(i as u32) });
            } else {
                a.op(Opcode::UnsafeCast { dst: *r, src: Reg(i as u32) });
            }
        }
        a.op(Opcode::InstanceClosure { dst: original, fun: own, obj: Reg(0) });
        let mut passed = vec![handed[0], original];
        passed.extend(handed[1..].iter().copied());
        a.trap(exc, caught);
        a.op(Opcode::CallClosure { dst: out, fun: script, args: passed });
        a.op(Opcode::EndTrap { exc });
        if ret_t != ty::void() {
            if ret_plain {
                a.op(Opcode::SafeCast { dst: given, src: out });
            } else {
                a.op(Opcode::UnsafeCast { dst: given, src: out });
            }
        }
        a.op(Opcode::Ret { ret: given });
        a.place(caught);
        a.place(skip);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_blocks(f, vec![(0, ops)]);
        placed += 1;
    }
    Ok(placed)
}

/// Append ops just before the final Ret of a function (so they run after the
/// original body). Existing forward jumps are unaffected (they target indices
/// before the inserted block); debug_info gets matching entries.
fn insert_ops_end(f: &mut hlbc::types::Function, ops: Vec<Opcode>) {
    let at = f.ops.len().saturating_sub(1); // before the trailing Ret
    let n = ops.len();
    for (i, op) in ops.into_iter().enumerate() {
        f.ops.insert(at + i, op);
    }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().or_else(|| dbg.last().copied()).unwrap_or((0, 0));
        for _ in 0..n {
            dbg.insert(at, fill);
        }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_n, pos) in assigns.iter_mut() {
            if *pos >= at {
                *pos += n;
            }
        }
    }
}

/// Switch the game's online matchmaking off: its entry in the online menu does nothing when
/// chosen, and is drawn faded so it reads as unavailable. Playing online in a lobby with people
/// you chose is as it was.
fn inject_no_matchmaking(code: &mut Bytecode) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFloat, RefFun, RefGlobal, RefInt};
    const FADED: f64 = 0.35;
    const ENTRY: &str = "quick_play";
    let button = "fraymakers.menu.IntermediaryMenuButton";
    let chosen = require_fn(code, "clickedQuickPlay", Some("fraymakers.menu.OnlineModeMenu"))?;
    // the button draws itself in these: after each, the entry is faded again
    let draws: Vec<usize> = ["drawBtnText", "makeEvents", "map_focus", "map_blur", "hoverOver", "hoverOut"].iter()
        .map(|name| require_fn(code, name, Some(button))).collect::<anyhow::Result<_>>()?;
    let (id_f, _) = field_and_type(code, button, "id")?;
    // what the button is drawn with. these are faded, not the button as a whole: the menu fades
    // the whole button in as it opens, which would undo it
    let drawn_with: Vec<(usize, usize)> = ["sprite", "borderSprite", "hoverSprite", "text"].iter()
        .map(|part| field_and_type(code, button, part)).collect::<anyhow::Result<_>>()?;
    let set_alpha = require_fn(code, "set_alpha", Some("pxf.display.DisplayObject"))?;
    let compare = find_native(code, "string_compare").ok_or_else(|| anyhow::anyhow!("native not found: string_compare"))?;
    // a string is its bytes and its length
    let string_t = ty::string();
    let string = code.types[string_t].get_type_obj().ok_or_else(|| anyhow::anyhow!("string is not a class"))?;
    let (bytes_f, length_f) = (
        string.fields.iter().position(|f| s(code, f.name) == "bytes").ok_or_else(|| anyhow::anyhow!("string has no bytes"))?,
        string.fields.iter().position(|f| s(code, f.name) == "length").ok_or_else(|| anyhow::anyhow!("string has no length"))?,
    );
    let bytes_t = string.fields[bytes_f].t.0;
    let entry = RefGlobal(add_string_const(code, ENTRY));
    let zero = RefInt(add_int(code, 0));
    let faded = {
        let at = code.floats.iter().position(|v| *v == FADED).unwrap_or_else(|| { code.floats.push(FADED); code.floats.len() - 1 });
        RefFloat(at)
    };

    // chosen: nothing happens
    {
        let ret_t = fn_ret_type(code, chosen)?;
        let fi = function_index_by_findex(code, chosen).ok_or_else(|| anyhow::anyhow!("the menu's choice has no body"))?;
        let f = &mut code.functions[fi];
        let nothing = Reg(add_regs(f, &[ret_t]));
        insert_blocks(f, vec![(0, vec![Opcode::Ret { ret: nothing }])]);
    }
    // drawn: faded, wherever the button redraws itself
    for drawn in draws {
        let fi = function_index_by_findex(code, drawn).ok_or_else(|| anyhow::anyhow!("the button has no body"))?;
        let returns: Vec<usize> = code.functions[fi].ops.iter().enumerate()
            .filter_map(|(at, op)| matches!(op, Opcode::Ret { .. }).then_some(at)).collect();
        let mut blocks = Vec::new();
        for at in returns {
            let f = &mut code.functions[fi];
            let mut a = Asm::new(f.regs.len() as u32);
            let (id, want, n, m) = (a.reg(string_t), a.reg(string_t), a.reg(ty::int()), a.reg(ty::int()));
            let (mine, theirs, same, none) = (a.reg(bytes_t), a.reg(bytes_t), a.reg(ty::int()), a.reg(ty::int()));
            let (amount, done) = (a.reg(ty::float()), a.reg(ty::float()));
            let other = a.label();
            // is this the matchmaking entry? (its id, compared length first and then byte for byte)
            a.op(Opcode::Field { dst: id, obj: Reg(0), field: RefField(id_f) });
            a.jnull(id, other);
            a.op(Opcode::GetGlobal { dst: want, global: entry });
            a.op(Opcode::Field { dst: n, obj: id, field: RefField(length_f) });
            a.op(Opcode::Field { dst: m, obj: want, field: RefField(length_f) });
            a.jnoteq(n, m, other);
            a.op(Opcode::Field { dst: mine, obj: id, field: RefField(bytes_f) });
            a.op(Opcode::Field { dst: theirs, obj: want, field: RefField(bytes_f) });
            a.op(Opcode::Call3 { dst: same, fun: RefFun(compare), arg0: mine, arg1: theirs, arg2: n });
            a.op(Opcode::Int { dst: none, ptr: zero });
            a.jnoteq(same, none, other);
            a.op(Opcode::Float { dst: amount, ptr: faded });
            for (part_f, part_t) in &drawn_with {
                let part = a.reg(*part_t);
                let absent = a.label();
                a.op(Opcode::Field { dst: part, obj: Reg(0), field: RefField(*part_f) });
                a.jnull(part, absent);
                a.op(Opcode::Call2 { dst: done, fun: RefFun(set_alpha), arg0: part, arg1: amount });
                a.place(absent);
            }
            a.place(other);
            let (ops, regs) = a.finish();
            add_regs(f, &regs);
            blocks.push((at, ops));
        }
        insert_blocks(&mut code.functions[fi], blocks);
    }
    Ok(())
}

/// The game's loop gives each frame its share of a second, sleeping off what the frame did not
/// use, and then shows it. As shipped it reads the clock for the next frame after this one is
/// shown, so the time showing takes is left out of the count and added to every frame: asked
/// for 240 a second it draws about 180. Here the clock is read before the frame is shown, so a
/// frame takes the time asked for, start to start.
///
/// Only the pace of drawing changes, and only with vsync off (with it on the loop leaves the
/// pace to the display). Ticks are counted from the clock as before.
///
/// The game ships two builds whose loops are shaped differently, and both are corrected. The
/// one Peptide runs has been measured, on macOS and on Windows; the other is corrected the same
/// way and checked by reading the patched loop, not by running it. A loop shaped like neither is left as it is,
/// and said so.
fn inject_fps_limiter_fix(code: &mut Bytecode) -> anyhow::Result<()> {
    let main_loop = require_fn(code, "mainLoop", Some("hxd.$System"))?;
    let fi = function_index_by_findex(code, main_loop).ok_or_else(|| anyhow::anyhow!("the loop has no body"))?;
    let last_frame = require_field(code, "hxd.$System", "lastFrame")?;
    // for the sleep: the time the loop owes frames for, the rate asked for, and the sleep itself
    let system_t = require_type(code, "hxd.$System")?;
    let system_g = hlbc::types::RefGlobal(find_statics_global(code, "hxd.$System").ok_or_else(|| anyhow::anyhow!("system statics not found"))?);
    let owed_f = hlbc::types::RefField(require_field(code, "hxd.$System", "timeAccumulator")?);
    let rate_f = hlbc::types::RefField(require_field(code, "hxd.$System", "desiredFrameRate")?);
    let sleep = find_fn(code, "preciseSleep", Some("pxf.util.$Util"));
    let t_f64 = ty::float();
    let float = |code: &mut Bytecode, v: f64| {
        let i = code.floats.iter().position(|x| x.to_bits() == v.to_bits()).unwrap_or_else(|| { code.floats.push(v); code.floats.len() - 1 });
        hlbc::types::RefFloat(i)
    };
    let (one, none) = (float(code, 1.0), float(code, 0.0));
    let code_floats = code.floats.clone();
    let f = &mut code.functions[fi];

    // where the loop notes the time a frame was shown: read the clock, then keep it
    let noted = f.ops.iter().rposition(|op| matches!(op, Opcode::SetField { field, .. } if field.0 == last_frame))
        .ok_or_else(|| anyhow::anyhow!("the loop never notes when a frame was shown"))?;
    let reads_clock = noted.checked_sub(2).ok_or_else(|| anyhow::anyhow!("the loop is not shaped as expected"))?;
    let Opcode::Call0 { dst: kept, fun: clock } = f.ops[reads_clock].clone() else {
        anyhow::bail!("the loop is not shaped as expected");
    };
    // where the clock is read instead, before the frame is shown. the loop comes in two shapes:
    // - one gets to the note without showing a frame, by a jump: the clock is read before that
    //   jump is decided, so both ways have a reading from before the frame is shown
    // - the other waits in a loop of its own and then always shows the frame: the clock is read
    //   as that wait ends
    let skips_showing = (0..reads_clock).find(|&j| jump_target(j, &f.ops[j]) == Some(reads_clock));
    let wait_ends = f.ops[..reads_clock].iter().rposition(|op| matches!(op, Opcode::JAlways { offset } if *offset < 0));
    let read_at = match (skips_showing, wait_ends) {
        (Some(decides), _) => decides,
        (None, Some(wait_end)) => {
            // this wait lets a frame go a little early, to make up for the time showing took.
            // with that time now counted, "a little early" becomes "not early"
            let wait_start = jump_target(wait_end, &f.ops[wait_end]).unwrap_or(0);
            if let Some(Opcode::Float { ptr, .. }) = wait_start.checked_sub(1).and_then(|before| f.ops.get_mut(before)) {
                if code_floats.get(ptr.0).is_some_and(|early| *early > 0.0 && *early < 0.01) {
                    *ptr = none;
                }
            }
            wait_end + 1
        }
        (None, None) => anyhow::bail!("this build's loop paces itself another way: left as it is"),
    };

    let before_shown = Reg(add_regs(f, &[f.regs[kept.0 as usize].0]));
    f.ops[reads_clock] = Opcode::Mov { dst: kept, src: before_shown };
    let mut blocks = vec![(read_at, vec![Opcode::Call0 { dst: before_shown, fun: clock }])];

    // The sleep between frames runs a little long every time, and as shipped nothing makes it
    // up, so each frame is late by that much. The loop already keeps count of the time it owes
    // frames for: sleep only as long as that count is short of a frame, and a sleep that ran
    // long makes the next one shorter.
    //
    // A sleep can also come back early: on Windows it is cut to whole milliseconds, and a
    // frame at 240 a second is a little over four. The loop then went round again with
    // nothing shown, a whole pass of the game for each sliver of time left, so it made 350 to
    // 450 passes a second for 240 frames. The rest of the wait is spent here instead, watching
    // the clock, and the loop makes one pass a frame. Where the sleep is exact this adds one
    // reading of the clock.
    if let Some((at, sleep_for, slept)) = sleep.and_then(|sleep_fn| {
        f.ops.iter().enumerate().find_map(|(at, op)| match op {
            Opcode::Call1 { fun, arg0, dst } if fun.0 == sleep_fn => Some((at, *arg0, *dst)),
            _ => None,
        })
    }) {
        let mut a = crate::asm::Asm::new(f.regs.len() as u32);
        let (statics, owed, rate, frame, zero) = (a.reg(system_t), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64));
        let (began, waited) = (a.reg(t_f64), a.reg(t_f64));
        let (long_enough, waiting, waited_out) = (a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: statics, global: system_g });
        a.op(Opcode::Field { dst: owed, obj: statics, field: owed_f });
        a.op(Opcode::Field { dst: rate, obj: statics, field: rate_f });
        a.op(Opcode::Float { dst: frame, ptr: one });
        a.op(Opcode::SDiv { dst: frame, a: frame, b: rate });
        a.op(Opcode::Sub { dst: sleep_for, a: frame, b: owed });
        a.op(Opcode::Float { dst: zero, ptr: none });
        a.jsgte(sleep_for, zero, long_enough);
        a.op(Opcode::Mov { dst: sleep_for, src: zero });
        a.place(long_enough);
        // the sleep itself, then the clock until the time asked for has gone by. a clock that
        // was set back while waiting ends the wait
        a.op(Opcode::Call0 { dst: began, fun: clock });
        a.op(Opcode::Call1 { dst: slept, fun: hlbc::types::RefFun(sleep.unwrap_or_default()), arg0: sleep_for });
        a.place_loop(waiting);
        a.op(Opcode::Call0 { dst: waited, fun: clock });
        a.op(Opcode::Sub { dst: waited, a: waited, b: began });
        a.jslt(waited, zero, waited_out);
        a.jslt(waited, sleep_for, waiting);
        a.place(waited_out);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        // the loop's own call is this block's now
        f.ops[at] = Opcode::Nop;
        blocks.push((at, ops));
    }
    insert_blocks(f, blocks);
    Ok(())
}

/// Where the op at `j` jumps to, if it is a jump with one place to go.
fn jump_target(j: usize, op: &Opcode) -> Option<usize> {
    let offset = match op {
        Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
        | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
        | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
        | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
        | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset } => *offset,
        _ => return None,
    };
    Some((j as i32 + 1 + offset) as usize)
}

/// Draw every object between its last two ticks, so a frame drawn between ticks shows movement.
/// This is the half of unlocked fps a script is too slow for (the game places hundreds of
/// objects a tick); the camera and the pace of drawing are script (`injections/built-in/
/// unlocked-fps`). An injection asks for it by name (`injections/native_parts.rs`).
///
/// The match is untouched: a tick writes each object's place onto the screen as it always did,
/// and the frames drawn in between move the on-screen copy only, which is put back before the
/// next tick reads anything.
///
/// What is not drawn in between: a move further than `SMOOTH_SNAP` in one tick (a respawn), an
/// object that was not placed on the tick before, and anything while `speed` is above 1.
/// Every placed object carries where it stood on its last two ticks and where it was last
/// drawn, readable from `e`, which is how a test sees it working. Peptide's own work in the
/// loop keeps its one-per-tick cadence. The engine-side detail is in
/// docs/ENGINE_INTERNALS.local.md.
fn inject_smooth_motion(code: &mut Bytecode, g_turbo: usize, dispatch_len: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{ObjField, RefField, RefFloat, RefFun, RefGlobal, RefInt, RefString, RefType};
    const SMOOTH_SNAP: f64 = 200.0;      // px in one tick, past which a move is a jump
    let (t_void, t_i32, t_f64, t_bool) = (ty::void(), ty::int(), ty::float(), ty::boolean());

    let view_t = require_type(code, "pxf.components.View")?;
    if code.types.iter().any(|t| t.get_type_obj().and_then(|o| o.super_).map(|s| s.0) == Some(view_t)) {
        anyhow::bail!("the view class has subclasses; its fields cannot be extended safely");
    }
    let (view_body_f, body_t) = field_and_type(code, "pxf.components.View", "body")?;
    let (view_root_f, root_t) = field_and_type(code, "pxf.components.View", "rootContainer")?;
    let body_x_f = require_field(code, "pxf.components.Body", "x")?;
    let body_y_f = require_field(code, "pxf.components.Body", "y")?;
    let (dobj_inner_f, inner_t) = field_and_type(code, "pxf.display.DisplayObject", "_displayObject")?;
    let dobj = Some("pxf.display.DisplayObject");
    let (set_x, set_y) = (require_fn(code, "set_x", dobj)?, require_fn(code, "set_y", dobj)?);
    let core_g = find_statics_global(code, "pxf.core.$CoreEngine")
        .ok_or_else(|| anyhow::anyhow!("core engine statics not found"))?;
    let core_t = require_type(code, "pxf.core.$CoreEngine")?;
    let (proc_f, proc_t) = field_and_type(code, "pxf.core.$CoreEngine", "process")?;
    let accu_ratio = require_fn(code, "getFixedUpdateAccuRatio", Some("dn.Process"))?;
    let view_update = require_fn(code, "update", Some("pxf.components.View"))?;
    let tick_fn = require_fn(code, "fixedUpdate", Some("pxf.core.CoreProcess"))?;
    let main_update = require_fn(code, "update", Some("fraymakers.Main"))?;

    // what each view remembers: the tick it was last placed on, the next view placed on that
    // tick, and where it stood on that tick and the one before
    let names = ["__smTick", "__smNext", "__smPx", "__smPy", "__smCx", "__smCy", "__smShownX", "__smRatio"];
    let types = [t_i32, view_t, t_f64, t_f64, t_f64, t_f64, t_f64, t_f64];
    let name_ix: Vec<usize> = names.iter().map(|n| add_string(code, n)).collect();
    let obj = code.types[view_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("view is not a class"))?;
    let base = obj.fields.len();
    for (n, t) in name_ix.iter().zip(types) {
        let f = ObjField { name: RefString(*n), t: RefType(t) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
    }
    let (f_tick, f_next, f_px, f_py, f_cx, f_cy) =
        (RefField(base), RefField(base + 1), RefField(base + 2), RefField(base + 3), RefField(base + 4), RefField(base + 5));
    // where the view was last drawn and how far between the ticks that was, kept so a probe
    // can see a place between two ticks
    let (f_shown, f_ratio) = (RefField(base + 6), RefField(base + 7));

    let global = |code: &mut Bytecode, t: usize| { code.globals.push(RefType(t)); RefGlobal(code.globals.len() - 1) };
    let g_pass = global(code, t_i32);       // main-loop passes so far
    let g_tick = global(code, t_i32);       // the pass the latest tick ran in
    let g_prev_tick = global(code, t_i32);  // the pass the tick before it ran in
    let g_head = global(code, view_t);      // views placed on the latest tick
    let g_dirty = global(code, t_i32);      // the screen holds blended places
    let g_turbo = RefGlobal(g_turbo);

    let float = |code: &mut Bytecode, v: f64| {
        let i = code.floats.iter().position(|x| x.to_bits() == v.to_bits()).unwrap_or_else(|| { code.floats.push(v); code.floats.len() - 1 });
        RefFloat(i)
    };
    let (k_zero, k_one, k_snap, k_nsnap) = (float(code, 0.0), float(code, 1.0), float(code, SMOOTH_SNAP), float(code, -SMOOTH_SNAP));
    let (i_zero, i_one) = (RefInt(add_int(code, 0)), RefInt(add_int(code, 1)));
    let i_stall = RefInt(add_int(code, 30));
    let fun = |code: &Bytecode, fx: usize| function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("function @{fx} not found"));

    // ---- a tick starts: the views placed from here on are this tick's ----
    {
        let fi = fun(code, tick_fn)?;
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (p, t, v) = (a.reg(t_i32), a.reg(t_i32), a.reg(view_t));
        let same = a.label();
        a.op(Opcode::GetGlobal { dst: p, global: g_pass });
        a.op(Opcode::GetGlobal { dst: t, global: g_tick });
        a.jeq(p, t, same);
        a.op(Opcode::SetGlobal { global: g_prev_tick, src: t });
        a.op(Opcode::SetGlobal { global: g_tick, src: p });
        a.op(Opcode::Null { dst: v });
        a.op(Opcode::SetGlobal { global: g_head, src: v });
        a.place(same);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }

    // ---- a view is placed: remember where, and where it stood on the tick before ----
    {
        let fi = fun(code, view_update)?;
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (p, t, st) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_i32));
        let (b, bx, by, tmp, nx) = (a.reg(body_t), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(view_t));
        let (end, seen, fresh, rolled) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: p, global: g_pass });
        a.op(Opcode::GetGlobal { dst: t, global: g_tick });
        a.jnoteq(p, t, end);                                   // placed outside a tick: not ours
        a.op(Opcode::Field { dst: b, obj: Reg(0), field: RefField(view_body_f) });
        a.jnull(b, end);
        a.op(Opcode::Field { dst: bx, obj: b, field: RefField(body_x_f) });
        a.op(Opcode::Field { dst: by, obj: b, field: RefField(body_y_f) });
        a.op(Opcode::Field { dst: st, obj: Reg(0), field: f_tick });
        a.jeq(st, p, seen);                                    // placed again on the same tick
        a.op(Opcode::GetGlobal { dst: t, global: g_prev_tick });
        a.jnoteq(st, t, fresh);                                // not placed on the tick before
        a.op(Opcode::Field { dst: tmp, obj: Reg(0), field: f_cx });
        a.op(Opcode::SetField { obj: Reg(0), field: f_px, src: tmp });
        a.op(Opcode::Field { dst: tmp, obj: Reg(0), field: f_cy });
        a.op(Opcode::SetField { obj: Reg(0), field: f_py, src: tmp });
        a.jalways(rolled);
        a.place(fresh);
        a.op(Opcode::SetField { obj: Reg(0), field: f_px, src: bx });
        a.op(Opcode::SetField { obj: Reg(0), field: f_py, src: by });
        a.place(rolled);
        a.op(Opcode::SetField { obj: Reg(0), field: f_tick, src: p });
        a.op(Opcode::GetGlobal { dst: nx, global: g_head });
        a.op(Opcode::SetField { obj: Reg(0), field: f_next, src: nx });
        a.op(Opcode::SetGlobal { global: g_head, src: Reg(0) });
        a.place(seen);
        a.op(Opcode::SetField { obj: Reg(0), field: f_cx, src: bx });
        a.op(Opcode::SetField { obj: Reg(0), field: f_cy, src: by });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }

    // The walk over the latest tick's views, shared by the blend and by putting them back: each
    // view that moved a blendable distance has its container set to `at(previous, delta)`.
    let walk = |a: &mut Asm, blend: Option<Reg>| {
        let (v, st, t) = (a.reg(view_t), a.reg(t_i32), a.reg(t_i32));
        let (rc, inner) = (a.reg(root_t), a.reg(inner_t));
        let (px, py, dx, dy, k, ret) = (a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64));
        let (top, next, done, moved) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: t, global: g_tick });
        a.op(Opcode::GetGlobal { dst: v, global: g_head });
        a.place_loop(top);
        a.jnull(v, done);
        a.op(Opcode::Field { dst: st, obj: v, field: f_tick });
        a.jnoteq(st, t, next);
        a.op(Opcode::Field { dst: rc, obj: v, field: RefField(view_root_f) });
        a.jnull(rc, next);
        a.op(Opcode::Field { dst: inner, obj: rc, field: RefField(dobj_inner_f) });
        a.jnull(inner, next);
        a.op(Opcode::Field { dst: px, obj: v, field: f_px });
        a.op(Opcode::Field { dst: py, obj: v, field: f_py });
        a.op(Opcode::Field { dst: dx, obj: v, field: f_cx });
        a.op(Opcode::Field { dst: dy, obj: v, field: f_cy });
        a.op(Opcode::Sub { dst: dx, a: dx, b: px });
        a.op(Opcode::Sub { dst: dy, a: dy, b: py });
        a.op(Opcode::Float { dst: k, ptr: k_zero });
        a.jnoteq(dx, k, moved);
        a.jeq(dy, k, next);                                    // stood still
        a.place(moved);
        a.op(Opcode::Float { dst: k, ptr: k_snap });
        a.jslt(k, dx, next);
        a.jslt(k, dy, next);
        a.op(Opcode::Float { dst: k, ptr: k_nsnap });
        a.jslt(dx, k, next);
        a.jslt(dy, k, next);
        if let Some(r) = blend {                               // else: back to the tick's own place
            a.op(Opcode::Mul { dst: dx, a: dx, b: r });
            a.op(Opcode::Mul { dst: dy, a: dy, b: r });
        }
        a.op(Opcode::Add { dst: px, a: px, b: dx });
        a.op(Opcode::Add { dst: py, a: py, b: dy });
        if let Some(r) = blend {
            a.op(Opcode::SetField { obj: v, field: f_shown, src: px });
            a.op(Opcode::SetField { obj: v, field: f_ratio, src: r });
        }
        a.op(Opcode::Call2 { dst: ret, fun: RefFun(set_x), arg0: rc, arg1: px });
        a.op(Opcode::Call2 { dst: ret, fun: RefFun(set_y), arg0: rc, arg1: py });
        a.place(next);
        a.op(Opcode::Field { dst: v, obj: v, field: f_next });
        a.jalways(top);
        a.place(done);
    };
    let test_novsync = if std::env::var("PEPTIDE_SMOOTH_TEST_NOVSYNC").map(|v| v == "1").unwrap_or(false) {
        Some((require_fn(code, "set_vsync", Some("pxf.display.$Window"))?, RefInt(add_int(code, 63))))
    } else {
        None
    };
    let fi = fun(code, main_update)?;
    // ---- after the pass's ticks: draw every object between its last two ticks ----
    {
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (n, one) = (a.reg(t_i32), a.reg(t_i32));
        let (r, k) = (a.reg(t_f64), a.reg(t_f64));
        let (core, proc) = (a.reg(core_t), a.reg(proc_t));
        let (end, r_low, r_ok) = (a.label(), a.label(), a.label());
        // several ticks to a pass (`speed`) is a test running fast: nothing to smooth
        a.op(Opcode::GetGlobal { dst: n, global: g_turbo });
        a.op(Opcode::Int { dst: one, ptr: i_one });
        a.jslt(one, n, end);
        a.op(Opcode::GetGlobal { dst: core, global: RefGlobal(core_g) });
        a.op(Opcode::Field { dst: proc, obj: core, field: RefField(proc_f) });
        a.jnull(proc, end);
        // how far the clock is from the latest tick toward the next, 0 to 1
        a.op(Opcode::Call1 { dst: r, fun: RefFun(accu_ratio), arg0: proc });
        a.op(Opcode::Float { dst: k, ptr: k_zero });
        a.jslt(r, k, r_low);
        a.op(Opcode::Float { dst: k, ptr: k_one });
        a.jslt(r, k, r_ok);
        a.place(r_low);
        a.op(Opcode::Mov { dst: r, src: k });
        a.place(r_ok);
        walk(&mut a, Some(r));
        a.op(Opcode::SetGlobal { global: g_dirty, src: one });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_end(f, ops);
    }
    // ---- before anything else in a pass: count it, and put every blended place back ----
    {
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (p, d, zero) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_i32));
        let clean = a.label();
        a.op(Opcode::GetGlobal { dst: p, global: g_pass });
        a.op(Opcode::Incr { dst: p });
        a.op(Opcode::SetGlobal { global: g_pass, src: p });
        // PEPTIDE_SMOOTH_TEST_NOVSYNC=1 keeps vsync off, which is how a display no faster than
        // the tick rate still gets frames between ticks to check the blend on
        if let Some((set_vsync, mask)) = test_novsync {
            let (m, z, off, ret) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_bool), a.reg(t_bool));
            let skip = a.label();
            a.op(Opcode::Int { dst: m, ptr: mask });
            a.op(Opcode::And { dst: m, a: p, b: m });
            a.op(Opcode::Int { dst: z, ptr: i_zero });
            a.jnoteq(m, z, skip);
            a.op(Opcode::Bool { dst: off, value: hlbc::types::ValBool(false) });
            a.op(Opcode::Call1 { dst: ret, fun: RefFun(set_vsync), arg0: off });
            a.place(skip);
        }
        a.op(Opcode::Int { dst: zero, ptr: i_zero });
        a.op(Opcode::GetGlobal { dst: d, global: g_dirty });
        a.jeq(d, zero, clean);
        a.op(Opcode::SetGlobal { global: g_dirty, src: zero });
        walk(&mut a, None);
        a.place(clean);
        // Peptide's own work in this function was written for one pass to a tick, and it keeps
        // that cadence: it runs on the pass after a tick, and on every pass while none are
        // running (boot, or a stall), and is stepped over on the passes drawn in between.
        let (tk, gap, k) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_i32));
        let run = a.label();
        a.op(Opcode::GetGlobal { dst: tk, global: g_tick });
        a.jeq(tk, zero, run);
        a.op(Opcode::Sub { dst: gap, a: p, b: tk });
        a.op(Opcode::Int { dst: k, ptr: i_one });
        a.jeq(gap, k, run);
        a.op(Opcode::Int { dst: k, ptr: i_stall });
        a.jslt(k, gap, run);
        a.op(Opcode::JAlways { offset: dispatch_len as i32 });
        a.place(run);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    let _ = (t_void, t_bool);
    eprintln!("connect_edit: objects are drawn between ticks");
    Ok(())
}

/// A script the game loads is parsed by a parser made for that one parse, set up as the game's
/// shared one is. Content loads several scripts at once, and with one parser between them a
/// script's text came out cut and spliced with another's: hundreds of parse errors on a boot,
/// different ones each time, on scripts that are well formed. Nothing about a match changes: a
/// script parses to what it always parsed to when it parsed at all.
fn inject_own_parser(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun};
    let (statics, parser) = ("pxf.api.$ApiScript", "hscript.Parser");
    let (shared_f, parser_t) = require_field_typed(code, statics, "_parser")?;
    let statics_t = require_type(code, statics)?;
    let ctor = require_fn(code, "__constructor__", Some("hscript.$Parser"))?;
    // what the shared parser was set up with, carried over to each parse's own
    let kept: Vec<(usize, usize)> = ["allowJSON", "allowMetadata", "resumeErrors", "preprocesorValues"].iter()
        .filter_map(|n| require_field_typed(code, parser, n).ok()).collect();
    let fx = require_fn(code, "parseScript", Some(statics))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no script parse"))?;
    let f = &mut code.functions[fi];
    // each read of the shared parser: the statics, then the field
    let reads: Vec<usize> = f.ops.iter().enumerate().filter_map(|(i, op)| match op {
        Opcode::Field { obj, field, .. } if field.0 == shared_f && f.regs[obj.0 as usize].0 == statics_t => Some(i),
        _ => None,
    }).collect();
    let (Some(&first), true) = (reads.first(), reads.iter().all(|&i| i > 0 && matches!(f.ops[i - 1], Opcode::GetGlobal { .. })))
        else { anyhow::bail!("the script parse reads no shared parser") };
    let (Opcode::Field { dst: own, .. }, Opcode::GetGlobal { dst: st, global }) = (f.ops[first].clone(), f.ops[first - 1].clone())
        else { anyhow::bail!("the script parse reads no shared parser") };
    if reads.iter().any(|&i| !matches!(f.ops[i], Opcode::Field { dst, .. } if dst == own)) || reads.iter().any(|&i| i < first) {
        anyhow::bail!("the shared parser is held more than one way");
    }
    let mut types = vec![ty::void(), parser_t];
    types.extend(kept.iter().map(|(_, t)| *t));
    let base = add_regs(f, &types);
    let (void, shared) = (Reg(base), Reg(base + 1));
    for &i in reads.iter().skip(1) {
        f.ops[i - 1] = Opcode::Nop;
        f.ops[i] = Opcode::Nop;
    }
    f.ops[first - 1] = Opcode::New { dst: own };
    f.ops[first] = Opcode::Call1 { dst: void, fun: RefFun(ctor), arg0: own };
    let mut ops = vec![
        Opcode::GetGlobal { dst: st, global },
        Opcode::Field { dst: shared, obj: st, field: RefField(shared_f) },
    ];
    for (k, (field, _)) in kept.iter().enumerate() {
        let r = Reg(base + 2 + k as u32);
        ops.push(Opcode::Field { dst: r, obj: shared, field: RefField(*field) });
        ops.push(Opcode::SetField { obj: own, field: RefField(*field), src: r });
    }
    // (the shared parser is there by the time anything is parsed; were it not, the game's own
    // read of it would have stopped the parse the same way)
    insert_ops_at(f, first + 1, ops)?;
    eprintln!("connect_edit: each script is parsed by a parser of its own");
    Ok(())
}

/// Where a jump of this op lands, if it is a jump with one target.
fn jump_offset(op: &Opcode) -> Option<i32> {
    match op {
        Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
        | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
        | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
        | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
        | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset } => Some(*offset),
        _ => None,
    }
}

/// The ops a jump goes BACK to that are not a `Label`, in every function: (function, op).
///
/// The engine compiles a function assuming a value it has just worked out is still at hand on
/// the next op, and forgets that only where a `Label` says another path joins. The game's own
/// compiler puts one at the head of every loop. A loop written by hand without one runs its
/// head, on every pass after the first, with whatever the end of the body left behind: a wrong
/// index, a wrong pointer. What that does depends on the ops around it, so it comes and goes
/// with changes that have nothing to do with the loop.
fn unmarked_loop_heads(code: &Bytecode) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (fi, f) in code.functions.iter().enumerate() {
        let mut heads: Vec<usize> = f.ops.iter().enumerate().filter_map(|(j, op)| {
            let target = j as i32 + 1 + jump_offset(op)?;
            (target >= 0 && target as usize <= j && !matches!(f.ops.get(target as usize), Some(Opcode::Label))).then_some(target as usize)
        }).collect();
        heads.sort_unstable();
        heads.dedup();
        found.extend(heads.into_iter().map(|at| (fi, at)));
    }
    found
}

/// Put a `Label` at the head of every loop that has none (see `unmarked_loop_heads`). Returns
/// how many were put in. A function with a switch is left as it is and said so.
fn label_loop_heads(code: &mut Bytecode) -> usize {
    let mut marked = 0;
    let heads = unmarked_loop_heads(code);
    // from the last op back, so an insertion does not move a head still to be marked
    for (fi, at) in heads.into_iter().rev() {
        match insert_ops_at(&mut code.functions[fi], at, vec![Opcode::Label]) {
            Ok(()) => marked += 1,
            Err(e) => eprintln!("loop heads: function #{fi} op {at} left unmarked ({e})"),
        }
    }
    marked
}

/// Insert ops in the middle of a function, moving every jump that crosses the insertion point.
/// A jump that lands exactly on `at` lands on the inserted ops.
fn insert_ops_at(f: &mut hlbc::types::Function, at: usize, ops: Vec<Opcode>) -> anyhow::Result<()> {
    let n = ops.len() as i32;
    for (j, op) in f.ops.iter_mut().enumerate() {
        let offset = match op {
            Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
            | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
            | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
            | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
            | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset }
            | Opcode::Trap { offset, .. } => offset,
            Opcode::Switch { .. } => anyhow::bail!("insert_ops_at: op {j} is a switch"),
            _ => continue,
        };
        let target = j as i32 + 1 + *offset;
        if j < at && target > at as i32 {
            *offset += n;
        } else if j >= at && target <= at as i32 {
            *offset -= n;
        }
    }
    let n = n as usize;
    for (i, op) in ops.into_iter().enumerate() {
        f.ops.insert(at + i, op);
    }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().or_else(|| dbg.last().copied()).unwrap_or((0, 0));
        for _ in 0..n {
            dbg.insert(at, fill);
        }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_n, pos) in assigns.iter_mut() {
            if *pos >= at {
                *pos += n;
            }
        }
    }
    Ok(())
}

/// Sounds carry on through a rollback. A sound that began on a frame the match has to replay is
/// stopped and begun again by the replay. Unpatched, it begins again from its start, so one
/// sound can be heard starting over several times. Patched, the replayed sound is put where it
/// would be had it never stopped. Sound only: nothing the match computes reads it, so it is
/// safe against a player without it. Applies to the online match and the local one that rolls
/// back the same way.
fn inject_rollback_audio(code: &mut Bytecode) -> anyhow::Result<()> {
    // two maps for every match class: when each sound started, and the sounds a rollback stopped
    let map_t = require_type(code, "haxe.ds.StringMap")?;
    code.globals.push(hlbc::types::RefType(map_t));
    code.globals.push(hlbc::types::RefType(map_t));
    let (g_start, g_stopped) = (code.globals.len() - 2, code.globals.len() - 1);
    let mut done = 0;
    for class in ["pxf.core.RollbackNetworkMatch", "pxf.core.SimulatedRollbackNetworkMatch"] {
        match inject_rollback_audio_resume(code, class, g_start, g_stopped) {
            Ok(()) => done += 1,
            Err(e) => eprintln!("inject_rollback_audio: skipped for {class} ({e})"),
        }
    }
    if done == 0 {
        anyhow::bail!("nothing could be patched");
    }
    Ok(())
}

/// Rollback improvements: changes to how a match that rolls back behaves on THIS machine.
/// Opt-in (`PEPTIDE_ROLLBACK_IMPROVEMENTS=1` at patch time, which `peptide session --rollback`
/// and the launch screen's checkbox set). Off, the patch is byte for byte what it was.
///
/// Everything in here has to leave the simulation alone: the same inputs must give the same
/// state as an unpatched game, or a match against one desyncs. What is in it today:
///
/// - **a right guess is not replayed** (`inject_rollback_skip_replay`). This one changes WHEN
///   the simulation runs; the online match's rollback is a separate copy of the local one's.
/// - **injected controls are remembered per frame** (`inject_rollback_input_memory`), so a
///   session's own inputs replay as real ones do.
///
/// It applies to an online match and to the local one that rolls back the same way
/// (`netcode = 3`). The engine-side detail is in docs/ENGINE_INTERNALS.local.md.
fn inject_rollback_improvements(code: &mut Bytecode) -> anyhow::Result<()> {
    // a table of what each frame was simulated with, shared by the changes below
    let tab_t = require_type(code, "haxe.ds.IntMap")?;
    code.globals.push(hlbc::types::RefType(tab_t));
    let g_tab = code.globals.len() - 1;
    {
        let functions = code.functions.clone();
        if let Err(e) = inject_rollback_input_memory(code, g_tab) {
            code.functions = functions;
            eprintln!("inject_rollback_improvements: injected inputs are not remembered per frame ({e})");
        }
    }
    if std::env::var("PEPTIDE_ROLLBACK_SIM_STALL").map(|v| v == "1").unwrap_or(false) {
        match inject_rollback_sim_stall(code) {
            Ok(()) => eprintln!("connect_edit: the local match can be made to wait for inputs (test aid)"),
            Err(e) => eprintln!("inject_rollback_improvements: the local match cannot be stalled ({e})"),
        }
    }
    if std::env::var("PEPTIDE_ROLLBACK_SIM_RANDOM").map(|v| v == "1").unwrap_or(false) {
        match inject_rollback_sim_random(code) {
            Ok(()) => eprintln!("connect_edit: the local match confirms its frames late (test aid)"),
            Err(e) => eprintln!("inject_rollback_improvements: the local match still confirms in step ({e})"),
        }
    }
    // the replay skip: on unless PEPTIDE_ROLLBACK_SKIP=0 (for telling the two changes apart)
    if std::env::var("PEPTIDE_ROLLBACK_SKIP").map(|v| v != "0").unwrap_or(true) {
        let opts = SkipOpts {
            cap: std::env::var("PEPTIDE_ROLLBACK_SKIP_CAP").ok().and_then(|v| v.parse().ok()).unwrap_or(SKIP_CAP),
            verify: std::env::var("PEPTIDE_ROLLBACK_SKIP_VERIFY").map(|v| v == "1").unwrap_or(false),
            audit: std::env::var("PEPTIDE_ROLLBACK_SKIP_VERIFY").map(|v| v == "2" || v == "3").unwrap_or(false),
            dump: std::env::var("PEPTIDE_ROLLBACK_SKIP_VERIFY").map(|v| v == "3").unwrap_or(false),
            states: std::env::var("PEPTIDE_ROLLBACK_SKIP_STATES").ok().and_then(|v| v.parse().ok()).unwrap_or(SKIP_STATES).max(1),
        };
        let mut skipping = 0;
        for class in ["pxf.core.RollbackNetworkMatch", "pxf.core.SimulatedRollbackNetworkMatch"] {
            // a class is patched whole or not at all: a half-applied skip would be a wrong one
            let (functions, ints) = (code.functions.clone(), code.ints.len());
            match inject_rollback_skip_replay(code, class, g_tab, &opts) {
                Ok(()) => skipping += 1,
                Err(e) => {
                    code.functions = functions;
                    code.ints.truncate(ints);
                    eprintln!("inject_rollback_improvements: replay skip left out for {class} ({e})");
                }
            }
        }
        // states saved ahead can fall further behind than a removed object is kept around for,
        // and a rollback to one would bring back something already torn down: with more than
        // one, removed objects are kept for as long as the oldest state can lag
        if skipping > 0 && opts.states > 1 {
            let ticks = std::env::var("PEPTIDE_DISPOSE_WINDOW").ok().and_then(|v| v.parse().ok()).unwrap_or((opts.cap * opts.states + 16).max(48));
            match inject_dispose_window(code, ticks) {
                Ok(()) => eprintln!("connect_edit: rollback improvements: a removed object is kept {ticks} ticks"),
                Err(e) => anyhow::bail!("states saved ahead need removed objects kept longer ({e})"),
            }
        }
        if skipping > 0 {
            eprintln!("connect_edit: rollback improvements: a replay of rightly guessed frames is skipped ({skipping} class(es), a state every {} frames, {} kept{})",
                opts.cap, opts.states, if opts.verify { ", verify only" } else if opts.audit { ", audited" } else { "" });
        }
    }
    Ok(())
}

/// How far the newest saved state may fall behind the confirmed frame before another is saved
/// (or, with no room for one, a rollback is taken anyway). A wrong guess replays from a saved
/// state, so this bounds the extra frames it has to replay (see `inject_rollback_skip_replay`).
const SKIP_CAP: i32 = 8;
/// How many saved states are kept at most: the one the engine keeps, and the ones saved ahead
/// of it, so a wrong guess replays from a recent state and the catch-up rollback a single state
/// needs is not taken. a rollback can then start from further back than the engine's own ever
/// does, so with more than one state removed objects are kept around longer before they are
/// torn down (`inject_dispose_window`; checked to leave every frame's checksum as it was).
const SKIP_STATES: i32 = 4;

struct SkipOpts {
    cap: i32,
    /// take every rollback as before, and count the frames where a skip would have left a
    /// different state than the replay did (`PEPTIDE_ROLLBACK_SKIP_VERIFY=1`). for proving the
    /// skip, never for play.
    verify: bool,
    /// skip for real, and when a rollback is next taken, count the frames a skip confirmed whose
    /// replay now leaves a different state (`PEPTIDE_ROLLBACK_SKIP_VERIFY=2`). the other half of
    /// the proof: verify shows a skip would be right, this shows the skips taken were.
    audit: bool,
    /// auditing, and a frame that differs is written out twice in the engine's own words (its
    /// frame dump): as the skip left it and as the replay did (`PEPTIDE_ROLLBACK_SKIP_VERIFY=3`).
    /// for finding WHAT differs. slow: every tick takes a dump.
    dump: bool,
    states: i32,
}

/// A removed object is kept `ticks` ticks before it is torn down, so a saved state up to that
/// old still finds everything it holds. The match sets the figure as each tick starts. It is one
/// of the game's own settings (the game raises it itself where it keeps states for longer), and
/// `rollback_parity.py --same-inputs --window=N` checks it changes no frame's checksum.
fn inject_dispose_window(code: &mut Bytecode, ticks: i32) -> anyhow::Result<()> {
    let fx = require_fn(code, "processTick", Some("pxf.core.Match"))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("a match has no tick"))?;
    let named = |code: &Bytecode, t: usize, field: usize| -> bool {
        match &code.types[t] {
            hlbc::types::Type::Virtual { fields } => fields.get(field).is_some_and(|x| s(code, x.name) == "disposalTimeout"),
            other => other.get_type_obj().and_then(|o| o.fields.get(field)).is_some_and(|x| s(code, x.name) == "disposalTimeout"),
        }
    };
    // the tick reads the figure off the settings: write it the way it is read
    let (global, via, field, set_t, mid_t) = {
        let f = &code.functions[fi];
        let (at, mid, field) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Field { obj, field, .. } if named(code, f.regs[obj.0 as usize].0, field.0) => Some((i, *obj, *field)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick reads no such figure"))?;
        let (from, via) = f.ops[..at].iter().rev().find_map(|op| match op {
            Opcode::Field { dst, obj, field } if *dst == mid => Some((*obj, *field)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the settings are not reached"))?;
        let global = f.ops[..at].iter().rev().find_map(|op| match op {
            Opcode::GetGlobal { dst, global } if *dst == from => Some(*global),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the settings are not a global"))?;
        (global, via, field, f.regs[from.0 as usize].0, f.regs[mid.0 as usize].0)
    };
    let n = hlbc::types::RefInt(add_int(code, ticks));
    let f = &mut code.functions[fi];
    let base = add_regs(f, &[set_t, mid_t, ty::int()]);
    let (st, mid, r) = (Reg(base), Reg(base + 1), Reg(base + 2));
    insert_ops_front(f, vec![
        Opcode::GetGlobal { dst: st, global },
        Opcode::Field { dst: mid, obj: st, field: via },
        Opcode::Int { dst: r, ptr: n },
        Opcode::SetField { obj: mid, field, src: r },
    ]);
    Ok(())
}

/// Test aid: every pass through `frame` starts the match's random numbers over from one seed.
fn inject_fixed_seed(code: &mut Bytecode, frame: i32) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let (class, rng, statics) = ("pxf.core.Match", "pxf.util.Random", "pxf.util.$Random");
    let (rng_t, statics_t) = (require_type(code, rng)?, require_type(code, statics)?);
    let inst_f = require_field(code, statics, "instance")?;
    let frame_f = require_field(code, class, "elapsedFrames")?;
    let seed = require_fn(code, "setSeed", Some(rng))?;
    let g = code.functions.iter().find_map(|f| f.ops.iter().find_map(|op| match op {
        Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == statics_t => Some(*global),
        _ => None,
    })).ok_or_else(|| anyhow::anyhow!("the random numbers are not reached"))?;
    let word = RefGlobal(add_string_const(code, "peptide"));
    // which frame: a figure of the match that a rollback leaves alone, set from the console
    let at_f = require_field(code, class, "pushStateTime")?;
    let _ = frame;
    let fx = require_fn(code, "processTick", Some(class))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("a match has no tick"))?;
    let f = &mut code.functions[fi];
    let base = add_regs(f, &[ty::int(), ty::int(), statics_t, rng_t, ty::string(), ty::void(), ty::float()]);
    let r = |i: u32| Reg(base + i);
    insert_ops_front(f, vec![
        Opcode::GetThis { dst: r(0), field: RefField(frame_f) },
        Opcode::GetThis { dst: r(6), field: RefField(at_f) },
        Opcode::ToInt { dst: r(1), src: r(6) },
        Opcode::JNotEq { a: r(0), b: r(1), offset: 4 },
        Opcode::GetGlobal { dst: r(2), global: g },
        Opcode::Field { dst: r(3), obj: r(2), field: RefField(inst_f) },
        Opcode::GetGlobal { dst: r(4), global: word },
        Opcode::Call2 { dst: r(5), fun: RefFun(seed), arg0: r(3), arg1: r(4) },
    ]);
    // and from that frame on the controls a session injects are worked out from the frame
    // number alone: ten-frame turns, a mix of buttons held for the first six of each
    use crate::asm::Asm;
    use hlbc::types::RefInt;
    let fighter = "pxf.entity.Character";
    let (match_f, match_t) = field_and_type(code, fighter, "match")?;
    let now_f = find_field(code, match_t, "elapsedFrames").ok_or_else(|| anyhow::anyhow!("a match counts no frames"))?;
    let from_f = find_field(code, match_t, "pushStateTime").ok_or_else(|| anyhow::anyhow!("no figure to start from"))?;
    let fx = require_fn(code, "updateGameInput", Some(fighter))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no input update"))?;
    let c = |code: &mut Bytecode, v: i32| RefInt(add_int(code, v));
    let (i0, i1, i6, i10, mul, sh, bits) = (c(code, 0), c(code, 1), c(code, 6), c(code, 10), c(code, 40503), c(code, 5), c(code, 0x1BF));
    let (i8, i12, i_walk) = (c(code, 8), c(code, 12), c(code, std::env::var("PEPTIDE_FIXED_WALK").ok().and_then(|v| v.parse().ok()).unwrap_or(12)));
    let (body_f, body_t) = field_and_type(code, fighter, "body")?;
    let x_f = find_field(code, body_t, "x").ok_or_else(|| anyhow::anyhow!("a body has no place"))?;
    let f = &mut code.functions[fi];
    let (at, mask) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
        Opcode::GetGlobal { dst, .. } if f.regs[dst.0 as usize].0 == ty::int() => Some((i + 1, *dst)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the input update injects nothing"))?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (mt, fl, from, now, k, ph, n) = (a.reg(match_t), a.reg(ty::float()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()));
    let (end, rest, side) = (a.label(), a.label(), a.label());
    let (body, x, zero) = (a.reg(body_t), a.reg(ty::float()), a.reg(ty::float()));
    a.op(Opcode::Field { dst: mt, obj: Reg(0), field: RefField(match_f) });
    a.jnull(mt, end);
    a.op(Opcode::Field { dst: fl, obj: mt, field: RefField(from_f) });
    a.op(Opcode::ToInt { dst: from, src: fl });
    a.op(Opcode::Int { dst: n, ptr: i1 });
    a.jslt(from, n, end);
    a.op(Opcode::Field { dst: now, obj: mt, field: RefField(now_f) });
    a.jslt(now, from, end);
    a.op(Opcode::Sub { dst: now, a: now, b: from });
    a.op(Opcode::Int { dst: n, ptr: i10 });
    a.op(Opcode::SDiv { dst: k, a: now, b: n });
    a.op(Opcode::Mul { dst: ph, a: k, b: n });
    a.op(Opcode::Sub { dst: ph, a: now, b: ph });
    a.op(Opcode::Int { dst: n, ptr: i6 });
    a.jsgte(ph, n, rest);
    // the first turns walk the fighters together, so what follows lands
    a.op(Opcode::Int { dst: mask, ptr: i8 });
    a.op(Opcode::Int { dst: n, ptr: i_walk });
    a.jslt(k, n, side);
    a.op(Opcode::Int { dst: n, ptr: mul });
    a.op(Opcode::Mul { dst: k, a: k, b: n });
    a.op(Opcode::Int { dst: n, ptr: sh });
    a.op(Opcode::UShr { dst: k, a: k, b: n });
    a.op(Opcode::Int { dst: n, ptr: bits });
    a.op(Opcode::And { dst: mask, a: k, b: n });
    // "right" is toward the middle: a fighter on the right half has left and right swapped
    a.place(side);
    a.op(Opcode::Field { dst: body, obj: Reg(0), field: RefField(body_f) });
    a.jnull(body, end);
    a.op(Opcode::Field { dst: x, obj: body, field: RefField(x_f) });
    a.op(Opcode::Int { dst: n, ptr: i0 });
    a.op(Opcode::ToSFloat { dst: zero, src: n });
    a.jsgte(zero, x, end);
    a.op(Opcode::Int { dst: n, ptr: i12 });
    a.op(Opcode::And { dst: k, a: mask, b: n });
    a.op(Opcode::Int { dst: ph, ptr: i0 });
    a.jeq(k, ph, end);
    a.jeq(k, n, end);
    a.op(Opcode::Xor { dst: mask, a: mask, b: n });
    a.jalways(end);
    a.place(rest);
    a.op(Opcode::Int { dst: mask, ptr: i0 });
    a.place(end);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, at, ops)?;
    Ok(())
}

/// How many ticks an online match goes without a newly confirmed frame before it asks the other
/// players for the inputs it is missing (see `inject_rollback_resend`).
const RESEND_TICKS: i32 = 10;
/// How many ticks pass between one ask and the next while still nothing is confirmed. The first
/// ask is the one that gets a lost packet back; a repeat only matters when the ask itself was
/// lost, so it comes less often and a long wait sends less.
const RESEND_AGAIN_TICKS: i32 = 30;

/// The `rollback-resend` part: `inject_rollback_resend` at the usual wait and repeat, either
/// overridable for a test (`PEPTIDE_ROLLBACK_RESEND_TICKS`, `PEPTIDE_ROLLBACK_RESEND_AGAIN`).
fn inject_rollback_resend_part(code: &mut Bytecode) -> anyhow::Result<(i32, i32)> {
    let ticks = std::env::var("PEPTIDE_ROLLBACK_RESEND_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(RESEND_TICKS).max(1);
    let again = std::env::var("PEPTIDE_ROLLBACK_RESEND_AGAIN").ok().and_then(|v| v.parse().ok()).unwrap_or(RESEND_AGAIN_TICKS).max(ticks);
    inject_rollback_resend(code, ticks, again)?;
    Ok((ticks, again))
}

/// An online match that has lost inputs gets them back quickly, where unpatched it stands still
/// for about three seconds.
///
/// Every packet of inputs repeats a few earlier frames, so one lost packet is covered by the
/// next. Lose more in a row than a packet repeats and a frame is missing that no later packet
/// carries: nothing past it can be confirmed, so both sides run to their prediction limit and
/// stop, and the game only asks for the missing frame on a slow timer. This changes when it
/// asks, not what the match computes (the same inputs reach the same frames, sooner).
///
/// The ask comes after `ticks` ticks with nothing newly confirmed, and again every `again`
/// ticks while that lasts. It is the game's own request, and an unpatched game answers it, so
/// this ends a wait on this side.
fn inject_rollback_resend(code: &mut Bytecode, ticks: i32, again: i32) -> anyhow::Result<()> {
    use hlbc::types::RefInt;
    let class = "pxf.client.ALobbyClient";
    // the ask: the period the client is made with
    let period_f = require_field(code, class, "RESEND_TIME")?;
    let ticks_i = RefInt(add_int(code, ticks));
    let fx = require_fn(code, "__constructor__", Some("pxf.client.$ALobbyClient"))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("the client's constructor has no body"))?;
    let f = &mut code.functions[fidx];
    let set = f.ops.iter().position(|op| match op {
        Opcode::SetThis { field, .. } => field.0 == period_f,
        Opcode::SetField { obj, field, .. } => obj.0 == 0 && field.0 == period_f,
        _ => false,
    }).ok_or_else(|| anyhow::anyhow!("the period is not set where the client is made"))?;
    let src = match &f.ops[set] {
        Opcode::SetThis { src, .. } | Opcode::SetField { src, .. } => *src,
        _ => unreachable!(),
    };
    match set.checked_sub(1).and_then(|i| f.ops.get_mut(i)) {
        Some(Opcode::Int { dst, ptr }) if *dst == src => *ptr = ticks_i,
        _ => anyhow::bail!("the period is not a plain number"),
    }
    // the next ask: where the check starts its count over after asking
    let timer_f = require_field(code, class, "m_resendTimer")?;
    let again_i = RefInt(add_int(code, again));
    let fx = require_fn(code, "checkResend", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.checkResend has no body"))?;
    let f = &mut code.functions[fidx];
    let restart = f.ops.windows(2).position(|w| match w {
        [Opcode::GetThis { dst, field }, Opcode::SetThis { field: to, src }] => field.0 == period_f && to.0 == timer_f && dst == src,
        _ => false,
    }).ok_or_else(|| anyhow::anyhow!("the check does not start its count over the way it did"))?;
    if let Opcode::GetThis { dst, .. } = f.ops[restart] {
        f.ops[restart] = Opcode::Int { dst, ptr: again_i };
    }
    Ok(())
}

/// The most frames one acknowledged packet carries: about 1 KB, inside one datagram.
const ROLLBACK_ACK_MOST_FRAMES: i32 = 32;
/// The event scripts hear when another player's packets carry no acknowledgement.
const ROLLBACK_ACK_EVENT: &str = "PLAYERS_WITHOUT_ACKS";

/// Packets sized by what the other players say they have, the way GGPO and Slippi do it.
///
/// Every packet of inputs this side sends ends with four more bytes: the first frame it does
/// not yet hold everyone's inputs for. An unpatched game reads only the frames a packet's header
/// counts, so it never looks at them. A patched game keeps the latest of those numbers for each
/// player, and once every other player has sent one, a packet carries every frame since the
/// oldest of them, up to `ROLLBACK_ACK_MOST_FRAMES`. The game's own packets stop at the
/// prediction limit's worth, so a burst lost for longer than that leaves a frame no later packet
/// carries until it is asked for again; here the next packet that gets through carries it. While
/// nothing is lost a packet carries only what is still unconfirmed, which is less than the
/// game's own. With anyone in the match who sends no number, packets are what they would be
/// without this. What a frame is simulated with does not change.
/// `interp`: the global Peptide keeps its script interpreter in, to tell scripts
/// (`PLAYERS_WITHOUT_ACKS`) when another player sends none; `None` tells nobody.
fn inject_rollback_acks(code: &mut Bytecode, interp: Option<usize>) -> anyhow::Result<()> {
    use hlbc::types::{ObjField, RefField, RefFun, RefInt, RefString, RefType};
    let client = "pxf.client.ALobbyClient";
    let peer = "pxf.net.PlayerConnectionInfo";
    let peer_t = require_type(code, peer)?;
    // a field of the peer's record holds what it said last; a class something else builds on
    // would have its own fields moved by it
    if code.types.iter().any(|t| t.get_type_obj().and_then(|o| o.super_).map(|s| s.0) == Some(peer_t)) {
        anyhow::bail!("{peer} has subclasses in this build");
    }
    let (held_f, held_t) = require_field_typed(code, client, "m_firstUnconfirmedFrame")?;
    if held_t != ty::int() { anyhow::bail!("{client}.m_firstUnconfirmedFrame is not an Int"); }
    let peer_master_f = require_field(code, peer, "masterFrame")?;
    let peer_uid_f = require_field(code, peer, "clientUid")?;
    let (len_f, arr_f) = (require_field(code, "hl.types.ArrayObj", "length")?, require_field(code, "hl.types.ArrayObj", "array")?);
    let bytes_len_f = require_field(code, "haxe.io.Bytes", "length")?;
    let get_i32 = require_fn(code, "getInt32", Some("haxe.io.Bytes"))?;
    let set_i32 = require_fn(code, "setInt32", Some("haxe.io.Bytes"))?;
    let alloc = require_fn(code, "alloc", Some("haxe.io.$Bytes"))?;
    let players = require_fn(code, "get_Players", Some(client))?;
    let my_uid = require_fn(code, "get_ClientUid", Some(client))?;
    let dropped = require_fn(code, "shouldDropReceivePacket", Some(client))?;
    let surrounding = require_fn(code, "getSurroundingDataFrames", Some("pxf.net.PlayerDataSyncStream"))?;
    let stream_t = require_type(code, "pxf.net.PlayerDataSyncStream")?;
    let group_t = require_type(code, "pxf.net.DataFrameGroup")?;
    let get_group = require_fn(code, "getDataFrameGroup", Some("pxf.net.PlayerDataSyncStream"))?;
    let confirmed = require_fn(code, "get_Confirmed", Some("pxf.net.DataFrameGroup"))?;
    let (stream_f, stream_ft) = require_field_typed(code, client, "m_playerSyncStream")?;
    if stream_ft != stream_t { anyhow::bail!("{client}.m_playerSyncStream is not a stream of inputs"); }
    let (four_i, one_i, zero_i) = (RefInt(add_int(code, 4)), RefInt(add_int(code, 1)), RefInt(add_int(code, 0)));
    // (a packet carries the frame it is sent for and this many before it)
    let most_i = RefInt(add_int(code, ROLLBACK_ACK_MOST_FRAMES - 1));
    let name_i = add_string(code, "__peptideHeld");
    let held_by = {
        let obj = code.types[peer_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{peer} is not a class"))?;
        let f = ObjField { name: RefString(name_i), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        RefField(obj.fields.len() - 1)
    };
    // whether this player has been counted as sending none, and how many have
    let warned_i = add_string(code, "__peptideWarned");
    let warned_by = {
        let obj = code.types[peer_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{peer} is not a class"))?;
        let f = ObjField { name: RefString(warned_i), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        RefField(obj.fields.len() - 1)
    };
    let statics_t = require_type(code, &statics_name(client))?;
    let statics_g = code.globals.iter().position(|g| g.0 == statics_t).ok_or_else(|| anyhow::anyhow!("{client} keeps nothing of its own"))?;
    let without_i = add_string(code, "__peptidePlayersWithoutAcks");
    // what tells the scripts: their dispatcher, looked up by name in the interpreter's variables
    let tell = match interp {
        Some(g) => {
            let (vars_f, vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
            let vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
            Some((g, vars_f, vars_t, vars_get, add_string_const(code, "__dispatch"), add_string_const(code, ROLLBACK_ACK_EVENT)))
        }
        None => None,
    };
    let without_by = {
        let obj = code.types[statics_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{client} is not a class"))?;
        let f = ObjField { name: RefString(without_i), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        RefField(obj.fields.len() - 1)
    };
    // how far back a packet's frames reach from the frame it is sent for, besides the amount asked
    let back = {
        let fidx = function_index_by_findex(code, surrounding).ok_or_else(|| anyhow::anyhow!("getSurroundingDataFrames has no body"))?;
        code.functions[fidx].ops.windows(2).find_map(|w| match w {
            [Opcode::Int { dst, ptr }, Opcode::Sub { a, b, .. }] if a.0 == 1 && b == dst => Some(*ptr),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("getSurroundingDataFrames does not start where it did"))?
    };

    // writing: four more bytes on a packet of inputs, the frame this side holds everyone's to
    {
        let fx = require_fn(code, "writeBinaryPacket", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.writeBinaryPacket has no body"))?;
        let f = &mut code.functions[fidx];
        let (at, size, bytes) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Call1 { fun, arg0, dst } if fun.0 == alloc => Some((i, *arg0, *dst)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the packet of inputs is not made here"))?;
        let ret = f.ops.iter().enumerate().skip(at).find_map(|(i, op)| matches!(op, Opcode::Ret { ret } if *ret == bytes).then_some(i))
            .ok_or_else(|| anyhow::anyhow!("the packet of inputs is not handed back here"))?;
        let mut a = Asm::new(f.regs.len() as u32);
        let (n, len, pos, held, void) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::void()));
        let (st, grp, ok) = (a.reg(stream_t), a.reg(group_t), a.reg(ty::boolean()));
        let (more, said) = (a.label(), a.label());
        a.op(Opcode::NullCheck { reg: bytes });
        a.op(Opcode::Field { dst: len, obj: bytes, field: RefField(bytes_len_f) });
        a.op(Opcode::Int { dst: n, ptr: four_i });
        a.op(Opcode::Sub { dst: pos, a: len, b: n });
        // counted on past every frame this side holds whole (see docs/ENGINE_INTERNALS.local.md)
        a.op(Opcode::GetThis { dst: held, field: RefField(held_f) });
        a.op(Opcode::GetThis { dst: st, field: RefField(stream_f) });
        a.jnull(st, said);
        a.place_loop(more);
        a.op(Opcode::Call2 { dst: grp, fun: RefFun(get_group), arg0: st, arg1: held });
        a.jnull(grp, said);
        a.op(Opcode::Call1 { dst: ok, fun: RefFun(confirmed), arg0: grp });
        a.jfalse(ok, said);
        a.op(Opcode::Incr { dst: held });
        a.jalways(more);
        a.place(said);
        a.op(Opcode::Call3 { dst: void, fun: RefFun(set_i32), arg0: bytes, arg1: pos, arg2: held });
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        // the end first, so the size change does not move it
        insert_ops_at(f, ret, ops)?;
        insert_ops_at(f, at, vec![
            Opcode::Int { dst: n, ptr: four_i },
            Opcode::Add { dst: size, a: size, b: n },
        ])?;
    }

    // reading: those four bytes, when a packet has them, go on the message (one more, so a
    // packet without them reads as none)
    let msg_t;
    {
        let fx = require_fn(code, "readBinaryPacket", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.readBinaryPacket has no body"))?;
        let f = &code.functions[fidx];
        let (at, cur, msg) = f.ops.windows(4).enumerate().find_map(|(i, w)| match w {
            [Opcode::Add { dst: t, a: cur, .. }, Opcode::Mov { dst: c2, src: t2 }, Opcode::JAlways { offset }, Opcode::Ret { ret }]
                if t == t2 && cur == c2 && *offset < 0 => Some((i + 3, *cur, *ret)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the frames of a packet are not read here"))?;
        msg_t = f.regs[msg.0 as usize].0;
        let ack_vf = match code.types.get(msg_t) {
            Some(hlbc::types::Type::Virtual { fields }) => fields.iter().position(|x| s(code, x.name) == "ack"),
            _ => None,
        }.ok_or_else(|| anyhow::anyhow!("a message has no ack field in this build"))?;
        let dyn_t = virtual_field_type(code, msg_t, "ack")?;
        let f = &mut code.functions[fidx];
        let bytes = Reg(1);
        let mut a = Asm::new(f.regs.len() as u32);
        let (n, len, end, got, d) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(dyn_t));
        let none = a.label();
        a.op(Opcode::NullCheck { reg: bytes });
        a.op(Opcode::Field { dst: len, obj: bytes, field: RefField(bytes_len_f) });
        a.op(Opcode::Int { dst: n, ptr: four_i });
        a.op(Opcode::Add { dst: end, a: cur, b: n });
        a.jslt(len, end, none);
        a.op(Opcode::Call2 { dst: got, fun: RefFun(get_i32), arg0: bytes, arg1: cur });
        a.op(Opcode::Int { dst: n, ptr: one_i });
        a.op(Opcode::Add { dst: got, a: got, b: n });
        a.op(Opcode::ToDyn { dst: d, src: got });
        a.op(Opcode::SetField { obj: msg, field: RefField(ack_vf), src: d });
        a.place(none);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // receiving: kept on the sender's record, beside the frame it is on
    {
        let fx = require_fn(code, "receiveMessage", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.receiveMessage has no body"))?;
        let f = &code.functions[fidx];
        let ack_vf = match code.types.get(msg_t) {
            Some(hlbc::types::Type::Virtual { fields }) => fields.iter().position(|x| s(code, x.name) == "ack"),
            _ => None,
        }.ok_or_else(|| anyhow::anyhow!("a message has no ack field in this build"))?;
        let dyn_t = virtual_field_type(code, msg_t, "ack")?;
        let found: Vec<(usize, Reg, Reg)> = f.ops.windows(3).enumerate().filter_map(|(i, w)| match w {
            [Opcode::Field { dst: x, obj: m, .. }, Opcode::SafeCast { dst: y, src: x2 }, Opcode::SetField { obj: p, field, src: y2 }]
                if x == x2 && y == y2 && field.0 == peer_master_f
                    && f.ops[i.saturating_sub(10)..i].iter().any(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == dropped))
                    && f.regs[m.0 as usize].0 == msg_t => Some((i + 3, *m, *p)),
            _ => None,
        }).collect();
        let [(at, msg, p)] = found[..] else { anyhow::bail!("a packet of inputs is not kept where it was ({} places)", found.len()) };
        let f = &mut code.functions[fidx];
        let mut a = Asm::new(f.regs.len() as u32);
        let (d, held) = (a.reg(dyn_t), a.reg(ty::int()));
        a.op(Opcode::Field { dst: d, obj: msg, field: RefField(ack_vf) });
        a.op(Opcode::SafeCast { dst: held, src: d });
        a.op(Opcode::SetField { obj: p, field: held_by, src: held });
        // a packet of inputs with none: this player plays the game's own way, counted once
        let (zero, seen, count, statics) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(statics_t));
        let skip = a.label();
        a.op(Opcode::Int { dst: zero, ptr: zero_i });
        a.jnoteq(held, zero, skip);
        a.op(Opcode::Field { dst: seen, obj: p, field: warned_by });
        a.jnoteq(seen, zero, skip);
        a.op(Opcode::Int { dst: seen, ptr: one_i });
        a.op(Opcode::SetField { obj: p, field: warned_by, src: seen });
        a.op(Opcode::GetGlobal { dst: statics, global: hlbc::types::RefGlobal(statics_g) });
        a.op(Opcode::Field { dst: count, obj: statics, field: without_by });
        a.op(Opcode::Add { dst: count, a: count, b: seen });
        a.op(Opcode::SetField { obj: statics, field: without_by, src: count });
        // and the scripts are told, once for each such player: nothing runs for them otherwise
        if let Some((g, vars_f, vars_t, vars_get, dispatch_g, event_g)) = tell {
            let (interp, vars, key, dispatch, data, exc, out) = (a.reg(ty::interp()), a.reg(vars_t), a.reg(ty::string()),
                a.reg(ty::dynamic()), a.reg(ty::dynamic()), a.reg(ty::dynamic()), a.reg(ty::dynamic()));
            let caught = a.label();
            a.op(Opcode::GetGlobal { dst: interp, global: hlbc::types::RefGlobal(g) });
            a.jnull(interp, skip);
            a.op(Opcode::Field { dst: vars, obj: interp, field: RefField(vars_f) });
            a.jnull(vars, skip);
            a.op(Opcode::GetGlobal { dst: key, global: hlbc::types::RefGlobal(dispatch_g) });
            a.op(Opcode::Call2 { dst: dispatch, fun: RefFun(vars_get), arg0: vars, arg1: key });
            a.jnull(dispatch, skip);
            a.op(Opcode::GetGlobal { dst: key, global: hlbc::types::RefGlobal(event_g) });
            a.op(Opcode::ToDyn { dst: data, src: count });
            a.trap(exc, caught);
            a.op(Opcode::CallClosure { dst: out, fun: dispatch, args: vec![key, data] });
            a.op(Opcode::EndTrap { exc });
            a.place(caught);
        }
        a.place(skip);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // sending: from the oldest frame another player is still missing
    {
        let fx = require_fn(code, "sendMyDataFrame", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.sendMyDataFrame has no body"))?;
        let f = &code.functions[fidx];
        let (at, frame, limit) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Call4 { fun, arg1, arg2, .. } if fun.0 == surrounding => Some((i, *arg1, *arg2)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the packet's earlier frames are not gathered here"))?;
        let need = f.ops.windows(7).find_map(|w| match w {
            [Opcode::GetGlobal { dst: c, global: config }, Opcode::Field { dst: n, obj: c2, field: net }, Opcode::NullCheck { reg: n2 },
             Opcode::Field { dst: m, obj: n3, field: most }, Opcode::GetGlobal { dst: l, global: lobby }, Opcode::Field { dst: d, obj: l2, field: delay },
             Opcode::Add { a, b, .. }]
                if c == c2 && n == n2 && n == n3 && l == l2 && a == m && b == d =>
                Some((f.regs[c.0 as usize].0, *config, f.regs[n.0 as usize].0, *net, *most, f.regs[l.0 as usize].0, *lobby, *delay)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the prediction limit's worth is not worked out here"))?;
        let (c_t, config, n_t, net, most, l_t, lobby, delay) = need;
        if f.regs[0].0 != require_type(code, client)? { anyhow::bail!("sendMyDataFrame is not the client's own"); }
        let f = &mut code.functions[fidx];
        let i32 = ty::int();
        let mut a = Asm::new(f.regs.len() as u32);
        let (list, me, i, len) = (a.reg(ty::array_obj()), a.reg(ty::string()), a.reg(i32), a.reg(i32));
        let (raw, el, p, uid) = (a.reg(ty::array()), a.reg(ty::dynamic()), a.reg(peer_t), a.reg(ty::string()));
        let (held, oldest, any, zero, one) = (a.reg(i32), a.reg(i32), a.reg(i32), a.reg(i32), a.reg(i32));
        let (want, low, high, k) = (a.reg(i32), a.reg(i32), a.reg(i32), a.reg(i32));
        let (c, n, l) = (a.reg(c_t), a.reg(n_t), a.reg(l_t));
        let (next, take, seen, above, below, done) = (a.label(), a.label(), a.label(), a.label(), a.label(), a.label());
        let capped = a.label();
        let this = Reg(0);
        a.op(Opcode::Call1 { dst: list, fun: RefFun(players), arg0: this });
        a.op(Opcode::Call1 { dst: me, fun: RefFun(my_uid), arg0: this });
        a.op(Opcode::Int { dst: zero, ptr: zero_i });
        a.op(Opcode::Int { dst: one, ptr: one_i });
        a.op(Opcode::Mov { dst: i, src: zero });
        a.op(Opcode::Mov { dst: any, src: zero });
        a.op(Opcode::Mov { dst: oldest, src: zero });
        a.place_loop(next);
        a.op(Opcode::NullCheck { reg: list });
        a.op(Opcode::Field { dst: len, obj: list, field: RefField(len_f) });
        a.jsgte(i, len, seen);
        a.op(Opcode::Field { dst: raw, obj: list, field: RefField(arr_f) });
        a.op(Opcode::GetArray { dst: el, array: raw, index: i });
        a.op(Opcode::Incr { dst: i });
        a.op(Opcode::UnsafeCast { dst: p, src: el });
        a.jnull(p, next);
        a.op(Opcode::Field { dst: uid, obj: p, field: RefField(peer_uid_f) });
        a.jeq(uid, me, next);
        a.op(Opcode::Field { dst: held, obj: p, field: held_by });
        // someone who says nothing: the packet stays what it would be
        a.jeq(held, zero, done);
        a.jeq(any, zero, take);
        a.jsgte(held, oldest, next);
        a.place(take);
        a.op(Opcode::Mov { dst: oldest, src: held });
        a.op(Opcode::Mov { dst: any, src: one });
        a.jalways(next);
        a.place(seen);
        a.jeq(any, zero, done);
        // (kept one more than said) the frames from it to this one, it included
        a.op(Opcode::Sub { dst: oldest, a: oldest, b: one });
        a.op(Opcode::Int { dst: k, ptr: back });
        a.op(Opcode::Sub { dst: want, a: frame, b: k });
        a.op(Opcode::Sub { dst: want, a: want, b: oldest });
        a.op(Opcode::Add { dst: want, a: want, b: one });
        // at least the frames the input delay leaves unconfirmed, at most ROLLBACK_ACK_MOST_FRAMES
        // (or the prediction limit's worth, if that is more)
        a.op(Opcode::GetGlobal { dst: c, global: config });
        a.op(Opcode::Field { dst: n, obj: c, field: net });
        a.op(Opcode::NullCheck { reg: n });
        a.op(Opcode::Field { dst: high, obj: n, field: most });
        a.op(Opcode::GetGlobal { dst: l, global: lobby });
        a.op(Opcode::Field { dst: low, obj: l, field: delay });
        a.op(Opcode::Add { dst: high, a: high, b: low });
        a.op(Opcode::Int { dst: k, ptr: most_i });
        a.jsgte(high, k, capped);
        a.op(Opcode::Mov { dst: high, src: k });
        a.place(capped);
        a.op(Opcode::Add { dst: low, a: low, b: one });
        a.jsgte(want, low, above);
        a.op(Opcode::Mov { dst: want, src: low });
        a.place(above);
        a.jsgte(high, want, below);
        a.op(Opcode::Mov { dst: want, src: high });
        a.place(below);
        a.op(Opcode::Mov { dst: limit, src: want });
        a.place(done);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }
    Ok(())
}

/// The match keeps in step with the other players all the time. The game works out how far
/// behind them this side is, and catches up, only once it has stopped to wait for them; this
/// works it out on every tick, so a drift is caught up while it is small (the game's own nudge
/// to the frame rate) instead of at the prediction limit. The game paces how often it acts on
/// it. Only when this side runs, not what a frame computes, changes.
fn inject_rollback_time_sync(code: &mut Bytecode) -> anyhow::Result<()> {
    let class = "pxf.core.RollbackNetworkMatch";
    let sync = require_fn(code, "peerTimeSync", Some("pxf.core.NetworkMatch"))?;
    let fx = require_fn(code, "rollbackInputChecks", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.rollbackInputChecks has no body"))?;
    let f = &mut code.functions[fidx];
    // called as the game calls it when it waits
    let dst = f.ops.iter().find_map(|op| match op {
        Opcode::Call1 { dst, fun, arg0 } if fun.0 == sync && arg0.0 == 0 => Some(*dst),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the match does not keep in step here"))?;
    insert_ops_at(f, 0, vec![Opcode::Call1 { dst, fun: hlbc::types::RefFun(sync), arg0: Reg(0) }])?;
    Ok(())
}

/// Test aid (`PEPTIDE_ROLLBACK_RESEND_LOG=1`): the game's console gets an `RBRESEND` line each time
/// an online match asks the other side for inputs it is missing, so a real match shows how often
/// it stalls and for how long (one line a stall that the first ask ends, one more for each ask
/// after it).
fn inject_rollback_resend_log(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefFun, RefGlobal};
    let class = "pxf.client.ALobbyClient";
    let timer_f = require_field(code, class, "m_resendTimer")?;
    let say = require_fn(code, "error", Some("pxf.core.$Tildebugger"))?;
    let (flag_t, ret_t) = (fn_arg_type(code, say, 1)?, fn_ret_type(code, say)?);
    let line = add_string_const(code, "RBRESEND asked for missing inputs");
    let fx = require_fn(code, "checkResend", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.checkResend has no body"))?;
    let f = &mut code.functions[fidx];
    // where the check starts its count over after asking: a number put in a register, then stored
    let restart = f.ops.windows(2).position(|w| match w {
        [Opcode::GetThis { dst, .. } | Opcode::Int { dst, .. }, Opcode::SetThis { field, src }] => field.0 == timer_f && dst == src,
        _ => false,
    }).ok_or_else(|| anyhow::anyhow!("the check does not start its count over the way it did"))?;
    let base = add_regs(f, &[ty::string(), flag_t, ret_t]);
    let (text, flag, out) = (Reg(base), Reg(base + 1), Reg(base + 2));
    insert_ops_at(f, restart, vec![
        Opcode::GetGlobal { dst: text, global: RefGlobal(line) },
        Opcode::Null { dst: flag },
        Opcode::Call2 { dst: out, fun: RefFun(say), arg0: text, arg1: flag },
    ])?;
    Ok(())
}

/// Test aid (`PEPTIDE_ROLLBACK_SIM_RANDOM=1`): the local match that rolls back confirms its
/// frames a random distance behind, as the game's own stress test has it do, so inputs arrive
/// late the way they do online. Out of the box it confirms in step, a set number of frames at a
/// time, and nothing ever arrives after the frame it is for.
fn inject_rollback_sim_random(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefInt};
    let class = "pxf.core.SimulatedRollbackNetworkMatch";
    let statics = "pxf.core.$SimulatedRollbackNetworkMatch";
    let statics_t = require_type(code, statics)?;
    let rate_f = require_field(code, statics, "CONFIRM_FRAME_RATE")?;
    let fi = |code: &Bytecode, name: &str| -> anyhow::Result<usize> {
        let fx = require_fn(code, name, Some(class))?;
        function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.{name} has no body"))
    };
    let g = {
        let f = &code.functions[fi(code, "rollbackInputChecks")?];
        f.ops.iter().find_map(|op| match op {
            Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == statics_t => Some(*global),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the local match's settings are not reached"))?
    };
    let minus_one = RefInt(add_int(code, -1));
    let tick = fi(code, "processTick")?;
    let f = &mut code.functions[tick];
    let base = add_regs(f, &[statics_t, ty::int()]);
    let (st, r) = (Reg(base), Reg(base + 1));
    insert_ops_front(f, vec![
        Opcode::GetGlobal { dst: st, global: g },
        Opcode::Int { dst: r, ptr: minus_one },
        Opcode::SetField { obj: st, field: RefField(rate_f), src: r },
    ]);
    Ok(())
}

/// Test aid (`PEPTIDE_ROLLBACK_SIM_STALL=1`, with the random confirm above): the local match that
/// rolls back can be made to wait for inputs that do not come, the way an online one does when
/// the other side falls silent. Writing a count to the match field this patch reads (named in
/// docs/ENGINE_INTERNALS.local.md) from `e` holds
/// every confirmation back for that many passes of the match; the match runs on to its
/// prediction limit and stands still there until the count runs out.
fn inject_rollback_sim_stall(code: &mut Bytecode) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefInt};
    let class = "pxf.core.SimulatedRollbackNetworkMatch";
    let statics = "pxf.core.$SimulatedRollbackNetworkMatch";
    let statics_t = require_type(code, statics)?;
    let rate_f = require_field(code, statics, "CONFIRM_FRAME_RATE")?;
    let count_f = require_field(code, class, "popStateTime")?;
    let never = RefInt(add_int(code, 1 << 20));
    let random = RefInt(add_int(code, -1));
    let zero = RefInt(add_int(code, 0));
    let fx = require_fn(code, "rollbackInputChecks", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.rollbackInputChecks has no body"))?;
    let f = &mut code.functions[fidx];
    let g = f.ops.iter().find_map(|op| match op {
        Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == statics_t => Some(*global),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the local match's settings are not reached"))?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (st, left, left_f, none, rate) = (a.reg(statics_t), a.reg(ty::int()), a.reg(ty::float()), a.reg(ty::int()), a.reg(ty::int()));
    let (running, held) = (a.label(), a.label());
    a.op(Opcode::Field { dst: left_f, obj: Reg(0), field: RefField(count_f) });
    a.op(Opcode::ToInt { dst: left, src: left_f });
    a.op(Opcode::Int { dst: none, ptr: zero });
    a.jsgte(none, left, running);
    a.op(Opcode::Decr { dst: left });
    a.op(Opcode::ToSFloat { dst: left_f, src: left });
    a.op(Opcode::SetField { obj: Reg(0), field: RefField(count_f), src: left_f });
    a.op(Opcode::GetGlobal { dst: st, global: g });
    a.op(Opcode::Int { dst: rate, ptr: never });
    a.op(Opcode::SetField { obj: st, field: RefField(rate_f), src: rate });
    a.jalways(held);
    a.place(running);
    // no count: confirmations come at random again (no tick runs while the match waits, so
    // the random confirm's own write would never undo the hold)
    a.op(Opcode::GetGlobal { dst: st, global: g });
    a.op(Opcode::Int { dst: rate, ptr: random });
    a.op(Opcode::SetField { obj: st, field: RefField(rate_f), src: rate });
    a.place(held);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_front(f, ops);
    Ok(())
}

/// The controls a session injects (`hold`, `press`, `seq`) are remembered per frame, so a frame
/// that is replayed gets the controls it was first simulated with.
///
/// The injection applies one live value inside the simulation. A real input reaches the match
/// through its frame record, and a replayed frame reads that record again; an injected one had no
/// record, so a replayed frame took whatever was being injected at the time of the replay. In a
/// match that rolls back, that made a replay differ from the first run for a reason no real
/// input has. With the rollback option on, the first run of a frame notes the injected controls
/// and a replay of it uses the note.
fn inject_rollback_input_memory(code: &mut Bytecode, g_tab: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let (t_int, t_bool, t_void, t_dyn) = (ty::int(), ty::boolean(), ty::void(), ty::dynamic());
    let fighter = "pxf.entity.Character";
    let (match_f, match_t) = field_and_type(code, fighter, "match")?;
    let frame_f = find_field(code, match_t, "elapsedFrames").ok_or_else(|| anyhow::anyhow!("a match counts no frames"))?;
    let replaying_f = find_field(code, match_t, "subFrameTick").ok_or_else(|| anyhow::anyhow!("a match has no replay flag"))?;
    let tab = "haxe.ds.IntMap";
    let tab_t = require_type(code, tab)?;
    let tab_new = require_fn(code, "__constructor__", Some("haxe.ds.$IntMap"))?;
    let (tab_set, tab_get) = (require_fn(code, "set", Some(tab))?, require_fn(code, "get", Some(tab))?);
    let fx = require_fn(code, "updateGameInput", Some(fighter))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no input update"))?;
    let (i255, i6, i_slot) = (RefInt(add_int(code, 255)), RefInt(add_int(code, 6)), RefInt(add_int(code, SKIP_INJECTED)));
    let f = &mut code.functions[fi];
    // the injected controls are the first integer the update reads off a global
    let (at, mask) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
        Opcode::GetGlobal { dst, .. } if f.regs[dst.0 as usize].0 == t_int => Some((i + 1, *dst)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the input update injects nothing"))?;
    let g_tab = RefGlobal(g_tab);
    let mut a = Asm::new(f.regs.len() as u32);
    let (m, v, mt, fr, key, t, rep, got, boxed) = (a.reg(tab_t), a.reg(t_void), a.reg(match_t), a.reg(t_int), a.reg(t_int),
        a.reg(t_int), a.reg(t_bool), a.reg(t_dyn), a.reg(t_dyn));
    let (end, have, store) = (a.label(), a.label(), a.label());
    a.op(Opcode::Field { dst: mt, obj: Reg(0), field: RefField(match_f) });
    a.jnull(mt, end);
    a.op(Opcode::GetGlobal { dst: m, global: g_tab });
    a.jnotnull(m, have);
    a.op(Opcode::New { dst: m });
    a.op(Opcode::Call1 { dst: v, fun: RefFun(tab_new), arg0: m });
    a.op(Opcode::SetGlobal { global: g_tab, src: m });
    a.place(have);
    a.op(Opcode::Field { dst: fr, obj: mt, field: RefField(frame_f) });
    a.op(Opcode::Int { dst: t, ptr: i255 });
    a.op(Opcode::And { dst: key, a: fr, b: t });
    a.op(Opcode::Int { dst: t, ptr: i6 });
    a.op(Opcode::Shl { dst: key, a: key, b: t });
    a.op(Opcode::Int { dst: t, ptr: i_slot });
    a.op(Opcode::Add { dst: key, a: key, b: t });
    a.op(Opcode::Field { dst: rep, obj: mt, field: RefField(replaying_f) });
    a.jfalse(rep, store);
    a.op(Opcode::Call2 { dst: got, fun: RefFun(tab_get), arg0: m, arg1: key });
    a.jnull(got, end);
    a.op(Opcode::SafeCast { dst: mask, src: got });
    a.jalways(end);
    a.place(store);
    a.op(Opcode::ToDyn { dst: boxed, src: mask });
    a.op(Opcode::Call3 { dst: v, fun: RefFun(tab_set), arg0: m, arg1: key, arg2: boxed });
    a.place(end);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, at, ops)?;
    Ok(())
}

// keys of the skip's table. per frame (the frame's low 8 bits, shifted by 6): the four input
// words each player was simulated with at `player * 8 + word`, the state checksum after the
// frame at SUM, and a copy of it at KEEP while a verify run replays. below zero: counters.
const SKIP_SUM: i32 = 56;
const SKIP_KEEP: i32 = 57;
const SKIP_INJECTED: i32 = 58;  // the controls a session injected on the frame
const SKIP_DUMP: i32 = 59;      // dump builds: the engine's frame dump after the frame
const SKIP_DUMP_KEEP: i32 = 60; // dump builds: a copy of it while an audit replays
const SKIP_COUNT: i32 = -2;     // rollbacks skipped
const SKIP_BAD: i32 = -3;       // verify: frames whose replay differed
const SKIP_FROM: i32 = -4;      // verify: first frame being checked, while a check is open
const SKIP_TO: i32 = -5;        // verify: last frame being checked
const SKIP_CHECKED: i32 = -6;   // verify: rollbacks checked
const SKIP_LATE: i32 = -9;      // audit: rollbacks that started from too new a state
const SKIP_TOP: i32 = -7;       // the frame of the newest saved state
const SKIP_DEPTH: i32 = -8;     // how many states are saved

/// One rollback match class: when frames are confirmed and every input the match already
/// simulated with is the input a replay would use, the rollback is not taken.
///
/// **what a rollback is for.** The match simulates ahead of the inputs it has, guessing the
/// remote player's. When real inputs arrive it restores the state it saved at the last confirmed
/// frame, simulates forward again with what it now knows, and saves the state at the new
/// confirmed frame. It does this whenever a frame is newly confirmed, right or wrong.
///
/// **when it is skipped.** Every tick notes the inputs each player was simulated with. On a
/// confirmation, the inputs a replay WOULD feed are worked out for every frame from the first
/// newly confirmed one to the current one, by the same rule the engine's tick uses, and compared
/// with the noted ones. All equal means the replay would reproduce the state the match is
/// already in, so nothing is restored, replayed or saved. Anything else (a difference, a frame
/// or input that can't be read) takes the engine's own rollback untouched.
///
/// **what the rollback also did, and still has to happen.** Two things:
/// - it recorded each confirmed frame's state checksum, which the other side compares. Every
///   tick notes its checksum too, and a skip records the noted ones for the frames it confirms:
///   the same values, at the same moment.
/// - it moved the saved state up to the confirmed frame. A skip leaves it where it was, so a
///   later rollback would replay from further back. That is correct (those frames are confirmed,
///   and replay with their real inputs) but longer. So once the newest saved state is `cap`
///   confirmed frames behind, the skip saves ANOTHER state, of the match as it stands. That one
///   is ahead of the confirmed frame, so it is a guess too: it can be rolled back to only once
///   every frame up to it has been confirmed, and that holds exactly when every confirmation
///   since was skipped, because one that is not skipped takes the rollback below and throws the
///   state away.
///
/// **a rollback, with states saved ahead.** The engine restores the newest saved state. If that
/// one is past the frame the rollback has to start from (the last frame confirmed before this
/// confirmation; or, when every guess was right and the rollback is only being taken to make
/// room, the newly confirmed frame), the next one down is restored instead, and so on. The rest
/// are dropped with the engine's own call for that, and the replay saves the confirmed frame's
/// state as it always did, leaving one. The engine's replay records checksums for as many frames
/// as were newly confirmed; it may now start further back, so the count is set from where the
/// restored state actually is. At most `states` are kept; with no room for another, the rollback
/// is taken.
///
/// Only the mode that keeps a single saved state is touched (the one in use); the mode that
/// saves every frame runs as it did. The engine-side detail is in docs/ENGINE_INTERNALS.local.md.
fn inject_rollback_skip_replay(code: &mut Bytecode, class: &str, g_tab: usize, opts: &SkipOpts) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt, Type};
    let online = class == "pxf.core.RollbackNetworkMatch";
    let (t_int, t_bool, t_void, t_dyn) = (ty::int(), ty::boolean(), ty::void(), ty::dynamic());
    let class_t = require_type(code, class)?;
    let this_field = |code: &Bytecode, name: &str| find_field(code, class_t, name)
        .ok_or_else(|| anyhow::anyhow!("{class} has no {name}"));
    let (f_confirm, f_replaying, f_players, f_count) = (this_field(code, "confirmFrame")?,
        this_field(code, "subFrameTick")?, this_field(code, "players")?, this_field(code, "rollbackCount")?);
    let f_bench = this_field(code, "benchmarkEnabled")?;
    // two of the match's own statistics, which the single-state mode never writes, carry the
    // skip's counts so a session can read them: skips taken (or, verifying, rollbacks checked)
    // and, verifying, the frames that differed
    let (f_stat_count, f_stat_bad) = (this_field(code, "flushStatesCount")?, this_field(code, "flushStatesTime")?);
    // (auditing: rollbacks that started from a state past the frame they had to start from)
    let f_stat_late = this_field(code, "popStateTime")?;
    let (f_stat_age, f_now) = (this_field(code, "pushStateTime")?, this_field(code, "elapsedFrames")?);
    {
        let o = code.types[class_t].get_type_obj().ok_or_else(|| anyhow::anyhow!("{class} is not a class"))?;
        if o.fields[f_stat_count].t.0 != t_int || o.fields[f_stat_bad].t.0 != ty::float() {
            anyhow::bail!("the statistics are not a count and a time");
        }
    }
    let players_t = code.types[class_t].get_type_obj().map(|o| o.fields[f_players].t.0)
        .ok_or_else(|| anyhow::anyhow!("{class} is not a class"))?;
    let (arr_len_f, arr_arr_f) = (0usize, 1usize);
    let arr_bytes_t = code.types[players_t].get_type_obj().and_then(|o| o.fields.get(arr_arr_f)).map(|f| f.t.0)
        .ok_or_else(|| anyhow::anyhow!("the player list is not an array"))?;

    let tab = "haxe.ds.IntMap";
    let tab_t = require_type(code, tab)?;
    let tab_new = require_fn(code, "__constructor__", Some("haxe.ds.$IntMap"))?;
    let (tab_set, tab_get) = (require_fn(code, "set", Some(tab))?, require_fn(code, "get", Some(tab))?);

    let stream = "pxf.net.PlayerDataSyncStream";
    let stream_t = require_type(code, stream)?;
    let group = "pxf.net.DataFrameGroup";
    let group_t = require_type(code, group)?;
    let frame = "pxf.net.DataFrame";
    let frame_t = require_type(code, frame)?;
    let get_group = require_fn(code, "getDataFrameGroup", Some(stream))?;
    let get_frame = require_fn(code, "getDataFrameFor", Some(group))?;
    let words = ["buttons", "flags", "leftStickAxes", "rightStickAxes"];
    let mut frame_word = [0usize; 4];
    for (k, w) in words.iter().enumerate() {
        let (f, t) = field_and_type(code, frame, w)?;
        if t != t_int { anyhow::bail!("an input word is not an integer") }
        frame_word[k] = f;
    }
    let controls = "pxf.input.ControlsObject";
    let controls_t = require_type(code, controls)?;
    let feed = "pxf.components.InputFeed";
    let feed_process = require_fn(code, "process", Some(feed))?;
    let feed_controls = require_fn(code, "get_rawHeldControls", Some(feed))?;
    let (ctl_buttons, ctl_flags) = (field_and_type(code, controls, "buttons")?, field_and_type(code, controls, "flags")?);
    let (ctl_left, ctl_right) = (require_fn(code, "get_leftStickAxes", Some(controls))?,
        require_fn(code, "get_rightStickAxes", Some(controls))?);
    if ctl_buttons.1 != t_int || ctl_flags.1 != t_int || fn_ret_type(code, ctl_left)? != t_int || fn_ret_type(code, ctl_right)? != t_int {
        anyhow::bail!("a held control is not an integer");
    }
    let checksum = require_fn(code, "getDesyncInteger", Some("pxf.core.NetworkMatch"))?;
    let log_checksum = find_fn(code, "logDesyncValue", Some(class))
        .or_else(|| find_fn(code, "logDesyncValue", Some("pxf.core.NetworkMatch")))
        .ok_or_else(|| anyhow::anyhow!("no checksum log"))?;
    let base_tick = require_fn(code, "processTick", Some("pxf.core.Match"))?;
    let pop_state = require_fn(code, "popState", Some(class))?;
    let (push_state, flush_states) = (require_fn(code, "pushState", Some(class))?, require_fn(code, "flushStates", Some(class))?);
    let measure_push = require_fn(code, "push", Some("pxf.util.FnMeasure"))?;
    let fun = |code: &Bytecode, name: &str| -> anyhow::Result<usize> {
        let fx = require_fn(code, name, Some(class))?;
        function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.{name} has no body"))
    };
    let (tick_fi, checks_fi) = (fun(code, "processTick")?, fun(code, "rollbackInputChecks")?);
    // the frame counter the rollback goes by: the one the tick reads to pick the frame's inputs
    let f_cur = {
        let f = &code.functions[tick_fi];
        let first_group = f.ops.iter().position(|op| matches!(op, Opcode::Call2 { fun, .. } if fun.0 == get_group))
            .ok_or_else(|| anyhow::anyhow!("the tick reads no frame"))?;
        f.ops[..first_group].iter().rev().find_map(|op| match op {
            Opcode::GetThis { dst, field } if f.regs[dst.0 as usize].0 == t_int => Some(field.0),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick counts no frames"))?
    };

    // the value an input word holds when no input was stored: the first thing the engine's own
    // "was the guess right" test compares
    let no_input = {
        let fx = require_fn(code, "predicted", Some(frame))?;
        let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no guess test"))?;
        code.functions[fi].ops.iter().find_map(|op| match op { Opcode::Int { ptr, .. } => Some(*ptr), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the guess test compares nothing"))?
    };
    // read off the engine's tick: the flags an absent input is given, the register holding the
    // player's number, and how the frame stream and the local player's number are reached
    let (default_flags, tick_player, tick_feed, process_at) = {
        let f = &code.functions[tick_fi];
        let is_type = |r: Reg, name: &str| type_name_of(code, f.regs[r.0 as usize]) == Some(name);
        let default_flags = f.ops.windows(2).find_map(|w| match (&w[0], &w[1]) {
            (Opcode::GetGlobal { dst, global }, Opcode::Field { obj, field, .. })
                if dst == obj && is_type(*dst, "pxf.input.devices.$Device") => Some((*global, *field, f.regs[dst.0 as usize].0)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick gives an absent input no flags"))?;
        let (process_at, tick_feed) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Call1 { fun, arg0, .. } if fun.0 == feed_process => Some((i, *arg0)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick feeds no input"))?;
        if f.ops.iter().filter(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == feed_process)).count() != 1 {
            anyhow::bail!("the tick feeds input in more than one place");
        }
        let tick_player = f.ops[..process_at].iter().find_map(|op| match op {
            Opcode::Call2 { fun, arg1, .. } if fun.0 == get_frame => Some(*arg1),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick reads no player's frame"))?;
        // (the feed register holds a subclass of the feed; its own type is not checked by name)
        if f.regs[tick_player.0 as usize].0 != t_int || code.types[f.regs[tick_feed.0 as usize].0].get_type_obj().is_none() {
            anyhow::bail!("the tick's player and feed are not what they should be");
        }
        (default_flags, tick_player, tick_feed, process_at)
    };
    // online, the stream and the local player's number hang off the lobby's client
    let lobby = if online {
        let f = &code.functions[tick_fi];
        let client_t = require_type(code, "pxf.client.ALobbyClient")?;
        let (g, lobby_t) = f.ops.iter().find_map(|op| match op {
            Opcode::GetGlobal { dst, global } if type_name_of(code, f.regs[dst.0 as usize]) == Some("pxf.controllers.$LobbyController") =>
                Some((*global, f.regs[dst.0 as usize].0)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick reaches no lobby"))?;
        let client_f = find_field(code, lobby_t, "client").ok_or_else(|| anyhow::anyhow!("the lobby has no client"))?;
        Some((g, lobby_t, client_f, client_t, require_fn(code, "get_PlayerSyncStream", Some("pxf.client.ALobbyClient"))?,
            require_fn(code, "get_PlayerSlotIndex", Some("pxf.client.ALobbyClient"))?))
    } else { None };
    let sim_stream_f = if online { 0 } else { this_field(code, "_simulatedRollbackDataSyncStream")? };

    let int = |code: &mut Bytecode, v: i32| RefInt(add_int(code, v));
    let (i0, i1, i3, i6, i8, i255) = (int(code, 0), int(code, 1), int(code, 3), int(code, 6), int(code, 8), int(code, 255));
    let (i_sum, i_keep, i_cap, i_far) = (int(code, SKIP_SUM), int(code, SKIP_KEEP), int(code, opts.cap), int(code, 200));
    let (i_count, i_bad, i_from, i_to, i_checked) = (int(code, SKIP_COUNT), int(code, SKIP_BAD),
        int(code, SKIP_FROM), int(code, SKIP_TO), int(code, SKIP_CHECKED));
    let i_late = int(code, SKIP_LATE);
    // audit: how many states the open rollback restored, and the differing frames of the
    // rollbacks that restored more than one (read back as thousands in the too-new count)
    let (i_pops, i_bad_multi, i1000) = (int(code, -10), int(code, -11), int(code, 1000));
    let (i_dump, i_dump_keep) = (int(code, SKIP_DUMP), int(code, SKIP_DUMP_KEEP));
    let frame_dump = require_fn(code, "getFrameDump", Some("pxf.core.Match"))?;
    let say = require_fn(code, "error", Some("pxf.core.$Tildebugger"))?;
    let say_flag_t = fn_arg_type(code, say, 1)?;
    let str_add = require_fn(code, "__add__", Some("$String"))?;
    let (was_g, now_g) = if opts.dump {
        (add_string_const(code, "RBDIFF skip left: "), add_string_const(code, "RBDIFF replay left: "))
    } else { (0, 0) };
    let (i_top, i_depth, i_states) = (int(code, SKIP_TOP), int(code, SKIP_DEPTH), int(code, opts.states));
    if code.ints[i1.0] != 1 { anyhow::bail!("no one") }
    let g_tab = RefGlobal(g_tab);

    // small pieces every block below is built from
    struct K { m: Reg, key: Reg, boxed: Reg, v: Reg, t1: Reg, t2: Reg, got: Reg }
    let consts = move |a: &mut Asm| K { m: a.reg(tab_t), key: a.reg(t_int), boxed: a.reg(t_dyn), v: a.reg(t_void),
        t1: a.reg(t_int), t2: a.reg(t_int), got: a.reg(t_dyn) };
    // key = ((frame & 255) << 6) + slot, slot a register
    let key_of = move |a: &mut Asm, k: &K, frame: Reg, slot: Reg| {
        a.op(Opcode::Int { dst: k.t1, ptr: i255 });
        a.op(Opcode::And { dst: k.key, a: frame, b: k.t1 });
        a.op(Opcode::Int { dst: k.t1, ptr: i6 });
        a.op(Opcode::Shl { dst: k.key, a: k.key, b: k.t1 });
        a.op(Opcode::Add { dst: k.key, a: k.key, b: slot });
    };
    let put = move |a: &mut Asm, k: &K, value: Reg| {
        a.op(Opcode::ToDyn { dst: k.boxed, src: value });
        a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.boxed });
    };
    let get = move |a: &mut Asm, k: &K| a.op(Opcode::Call2 { dst: k.got, fun: RefFun(tab_get), arg0: k.m, arg1: k.key });
    // counter at a constant key += 1
    let bump = move |a: &mut Asm, k: &K, at: RefInt| {
        let have = a.label();
        a.op(Opcode::Int { dst: k.key, ptr: at });
        get(a, k);
        a.op(Opcode::Int { dst: k.t2, ptr: i0 });
        a.jnull(k.got, have);
        a.op(Opcode::SafeCast { dst: k.t2, src: k.got });
        a.place(have);
        a.op(Opcode::Incr { dst: k.t2 });
        put(a, k, k.t2);
    };

    // the saved objects the match holds outside its tree (timers and the like). the engine
    // restores one of these only if it was marked when a state was saved, and it marks them
    // only at a confirmed frame; a state saved ahead has to do that marking itself (see the
    // local notes)
    let (f_reg, list_t) = field_and_type(code, class, "m_additionalSerializables")?;
    let node = "pxf.util.DLinkedListNode";
    let node_t = require_type(code, node)?;
    let f_first = find_field(code, list_t, "first").ok_or_else(|| anyhow::anyhow!("the list has no first"))?;
    let (f_value, value_t) = field_and_type(code, node, "value")?;
    let (f_next, _) = field_and_type(code, node, "next")?;
    // (the objects the match ticks, fighters and what they spawn among them, carry the same
    // mark and are dropped at a restore the same way: they are walked too)
    let held_t = fn_arg_type(code, require_fn(code, "registerSerializable", Some("pxf.core.Match"))?, 1)?;
    let ticked_t = fn_arg_type(code, require_fn(code, "snapshotTickables", Some("pxf.core.Match"))?, 1)?;
    let marks = |vt: usize| -> anyhow::Result<[usize; 4]> {
        let held = |name: &str| -> anyhow::Result<usize> {
            match code.types.get(vt) {
                Some(Type::Virtual { fields }) => fields.iter().position(|f| s(code, f.name) == name)
                    .ok_or_else(|| anyhow::anyhow!("a saved object has no {name}")),
                _ => anyhow::bail!("a saved object is not a field list in this build"),
            }
        };
        Ok([held("get_disposed")?, held("get_staled")?, held("stable")?, held("initFrame")?])
    };
    let (held_m, ticked_m) = (marks(held_t)?, marks(ticked_t)?);
    let (f_stack, stack_t) = field_and_type(code, class, "tickStack")?;
    // the lists the engine itself visits when it saves what it ticks
    let stack_lists: Vec<usize> = {
        let fx = require_fn(code, "invoke", Some("pxf.core.TickStack"))?;
        let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("the ticked objects are not visited"))?;
        let f = &code.functions[fi];
        f.ops.iter().filter_map(|op| match op {
            Opcode::GetThis { dst, field } if f.regs[dst.0 as usize].0 == list_t => Some(field.0),
            _ => None,
        }).collect()
    };
    if stack_lists.is_empty() {
        anyhow::bail!("the ticked objects are in no list");
    }
    // every saved object still in play: marked (`after` none), or unmarked if made after `after`
    let mark_saved = move |a: &mut Asm, after: Option<Reg>| {
        let stack = a.reg(stack_t);
        let mut lists: Vec<(Option<usize>, usize, [usize; 4])> = vec![(None, f_reg, held_m)];
        lists.extend(stack_lists.iter().map(|l| (Some(*l), ticked_t, ticked_m)));
        for (in_stack, vt_or_field, [h_gone, h_staled, h_stable, h_made]) in lists {
            let vt = if in_stack.is_some() { vt_or_field } else { held_t };
            let (list, nd, nx, val, v, b, made) = (a.reg(list_t), a.reg(node_t), a.reg(node_t), a.reg(value_t),
                a.reg(vt), a.reg(t_bool), a.reg(t_int));
            let (lp, next, end) = (a.label(), a.label(), a.label());
            match in_stack {
                None => a.op(Opcode::GetThis { dst: list, field: RefField(vt_or_field) }),
                Some(l) => {
                    a.op(Opcode::GetThis { dst: stack, field: RefField(f_stack) });
                    a.jnull(stack, end);
                    a.op(Opcode::Field { dst: list, obj: stack, field: RefField(l) });
                }
            }
            a.jnull(list, end);
            a.op(Opcode::Field { dst: nd, obj: list, field: RefField(f_first) });
            a.place_loop(lp);
            a.jnull(nd, end);
            a.op(Opcode::Field { dst: val, obj: nd, field: RefField(f_value) });
            a.op(Opcode::ToVirtual { dst: v, src: val });
            a.jnull(v, next);
            a.op(Opcode::CallMethod { dst: b, field: RefField(h_gone), args: vec![v] });
            a.jtrue(b, next);
            a.op(Opcode::CallMethod { dst: b, field: RefField(h_staled), args: vec![v] });
            a.jtrue(b, next);
            match after {
                None => a.op(Opcode::Bool { dst: b, value: hlbc::types::ValBool(true) }),
                Some(frame) => {
                    a.op(Opcode::Field { dst: made, obj: v, field: RefField(h_made) });
                    a.jsgte(frame, made, next);
                    a.op(Opcode::Bool { dst: b, value: hlbc::types::ValBool(false) });
                }
            }
            a.op(Opcode::SetField { obj: v, field: RefField(h_stable), src: b });
            a.place(next);
            a.op(Opcode::Field { dst: nx, obj: nd, field: RefField(f_next) });
            a.op(Opcode::Mov { dst: nd, src: nx });
            a.jalways(lp);
            a.place(end);
        }
    };
    // key of the frame of the saved state at a level (1 = oldest)
    let i_level = int(code, -20);
    let level_key = move |a: &mut Asm, k: &K, level: Reg| {
        a.op(Opcode::Int { dst: k.key, ptr: i_level });
        a.op(Opcode::Sub { dst: k.key, a: k.key, b: level });
    };

    // ---- a tick starts: the table exists ----
    {
        let f = &mut code.functions[tick_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, v) = (a.reg(tab_t), a.reg(t_void));
        let have = a.label();
        a.op(Opcode::GetGlobal { dst: m, global: g_tab });
        a.jnotnull(m, have);
        a.op(Opcode::New { dst: m });
        a.op(Opcode::Call1 { dst: v, fun: RefFun(tab_new), arg0: m });
        a.op(Opcode::SetGlobal { global: g_tab, src: m });
        a.place(have);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    // (the front insert moved everything after it)
    let front = code.functions[tick_fi].ops.iter().position(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == feed_process))
        .ok_or_else(|| anyhow::anyhow!("the tick feeds no input"))? - process_at;

    // ---- the tick has simulated a frame: note the state checksum it left ----
    {
        let f = &mut code.functions[tick_fi];
        let at = f.ops.iter().position(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == base_tick))
            .ok_or_else(|| anyhow::anyhow!("the tick simulates nothing"))? + 1;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (fr, slot, sum) = (a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let end = a.label();
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, end);
        a.op(Opcode::GetThis { dst: fr, field: RefField(f_cur) });
        a.op(Opcode::Int { dst: slot, ptr: i_sum });
        key_of(&mut a, &k, fr, slot);
        a.op(Opcode::Call1 { dst: sum, fun: RefFun(checksum), arg0: Reg(0) });
        put(&mut a, &k, sum);
        if opts.dump {
            let (text, boxed) = (a.reg(ty::string()), a.reg(t_dyn));
            a.op(Opcode::Int { dst: slot, ptr: i_dump });
            key_of(&mut a, &k, fr, slot);
            a.op(Opcode::Call1 { dst: text, fun: RefFun(frame_dump), arg0: Reg(0) });
            // (a string is an object already: boxing it would wrap it a second time)
            a.op(Opcode::UnsafeCast { dst: boxed, src: text });
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: boxed });
        }
        // a match's first frame is where the engine saves its first state: one state, at frame one
        let (replaying, one) = (a.reg(t_bool), a.reg(t_int));
        a.op(Opcode::GetThis { dst: replaying, field: RefField(f_replaying) });
        a.jtrue(replaying, end);
        a.op(Opcode::Int { dst: one, ptr: i1 });
        a.jnoteq(fr, one, end);
        a.op(Opcode::Int { dst: k.key, ptr: i_top });
        put(&mut a, &k, one);
        a.op(Opcode::Int { dst: k.key, ptr: i_depth });
        put(&mut a, &k, one);
        level_key(&mut a, &k, one);
        put(&mut a, &k, one);
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- the tick is about to feed a player's input: note the four words it holds ----
    {
        let f = &mut code.functions[tick_fi];
        let at = process_at + front;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (fr, slot, word, ctl) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(controls_t));
        let end = a.label();
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, end);
        a.jnull(tick_feed, end);
        a.op(Opcode::Call1 { dst: ctl, fun: RefFun(feed_controls), arg0: tick_feed });
        a.jnull(ctl, end);
        // the frame being simulated is the one after the current
        a.op(Opcode::GetThis { dst: fr, field: RefField(f_cur) });
        a.op(Opcode::Incr { dst: fr });
        a.op(Opcode::Int { dst: k.t2, ptr: i3 });
        a.op(Opcode::Shl { dst: slot, a: tick_player, b: k.t2 });
        for w in 0..4 {
            match w {
                0 => a.op(Opcode::Field { dst: word, obj: ctl, field: RefField(ctl_buttons.0) }),
                1 => a.op(Opcode::Field { dst: word, obj: ctl, field: RefField(ctl_flags.0) }),
                2 => a.op(Opcode::Call1 { dst: word, fun: RefFun(ctl_left), arg0: ctl }),
                _ => a.op(Opcode::Call1 { dst: word, fun: RefFun(ctl_right), arg0: ctl }),
            }
            key_of(&mut a, &k, fr, slot);
            put(&mut a, &k, word);
            a.op(Opcode::Incr { dst: slot });
        }
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- the rollback decision ----
    // the count of newly confirmed frames: the one register the replay counts down
    let newly = {
        let f = &code.functions[checks_fi];
        let mut decrs = f.ops.iter().filter_map(|op| match op { Opcode::Decr { dst } => Some(*dst), _ => None });
        let r = decrs.next().ok_or_else(|| anyhow::anyhow!("the replay counts nothing down"))?;
        if decrs.next().is_some() || f.regs[r.0 as usize].0 != t_int { anyhow::bail!("the replay's count is unclear") }
        r
    };
    // where the single-state mode's rollback begins: the branch taken when the every-frame flag is off
    let single_at = {
        let f = &code.functions[checks_fi];
        f.ops.windows(2).enumerate().find_map(|(i, w)| match (&w[0], &w[1]) {
            (Opcode::Field { dst, obj, field }, Opcode::JFalse { cond, offset }) if dst == cond => {
                let named = match &code.types[f.regs[obj.0 as usize].0] {
                    Type::Virtual { fields } => fields.get(field.0).map(|x| s(code, x.name)),
                    _ => None,
                };
                (named == Some("minimizeRollbackCatchup")).then_some((i as i32 + 2 + offset) as usize)
            }
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the rollback has one mode only"))?
    };
    let replay_end = |f: &hlbc::types::Function| f.ops.iter().rposition(|op| matches!(op, Opcode::SetThis { field, .. } if field.0 == f_replaying))
        .ok_or_else(|| anyhow::anyhow!("the rollback replays nothing"));
    if replay_end(&code.functions[checks_fi])? < single_at {
        anyhow::bail!("the single-state rollback is not where it should be");
    }

    // where a skip carries on: the end of the path the engine takes when nothing was confirmed.
    // found before anything is inserted, and moved along by what is inserted before it
    let mut skip_to = {
        let f = &code.functions[checks_fi];
        let end = replay_end(f)?;
        let (jump, off) = f.ops.iter().enumerate().skip(end)
            .find_map(|(i, op)| match op { Opcode::JAlways { offset } => Some((i, *offset)), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the rollback leads nowhere"))?;
        let t = (jump as i32 + 1 + off) as usize;
        let timed = t >= 5 && matches!(f.ops.get(t - 1), Some(Opcode::Call1 { fun, .. }) if fun.0 == measure_push)
            && matches!(f.ops.get(t - 5), Some(Opcode::GetThis { field, .. }) if field.0 == f_bench);
        if !timed || t <= end { anyhow::bail!("the path past a rollback is not what it was") }
        t - 5
    };

    // the frame a rollback has to start from, set where the decision is made and read where the
    // states are restored
    let target = Reg(add_regs(&mut code.functions[checks_fi], &[t_int]));

    // ---- the replay is over: one state is saved, at the confirmed frame. checking: compare what
    //      the replay left with what a skip kept ----
    {
        let f = &mut code.functions[checks_fi];
        let at = replay_end(f)? + 1;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let tail = a.label();
        let (fr, last, slot, x, y, was) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_dyn));
        let bad_f = a.reg(ty::float());
        let (end, lp, fin, bad, same) = (a.label(), a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, end);
        if opts.verify || opts.audit {
        a.op(Opcode::Int { dst: k.key, ptr: i_from });
        get(&mut a, &k);
        a.jnull(k.got, tail);
        a.op(Opcode::SafeCast { dst: fr, src: k.got });
        a.op(Opcode::Int { dst: k.key, ptr: i_to });
        get(&mut a, &k);
        a.jnull(k.got, tail);
        a.op(Opcode::SafeCast { dst: last, src: k.got });
        a.place_loop(lp);
        a.jslt(last, fr, fin);
        a.op(Opcode::Int { dst: slot, ptr: i_sum });
        key_of(&mut a, &k, fr, slot);
        get(&mut a, &k);
        a.op(Opcode::Mov { dst: was, src: k.got });
        a.op(Opcode::Int { dst: slot, ptr: i_keep });
        key_of(&mut a, &k, fr, slot);
        get(&mut a, &k);
        a.jnull(was, bad);
        a.jnull(k.got, bad);
        a.op(Opcode::SafeCast { dst: x, src: was });
        a.op(Opcode::SafeCast { dst: y, src: k.got });
        a.jeq(x, y, same);
        a.place(bad);
        bump(&mut a, &k, i_bad);
        a.op(Opcode::ToSFloat { dst: bad_f, src: k.t2 });
        a.op(Opcode::SetThis { field: RefField(f_stat_bad), src: bad_f });
        if opts.audit {
            let single = a.label();
            a.op(Opcode::Int { dst: k.key, ptr: i_pops });
            get(&mut a, &k);
            a.jnull(k.got, single);
            a.op(Opcode::SafeCast { dst: x, src: k.got });
            a.op(Opcode::Int { dst: y, ptr: i1 });
            a.jsgte(y, x, single);
            bump(&mut a, &k, i_bad_multi);
            a.op(Opcode::Int { dst: y, ptr: i1000 });
            a.op(Opcode::Mul { dst: y, a: k.t2, b: y });
            a.op(Opcode::ToSFloat { dst: bad_f, src: y });
            a.op(Opcode::SetThis { field: RefField(f_stat_late), src: bad_f });
            a.place(single);
        }
        if opts.dump {
            let (text, head, flag, quiet) = (a.reg(ty::string()), a.reg(ty::string()), a.reg(say_flag_t), a.label());
            for (slot_at, head_g) in [(i_dump_keep, was_g), (i_dump, now_g)] {
                a.op(Opcode::Int { dst: slot, ptr: slot_at });
                key_of(&mut a, &k, fr, slot);
                get(&mut a, &k);
                a.jnull(k.got, quiet);
                a.op(Opcode::SafeCast { dst: text, src: k.got });
                a.op(Opcode::GetGlobal { dst: head, global: RefGlobal(head_g) });
                a.op(Opcode::Call2 { dst: text, fun: RefFun(str_add), arg0: head, arg1: text });
                a.op(Opcode::Null { dst: flag });
                a.op(Opcode::Call2 { dst: k.v, fun: RefFun(say), arg0: text, arg1: flag });
            }
            a.place(quiet);
        }
        a.place(same);
        a.op(Opcode::Incr { dst: fr });
        a.jalways(lp);
        a.place(fin);
        bump(&mut a, &k, i_checked);
        if opts.verify { a.op(Opcode::SetThis { field: RefField(f_stat_count), src: k.t2 }); }
        a.op(Opcode::Int { dst: k.key, ptr: i_from });
        a.op(Opcode::Null { dst: k.boxed });
        a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.boxed });
        }
        a.place(tail);
        a.op(Opcode::GetThis { dst: fr, field: RefField(f_confirm) });
        a.op(Opcode::Int { dst: k.key, ptr: i_top });
        put(&mut a, &k, fr);
        a.op(Opcode::Int { dst: last, ptr: i1 });
        a.op(Opcode::Int { dst: k.key, ptr: i_depth });
        put(&mut a, &k, last);
        level_key(&mut a, &k, last);
        put(&mut a, &k, fr);
        a.place(end);
        let (ops, regs) = a.finish();
        skip_to += ops.len();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- the saved state has been restored: the replay records checksums from there to the
    //      confirmed frame, and the saved state is behind by nothing ----
    {
        let f = &mut code.functions[checks_fi];
        let at = f.ops.iter().enumerate().skip(single_at)
            .find_map(|(i, op)| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == pop_state).then_some(i + 1))
            .ok_or_else(|| anyhow::anyhow!("the single-state rollback restores nothing"))?;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (now, depth, pops) = (a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let (no_depth, more, restored, none_left) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        // the engine has restored the newest state. one saved past the frame this rollback has
        // to start from is no use to it: the next one down is restored, as far as there are any.
        // with none saved ahead, this restores nothing more and drops nothing
        a.op(Opcode::Int { dst: depth, ptr: i1 });
        a.op(Opcode::Int { dst: pops, ptr: i1 });
        a.jnull(k.m, no_depth);
        a.op(Opcode::Int { dst: k.key, ptr: i_depth });
        get(&mut a, &k);
        a.jnull(k.got, no_depth);
        a.op(Opcode::SafeCast { dst: depth, src: k.got });
        a.place(no_depth);
        a.place_loop(more);
        a.op(Opcode::GetThis { dst: now, field: RefField(f_cur) });
        a.jsgte(target, now, restored);
        a.jsgte(pops, depth, restored);
        a.op(Opcode::Call1 { dst: k.v, fun: RefFun(pop_state), arg0: Reg(0) });
        a.op(Opcode::Incr { dst: pops });
        a.jalways(more);
        a.place(restored);
        // what is left under the restored one is older than it and never wanted again
        a.jsgte(pops, depth, none_left);
        // (PEPTIDE_ROLLBACK_SKIP_NOFLUSH leaves them: a test of what dropping them does)
        if std::env::var("PEPTIDE_ROLLBACK_SKIP_NOFLUSH").is_err() {
            a.op(Opcode::Call1 { dst: k.v, fun: RefFun(flush_states), arg0: Reg(0) });
        }
        a.place(none_left);
        if opts.audit {
            let skip = a.label();
            a.jnull(k.m, skip);
            a.op(Opcode::Int { dst: k.key, ptr: i_pops });
            put(&mut a, &k, pops);
            a.place(skip);
        }
        if opts.audit {
            // a rollback must never start from a state past the frame it has to start from
            let (fine, bad_f) = (a.label(), a.reg(ty::float()));
            a.jnull(k.m, fine);
            a.op(Opcode::GetThis { dst: now, field: RefField(f_cur) });
            a.jsgte(target, now, fine);
            bump(&mut a, &k, i_late);
            a.op(Opcode::ToSFloat { dst: bad_f, src: k.t2 });
            a.op(Opcode::SetThis { field: RefField(f_stat_late), src: bad_f });
            a.place(fine);
        }
        if opts.audit {
            // the frames between the restored state and the first newly confirmed one were
            // confirmed by skips: keep the checksums those recorded, to hold the replay to
            let (fr, last, slot, lp, done) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.label(), a.label());
            a.jnull(k.m, done);
            a.op(Opcode::GetThis { dst: last, field: RefField(f_confirm) });
            a.op(Opcode::Sub { dst: last, a: last, b: newly });
            a.op(Opcode::GetThis { dst: fr, field: RefField(f_cur) });
            a.op(Opcode::Incr { dst: fr });
            a.jslt(last, fr, done);
            a.op(Opcode::Int { dst: k.key, ptr: i_from });
            put(&mut a, &k, fr);
            a.op(Opcode::Int { dst: k.key, ptr: i_to });
            put(&mut a, &k, last);
            a.place_loop(lp);
            a.jslt(last, fr, done);
            a.op(Opcode::Int { dst: slot, ptr: i_sum });
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.op(Opcode::Int { dst: slot, ptr: i_keep });
            key_of(&mut a, &k, fr, slot);
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.got });
            if opts.dump {
                a.op(Opcode::Int { dst: slot, ptr: i_dump });
                key_of(&mut a, &k, fr, slot);
                get(&mut a, &k);
                a.op(Opcode::Int { dst: slot, ptr: i_dump_keep });
                key_of(&mut a, &k, fr, slot);
                a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.got });
            }
            a.op(Opcode::Incr { dst: fr });
            a.jalways(lp);
            a.place(done);
        }
        a.op(Opcode::GetThis { dst: newly, field: RefField(f_confirm) });
        a.op(Opcode::GetThis { dst: now, field: RefField(f_cur) });
        a.op(Opcode::Sub { dst: newly, a: newly, b: now });
        let (ops, regs) = a.finish();
        skip_to += ops.len();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- frames were confirmed: would a replay feed anything the match did not already use? ----
    {
        let f = &mut code.functions[checks_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (newc, oldc, cur, fr, i, len, local) = (a.reg(t_int), a.reg(t_int), a.reg(t_int),
            a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let (top, depth, behind, saving) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let (slot, absent, lim, got_word, sum) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let e = [a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int)];
        let (arr, bytes, pl) = (a.reg(players_t), a.reg(arr_bytes_t), a.reg(t_dyn));
        let (st, grp, cgrp, d, c) = (a.reg(stream_t), a.reg(group_t), a.reg(group_t), a.reg(frame_t), a.reg(frame_t));
        let flags_of = a.reg(default_flags.2);
        let (fall, ok, loop_f, next_f, loop_i, cont, stored, take, cmp, no_sum) = (a.label(), a.label(), a.label(),
            a.label(), a.label(), a.label(), a.label(), a.label(), a.label(), a.label());
        // a rollback starts from the last frame confirmed before this confirmation, unless
        // something below says otherwise
        a.op(Opcode::GetThis { dst: newc, field: RefField(f_confirm) });
        a.op(Opcode::Sub { dst: oldc, a: newc, b: newly });
        a.op(Opcode::Mov { dst: target, src: oldc });
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, fall);
        a.op(Opcode::GetThis { dst: cur, field: RefField(f_cur) });
        // not if the window is wider than the table
        a.op(Opcode::Sub { dst: k.t2, a: cur, b: oldc });
        a.op(Opcode::Int { dst: lim, ptr: i_far });
        a.jsgte(k.t2, lim, fall);
        match lobby {
            Some((g, lobby_t, client_f, client_t, get_stream, get_slot)) => {
                let (lob, client) = (a.reg(lobby_t), a.reg(client_t));
                a.op(Opcode::GetGlobal { dst: lob, global: g });
                a.op(Opcode::Field { dst: client, obj: lob, field: RefField(client_f) });
                a.jnull(client, fall);
                a.op(Opcode::Call1 { dst: st, fun: RefFun(get_stream), arg0: client });
                a.op(Opcode::Call1 { dst: local, fun: RefFun(get_slot), arg0: client });
            }
            None => {
                a.op(Opcode::GetThis { dst: st, field: RefField(sim_stream_f) });
                a.op(Opcode::Int { dst: local, ptr: i0 });
            }
        }
        a.jnull(st, fall);
        a.op(Opcode::Call2 { dst: cgrp, fun: RefFun(get_group), arg0: st, arg1: newc });
        a.op(Opcode::Int { dst: absent, ptr: no_input });
        a.op(Opcode::Mov { dst: fr, src: oldc });
        a.op(Opcode::Incr { dst: fr });
        a.place_loop(loop_f);
        a.jslt(cur, fr, ok);
        a.op(Opcode::Call2 { dst: grp, fun: RefFun(get_group), arg0: st, arg1: fr });
        a.jnull(grp, fall);
        // a frame being confirmed needs its checksum on record
        a.jslt(newc, fr, no_sum);
        a.op(Opcode::Int { dst: slot, ptr: i_sum });
        key_of(&mut a, &k, fr, slot);
        get(&mut a, &k);
        a.jnull(k.got, fall);
        a.place(no_sum);
        a.op(Opcode::GetThis { dst: arr, field: RefField(f_players) });
        a.jnull(arr, fall);
        a.op(Opcode::Field { dst: len, obj: arr, field: RefField(arr_len_f) });
        a.op(Opcode::Field { dst: bytes, obj: arr, field: RefField(arr_arr_f) });
        a.op(Opcode::Int { dst: i, ptr: i0 });
        a.place_loop(loop_i);
        a.jsgte(i, len, next_f);
        a.op(Opcode::GetArray { dst: pl, array: bytes, index: i });
        a.jnull(pl, cont);
        a.op(Opcode::Call2 { dst: d, fun: RefFun(get_frame), arg0: grp, arg1: i });
        a.jnull(d, fall);
        // the engine's rule for which input a tick feeds: the local player's and a confirmed
        // frame's are the stored ones (an absent one is empty); a guess is the remote's input
        // at the confirmed frame, or online its own stored input when that has arrived
        a.jeq(i, local, stored);
        a.jsgte(newc, fr, stored);
        if online {
            a.op(Opcode::Field { dst: e[0], obj: d, field: RefField(frame_word[0]) });
            a.jnoteq(e[0], absent, take);
        }
        a.jnull(cgrp, fall);
        a.op(Opcode::Call2 { dst: c, fun: RefFun(get_frame), arg0: cgrp, arg1: i });
        a.jnull(c, fall);
        for w in 0..4 { a.op(Opcode::Field { dst: e[w], obj: c, field: RefField(frame_word[w]) }); }
        a.jalways(cmp);
        a.place(stored);
        a.op(Opcode::Field { dst: e[0], obj: d, field: RefField(frame_word[0]) });
        a.jnoteq(e[0], absent, take);
        a.op(Opcode::Int { dst: e[0], ptr: i0 });
        a.op(Opcode::GetGlobal { dst: flags_of, global: default_flags.0 });
        a.op(Opcode::Field { dst: e[1], obj: flags_of, field: default_flags.1 });
        a.op(Opcode::Int { dst: e[2], ptr: i0 });
        a.op(Opcode::Int { dst: e[3], ptr: i0 });
        a.jalways(cmp);
        a.place(take);
        for w in 0..4 { a.op(Opcode::Field { dst: e[w], obj: d, field: RefField(frame_word[w]) }); }
        a.place(cmp);
        a.op(Opcode::Int { dst: k.t2, ptr: i3 });
        a.op(Opcode::Shl { dst: slot, a: i, b: k.t2 });
        for w in e {
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.jnull(k.got, fall);
            a.op(Opcode::SafeCast { dst: got_word, src: k.got });
            a.jnoteq(got_word, w, fall);
            a.op(Opcode::Incr { dst: slot });
        }
        a.place(cont);
        a.op(Opcode::Incr { dst: i });
        a.jalways(loop_i);
        a.place(next_f);
        a.op(Opcode::Incr { dst: fr });
        a.jalways(loop_f);
        a.place(ok);
        a.op(Opcode::Mov { dst: fr, src: oldc });
        a.op(Opcode::Incr { dst: fr });
        let jump_out = if opts.verify {
            // keep what a skip would have left, and let the rollback go ahead
            let (lp, done) = (a.label(), a.label());
            a.place_loop(lp);
            a.jslt(cur, fr, done);
            a.op(Opcode::Int { dst: slot, ptr: i_sum });
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.op(Opcode::Int { dst: slot, ptr: i_keep });
            key_of(&mut a, &k, fr, slot);
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.got });
            a.op(Opcode::Incr { dst: fr });
            a.jalways(lp);
            a.place(done);
            a.op(Opcode::Mov { dst: fr, src: oldc });
            a.op(Opcode::Incr { dst: fr });
            a.op(Opcode::Int { dst: k.key, ptr: i_from });
            put(&mut a, &k, fr);
            a.op(Opcode::Int { dst: k.key, ptr: i_to });
            put(&mut a, &k, cur);
            None
        } else {
            // every guess was right. is the newest saved state close enough behind?
            let (skip, save) = (a.label(), a.label());
            a.op(Opcode::Int { dst: saving, ptr: i0 });
            a.op(Opcode::Int { dst: k.key, ptr: i_top });
            get(&mut a, &k);
            a.jnull(k.got, fall);
            a.op(Opcode::SafeCast { dst: top, src: k.got });
            a.op(Opcode::Int { dst: k.key, ptr: i_depth });
            get(&mut a, &k);
            a.jnull(k.got, fall);
            a.op(Opcode::SafeCast { dst: depth, src: k.got });
            a.jslt(newc, top, skip);                 // one is saved ahead and still waiting
            a.op(Opcode::Sub { dst: behind, a: newc, b: top });
            a.op(Opcode::Int { dst: lim, ptr: i_cap });
            a.jslt(behind, lim, skip);
            a.op(Opcode::Int { dst: lim, ptr: i_states });
            a.jslt(depth, lim, save);
            // no room to save another: take the rollback, from the newest saved state. every
            // frame up to the confirmed one is as it was guessed, so that state is a true one
            a.op(Opcode::Mov { dst: target, src: newc });
            a.jalways(fall);
            a.place(save);
            a.op(Opcode::Int { dst: saving, ptr: i1 });
            a.place(skip);
            // the confirmed frames' checksums go on record, as the replay would have put them
            let (lp, done) = (a.label(), a.label());
            a.place_loop(lp);
            a.jslt(newc, fr, done);
            a.op(Opcode::Int { dst: slot, ptr: i_sum });
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.jnull(k.got, done);
            a.op(Opcode::SafeCast { dst: sum, src: k.got });
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(log_checksum), arg0: Reg(0), arg1: fr, arg2: sum });
            a.op(Opcode::Incr { dst: fr });
            a.jalways(lp);
            a.place(done);
            bump(&mut a, &k, i_count);
            a.op(Opcode::SetThis { field: RefField(f_stat_count), src: k.t2 });
            // save the match as it stands, ahead of the confirmed frame
            let saved = a.label();
            a.op(Opcode::Int { dst: lim, ptr: i0 });
            a.jeq(saving, lim, saved);
            a.op(Opcode::Call1 { dst: k.v, fun: RefFun(push_state), arg0: Reg(0) });
            // everything in play is in that state, so all of it can be restored from it
            mark_saved(&mut a, None);
            a.op(Opcode::Int { dst: k.key, ptr: i_top });
            put(&mut a, &k, cur);
            a.op(Opcode::Incr { dst: depth });
            a.op(Opcode::Int { dst: k.key, ptr: i_depth });
            put(&mut a, &k, depth);
            level_key(&mut a, &k, depth);
            put(&mut a, &k, cur);
            a.place(saved);
            // the engine counted a rollback before it got here; none is being taken
            a.op(Opcode::GetThis { dst: k.t2, field: RefField(f_count) });
            a.op(Opcode::Decr { dst: k.t2 });
            a.op(Opcode::SetThis { field: RefField(f_count), src: k.t2 });
            let at = a.pos();
            a.op(Opcode::JAlways { offset: 0 });
            Some(at)
        };
        a.place(fall);
        {
            // a rollback is being taken. if it has to go under the newest saved state, what was
            // made after the state it ends on was never in that state: unmarked, the engine
            // drops it at the first restore, as it drops anything made after a state
            let (lv, one, at_f, lp, found, none) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.label(), a.label(), a.label());
            a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
            a.jnull(k.m, none);
            a.op(Opcode::Int { dst: k.key, ptr: i_depth });
            get(&mut a, &k);
            a.jnull(k.got, none);
            a.op(Opcode::SafeCast { dst: lv, src: k.got });
            a.op(Opcode::Mov { dst: lim, src: lv });
            a.op(Opcode::Int { dst: one, ptr: i1 });
            a.place_loop(lp);
            level_key(&mut a, &k, lv);
            get(&mut a, &k);
            a.jnull(k.got, none);
            a.op(Opcode::SafeCast { dst: at_f, src: k.got });
            a.jsgte(target, at_f, found);
            a.jsgte(one, lv, found);
            a.op(Opcode::Decr { dst: lv });
            a.jalways(lp);
            a.place(found);
            if opts.audit {
                // for the record: the furthest back any rollback has had to start from
                let (now, age, most, keep) = (a.reg(t_int), a.reg(ty::float()), a.reg(ty::float()), a.label());
                a.op(Opcode::GetThis { dst: now, field: RefField(f_now) });
                a.op(Opcode::Sub { dst: now, a: now, b: at_f });
                a.op(Opcode::ToSFloat { dst: age, src: now });
                a.op(Opcode::GetThis { dst: most, field: RefField(f_stat_age) });
                a.jsgte(most, age, keep);
                a.op(Opcode::SetThis { field: RefField(f_stat_age), src: age });
                a.place(keep);
            }
            a.jsgte(lv, lim, none);          // it ends on the newest one: nothing to unmark
            mark_saved(&mut a, Some(at_f));
            a.place(none);
        }
        let (mut ops, regs) = a.finish();
        if let Some(at) = jump_out {
            let n = ops.len();
            ops[at] = Opcode::JAlways { offset: (skip_to + n) as i32 - (single_at + at) as i32 - 1 };
        }
        add_regs(f, &regs);
        insert_ops_at(f, single_at, ops)?;
    }
    let _ = (t_bool, i1, i8);
    Ok(())
}


/// One rollback match class: a sound the replay plays again starts where it would be had it
/// never been stopped.
///
/// Two maps the match classes share, both keyed by a sound's id. `g_start` holds the clock time
/// the sound last started for real (not as a replay of one a rollback stopped), and is kept.
/// `g_stopped` marks the sounds the rollback in this update stopped, and is emptied at the top
/// of every update. A replayed sound that is marked takes its start time from `g_start`, and the
/// engine's own catch-up then moves it to the time since. The position is never read back off a
/// sound: it reads ahead after a move, and a rollback every frame would compound that.
fn inject_rollback_audio_resume(code: &mut Bytecode, class: &str, g_start: usize, g_stopped: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, Type};
    let (t_f64, t_bool, t_void) = (6usize, 7usize, 0usize);
    let clip = "pxf.audio.AbstractAudioClip";
    let clip_t = require_type(code, clip)?;
    let (audio_id_f, str_t) = field_and_type(code, clip, "audioId")?;
    let stop = require_fn(code, "stop", Some(clip))?;
    let is_playing = require_fn(code, "get_IsPlaying", Some(clip))?;
    let map = "haxe.ds.StringMap";
    let map_t = require_type(code, map)?;
    let map_new = require_fn(code, "__constructor__", Some("haxe.ds.$StringMap"))?;
    let (map_set, map_get, map_exists) = (require_fn(code, "set", Some(map))?,
        require_fn(code, "get", Some(map))?, require_fn(code, "exists", Some(map))?);
    let (map_remove, map_clear) = (require_fn(code, "remove", Some(map))?, require_fn(code, "clear", Some(map))?);
    let objmap_set = require_fn(code, "set", Some("haxe.ds.ObjectMap"))?;
    let sys_time = find_native(code, "sys_time").ok_or_else(|| anyhow::anyhow!("no clock native"))?;
    let t_dyn = code.types.iter().position(|t| matches!(t, Type::Dyn))
        .ok_or_else(|| anyhow::anyhow!("no dynamic type"))?;
    let fun = |code: &Bytecode, name: &str| -> anyhow::Result<usize> {
        let fx = require_fn(code, name, Some(class))?;
        function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.{name} has no body"))
    };
    let (update_fi, pop_fi, played_fi) = (fun(code, "update")?, fun(code, "afterPopState")?, fun(code, "onAudioPlayed")?);

    // where a rollback stops the sounds it is undoing, and which register holds the sound
    let (stop_at, stop_clip) = code.functions[pop_fi].ops.iter().enumerate()
        .find_map(|(i, op)| match op {
            Opcode::Call1 { fun, arg0, .. } if fun.0 == stop => Some((i, *arg0)),
            _ => None,
        })
        .ok_or_else(|| anyhow::anyhow!("the rollback stops no sounds"))?;
    if code.functions[pop_fi].regs[stop_clip.0 as usize].0 != clip_t {
        anyhow::bail!("what the rollback stops is not a sound");
    }
    // in the handler for a sound being played: how the sound is read off the event, where a
    // replayed sound's start time is noted, and the registers holding that time and the sound
    let (data_f, data_t, clip_f, note_at, note_time, note_clip) = {
        let f = &code.functions[played_fi];
        let (data_reg, clip_f) = f.ops.iter()
            .find_map(|op| match op {
                Opcode::Field { dst, obj, field } if f.regs[dst.0 as usize].0 == clip_t => Some((*obj, field.0)),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("the played sound is not read off the event"))?;
        let data_f = f.ops.iter()
            .find_map(|op| match op {
                Opcode::Field { dst, obj, field } if *dst == data_reg && obj.0 == 1 => Some(field.0),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("the event's payload is not read"))?;
        let (i, time) = f.ops.iter().enumerate()
            .find_map(|(i, op)| match op {
                Opcode::Call0 { dst, fun } if fun.0 == sys_time => Some((i, *dst)),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("a replayed sound's start is not noted"))?;
        let clip_reg = f.ops[i..].iter()
            .find_map(|op| match op {
                Opcode::Call3 { fun, arg1, .. } if fun.0 == objmap_set => Some(*arg1),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("a replayed sound's start is not kept"))?;
        if f.regs[clip_reg.0 as usize].0 != clip_t || f.regs[time.0 as usize].0 != t_f64 {
            anyhow::bail!("the noted start is not a sound and a time");
        }
        (data_f, f.regs[data_reg.0 as usize].0, clip_f, i + 1, time, clip_reg)
    };
    let (g_start, g_stopped) = (RefGlobal(g_start), RefGlobal(g_stopped));

    // ---- an update starts: both maps exist, and no sound is marked ----
    {
        let f = &mut code.functions[update_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, v) = (a.reg(map_t), a.reg(t_void));
        let (have, done, have_start) = (a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnotnull(m, have);
        a.op(Opcode::New { dst: m });
        a.op(Opcode::Call1 { dst: v, fun: RefFun(map_new), arg0: m });
        a.op(Opcode::SetGlobal { global: g_stopped, src: m });
        a.jalways(done);
        a.place(have);
        a.op(Opcode::Call1 { dst: v, fun: RefFun(map_clear), arg0: m });
        a.place(done);
        a.op(Opcode::GetGlobal { dst: m, global: g_start });
        a.jnotnull(m, have_start);
        a.op(Opcode::New { dst: m });
        a.op(Opcode::Call1 { dst: v, fun: RefFun(map_new), arg0: m });
        a.op(Opcode::SetGlobal { global: g_start, src: m });
        a.place(have_start);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }

    // ---- a rollback is about to stop a sound that is still playing: mark it ----
    {
        let f = &mut code.functions[pop_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, id, on, v, boxed) = (a.reg(map_t), a.reg(str_t), a.reg(t_bool), a.reg(t_void), a.reg(t_dyn));
        let end = a.label();
        a.op(Opcode::Call1 { dst: on, fun: RefFun(is_playing), arg0: stop_clip });
        a.jfalse(on, end);
        a.op(Opcode::Field { dst: id, obj: stop_clip, field: RefField(audio_id_f) });
        a.jnull(id, end);
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnull(m, end);
        a.op(Opcode::ToDyn { dst: boxed, src: on });
        a.op(Opcode::Call3 { dst: v, fun: RefFun(map_set), arg0: m, arg1: id, arg2: boxed });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, stop_at, ops)?;
    }

    // ---- the replay notes a sound's start: a marked one started when it first did ----
    // (inserted before the block after it, which goes at the front and would move this point)
    {
        let f = &mut code.functions[played_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, id, was, yes) = (a.reg(map_t), a.reg(str_t), a.reg(t_dyn), a.reg(t_bool));
        let end = a.label();
        a.jnull(note_clip, end);
        a.op(Opcode::Field { dst: id, obj: note_clip, field: RefField(audio_id_f) });
        a.jnull(id, end);
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnull(m, end);
        a.op(Opcode::Call2 { dst: yes, fun: RefFun(map_exists), arg0: m, arg1: id });
        a.jfalse(yes, end);
        a.op(Opcode::Call2 { dst: yes, fun: RefFun(map_remove), arg0: m, arg1: id });
        a.op(Opcode::GetGlobal { dst: m, global: g_start });
        a.jnull(m, end);
        a.op(Opcode::Call2 { dst: was, fun: RefFun(map_get), arg0: m, arg1: id });
        a.jnull(was, end);
        a.op(Opcode::SafeCast { dst: note_time, src: was });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, note_at, ops)?;
    }

    // ---- any sound is played: unless it is a marked one coming back, this is when it started ----
    {
        let f = &mut code.functions[played_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (data, c, m, id) = (a.reg(data_t), a.reg(clip_t), a.reg(map_t), a.reg(str_t));
        let (yes, now, boxed, v) = (a.reg(t_bool), a.reg(t_f64), a.reg(t_dyn), a.reg(t_void));
        let (end, record) = (a.label(), a.label());
        a.jnull(Reg(1), end);
        a.op(Opcode::Field { dst: data, obj: Reg(1), field: RefField(data_f) });
        a.jnull(data, end);
        a.op(Opcode::Field { dst: c, obj: data, field: RefField(clip_f) });
        a.jnull(c, end);
        a.op(Opcode::Field { dst: id, obj: c, field: RefField(audio_id_f) });
        a.jnull(id, end);
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnull(m, record);
        a.op(Opcode::Call2 { dst: yes, fun: RefFun(map_exists), arg0: m, arg1: id });
        a.jtrue(yes, end);
        a.place(record);
        a.op(Opcode::GetGlobal { dst: m, global: g_start });
        a.jnull(m, end);
        a.op(Opcode::Call0 { dst: now, fun: RefFun(sys_time) });
        a.op(Opcode::ToDyn { dst: boxed, src: now });
        a.op(Opcode::Call3 { dst: v, fun: RefFun(map_set), arg0: m, arg1: id, arg2: boxed });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    Ok(())
}

/// Prepend a per-frame input override to the TOP of the character's input update.
///
/// The user-facing goal: drive a character's controls WITHOUT synthesizing keyboard /
/// gamepad input, by writing the control state the engine itself maps to actions.
///
/// The mask goes into the input source before the engine copies it into the character's
/// live controls, so every reader that frame (moves, scripts' `getHeldControls()`, timers)
/// sees the same mask. Pressed is held minus last frame's held: a one-frame rising edge, so a
/// held mask taps `pressed` once then stays held. A character with no input source is left
/// alone; a 0 mask is a no-op. Resolves by NAME. (where each read and write lands:
/// docs/ENGINE_INTERNALS.local.md)
fn inject_input_override(code: &mut Bytecode, g_inject_held: usize) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefGlobal, RefInt};
    let upd = require_fn(code, "updateGameInput", Some("pxf.entity.Character"))?;
    let co_t = require_type(code, "pxf.input.ControlsObject")?;
    let if_t = require_type(code, "pxf.components.InputFeed")?;
    let f_inputfeed = require_field(code, "pxf.entity.Character", "inputFeed")?;
    let f_held = require_field(code, "pxf.entity.Character", "m_heldControls")?; // last-frame held at fn top
    let f_if_held = require_field(code, "pxf.components.InputFeed", "_heldControls")?;
    let f_if_pressed = require_field(code, "pxf.components.InputFeed", "_pressedControls")?;
    let f_buttons = require_field(code, "pxf.input.ControlsObject", "buttons")?;
    let neg1 = add_int(code, -1); // ~x via Xor(x, -1)
    // Which player the injected input (`i`/hold/seq) drives, by team. the input update
    // runs on EVERY character, so without this gate every player would receive the
    // injected held mask at once (both would jab and their hitboxes would clank).
    // Player 1 gets team 0, extras get team >= 1 (see the player-config team
    // assignment), so the team number uniquely selects one player. Default 0 drives
    // player 1; set $PEPTIDE_INPUT_TEAM=N at patch time to drive a different player
    // (e.g. =1 to drive the spawned dummy). getTeam is a public, hscript-callable accessor.
    let input_team = std::env::var("PEPTIDE_INPUT_TEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let zero = add_int(code, input_team);
    use hlbc::types::RefFun;
    let getteam = require_fn(code, "getTeam", Some("pxf.entity.Character"))?;

    let fidx = function_index_by_findex(code, upd)
        .ok_or_else(|| anyhow::anyhow!("updateGameInput@{upd} not found"))?;
    let f = &mut code.functions[fidx];
    // Scratch regs: team, zero, mask, input source, hc, hb, prev, pb, neg1, notprev, edge, pc, pcb.
    // typed as the engine's own controls and input-source types so field offsets come out right.
    let b = add_regs(f, &[ty::int(), ty::int(), ty::int(), if_t, co_t, ty::int(), co_t, ty::int(), ty::int(), ty::int(), ty::int(), co_t, ty::int()]);
    let (r_team, r_zero, r_mask, r_if, r_hc, r_hb, r_prev, r_pb, r_neg1, r_notprev, r_edge, r_pc, r_pcb) =
        (Reg(b), Reg(b + 1), Reg(b + 2), Reg(b + 3), Reg(b + 4), Reg(b + 5), Reg(b + 6), Reg(b + 7), Reg(b + 8), Reg(b + 9), Reg(b + 10), Reg(b + 11), Reg(b + 12));
    let this = Reg(0); // the character
    let mut ops = vec![
        // gate: if getTeam(this) != 0, skip the whole injection (only player 0 is driven).
        Opcode::Call1 { dst: r_team, fun: RefFun(getteam), arg0: this }, // [idx 0]
        Opcode::Int { dst: r_zero, ptr: RefInt(zero) },                  // [idx 1]
        Opcode::JEq { a: r_team, b: r_zero, offset: 1 },                 // [idx 2] team==0 -> run body
        Opcode::JAlways { offset: 0 },                                   // [idx 3] team!=0 -> skip to end
        Opcode::GetGlobal { dst: r_mask, global: RefGlobal(g_inject_held) },
        Opcode::Field { dst: r_if, obj: this, field: RefField(f_inputfeed) },
        Opcode::JNull { reg: r_if, offset: 0 }, // [idx 2] no input source -> skip (patched to end)
        // held buttons |= mask
        Opcode::Field { dst: r_hc, obj: r_if, field: RefField(f_if_held) },
        Opcode::Field { dst: r_hb, obj: r_hc, field: RefField(f_buttons) },
        Opcode::Or { dst: r_hb, a: r_hb, b: r_mask },
        Opcode::SetField { obj: r_hc, field: RefField(f_buttons), src: r_hb },
        // edge = mask & ~(last frame's held buttons)
        Opcode::Field { dst: r_prev, obj: this, field: RefField(f_held) },
        Opcode::Field { dst: r_pb, obj: r_prev, field: RefField(f_buttons) },
        Opcode::Int { dst: r_neg1, ptr: RefInt(neg1) },
        Opcode::Xor { dst: r_notprev, a: r_pb, b: r_neg1 },
        Opcode::And { dst: r_edge, a: r_mask, b: r_notprev },
        // pressed buttons |= edge
        Opcode::Field { dst: r_pc, obj: r_if, field: RefField(f_if_pressed) },
        Opcode::Field { dst: r_pcb, obj: r_pc, field: RefField(f_buttons) },
        Opcode::Or { dst: r_pcb, a: r_pcb, b: r_edge },
        Opcode::SetField { obj: r_pc, field: RefField(f_buttons), src: r_pcb },
    ];
    // The team gate (JAlways idx 3) and the null-input-source guard (JNull idx 6) both skip
    // to the first original op, which insert_ops_front places right after this block.
    let n = ops.len() as i32;
    if let Opcode::JAlways { offset, .. } = &mut ops[3] { *offset = n - 3 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[6] { *offset = n - 6 - 1; }
    insert_ops_front(f, ops);
    eprintln!("inject_input_override: updateGameInput@{upd} PREPEND (inputFeed held|=mask, pressed|=edge — upstream of the copy)");
    Ok(())
}

/// Make the engine report the script errors it catches instead of swallowing them. The engine
/// already builds a detailed error (message, line, the script's origin) for a script that
/// throws, but in normal play it drops it, so a character loads and e.g. its hitboxes never
/// arm with nothing said. One read of a flag becomes a constant, so the error goes to the
/// engine's own console. No new ops, no offset shifts; matched by what it reads, not by op
/// index, so it survives engine-build drift. See `inject_error_socket_mirror` for the
/// socket leg. (the flag and where it is read: docs/ENGINE_INTERNALS.local.md)
/// Let the engine come up without its storefront. The client init asks the storefront to
/// restart the game if it was not launched through it, and exits if so; then asks it to
/// connect, and throws if it cannot. A test harness has no use for either: the exit becomes
/// nothing and the throw becomes a plain return, so a boot with the storefront closed (or
/// asking its user to sign in again, which is the same thing to the engine) reaches the match
/// with the online features simply inactive. `PEPTIDE_NEED_STEAM=1` leaves the engine as it was.
fn inject_offline_client(code: &mut Bytecode) -> anyhow::Result<()> {
    if std::env::var("PEPTIDE_NEED_STEAM").is_ok() { return Ok(()); }
    let init = require_fn(code, "init", Some("pxf.client.$ClientApi"))?;
    let sys_exit = find_native(code, "sys_exit")
        .ok_or_else(|| anyhow::anyhow!("the exit native was not found"))?;
    let fidx = function_index_by_findex(code, init)
        .ok_or_else(|| anyhow::anyhow!("client init@{init} not found"))?;
    let f = &mut code.functions[fidx];
    let mut exits = 0;
    let mut throws = 0;
    let last_throw = f.ops.iter().rposition(|op| matches!(op, Opcode::Throw { .. }));
    for (i, op) in f.ops.iter_mut().enumerate() {
        match op {
            Opcode::Call1 { fun, .. } if fun.0 == sys_exit => { *op = Opcode::Nop; exits += 1; }
            Opcode::Throw { .. } if Some(i) == last_throw => { *op = Opcode::Ret { ret: Reg(0) }; throws += 1; }
            _ => {}
        }
    }
    if exits == 0 || throws == 0 {
        anyhow::bail!("client init@{init}: expected an exit and a throw to disarm, found {exits}/{throws}");
    }
    eprintln!("inject_offline_client: the engine boots without its storefront (exit and throw disarmed in init@{init})");
    Ok(())
}

fn inject_logging_override(code: &mut Bytecode) -> anyhow::Result<()> {
    let interp_script = require_fn(code, "interpretScript", Some("pxf.api.$ApiScript"))?;
    let apiutil_t = find_type(code, "pxf.api.$ApiUtilities")
        .ok_or_else(|| anyhow::anyhow!("pxf.api.$ApiUtilities type not found"))?;
    let logging_field = find_field(code, apiutil_t, "loggingEnabled")
        .ok_or_else(|| anyhow::anyhow!("ApiUtilities.loggingEnabled field not found"))?;
    let fidx = function_index_by_findex(code, interp_script)
        .ok_or_else(|| anyhow::anyhow!("interpretScript@{interp_script} not found"))?;
    let targets: Vec<(usize, Reg)> = {
        let f = &code.functions[fidx];
        f.ops.iter().enumerate().filter_map(|(i, op)| match op {
            Opcode::Field { dst, obj, field }
                if field.0 == logging_field
                    && f.regs.get(obj.0 as usize).map(|t| t.0) == Some(apiutil_t) =>
            {
                Some((i, *dst))
            }
            _ => None,
        }).collect()
    };
    if targets.is_empty() {
        anyhow::bail!("loggingEnabled gate read not found in interpretScript@{interp_script}");
    }
    let f = &mut code.functions[fidx];
    for (i, dst) in &targets {
        f.ops[*i] = Opcode::Bool { dst: *dst, value: hlbc::types::ValBool(false) };
    }
    eprintln!(
        "inject_logging_override: loggingEnabled gate -> false (one-shot eval log branch) in interpretScript@{interp_script} ({} site)",
        targets.len()
    );
    Ok(())
}

/// Force the in-game console to actually DISPLAY errors. A shipped build drops messages that
/// are not marked important, and script errors are not, so the console never shows them (the
/// socket mirror still sees them; only the on-screen render is suppressed). One flag read
/// becomes a constant so the display branch always runs. (which read:
/// docs/ENGINE_INTERNALS.local.md)
fn inject_console_display_override(code: &mut Bytecode) -> anyhow::Result<()> {
    let log_fn = require_fn(code, "log", Some("pxf.core.$Tildebugger"))?;
    let tilde_t = find_type(code, "pxf.core.$Tildebugger")
        .ok_or_else(|| anyhow::anyhow!("pxf.core.$Tildebugger type not found"))?;
    let prod_field = find_field(code, tilde_t, "production")
        .ok_or_else(|| anyhow::anyhow!("Tildebugger.production field not found"))?;
    let fidx = function_index_by_findex(code, log_fn)
        .ok_or_else(|| anyhow::anyhow!("Tildebugger.log@{log_fn} not found"))?;
    let targets: Vec<(usize, Reg)> = {
        let f = &code.functions[fidx];
        f.ops.iter().enumerate().filter_map(|(i, op)| match op {
            Opcode::Field { dst, obj, field }
                if field.0 == prod_field
                    && f.regs.get(obj.0 as usize).map(|t| t.0) == Some(tilde_t) =>
            {
                Some((i, *dst))
            }
            _ => None,
        }).collect()
    };
    if targets.is_empty() {
        anyhow::bail!("production gate read not found in Tildebugger.log@{log_fn}");
    }
    let f = &mut code.functions[fidx];
    for (i, dst) in &targets {
        f.ops[*i] = Opcode::Bool { dst: *dst, value: hlbc::types::ValBool(false) };
    }
    eprintln!(
        "inject_console_display_override: production gate -> false in Tildebugger.log@{log_fn} ({} site); errors now render in the in-game console",
        targets.len()
    );
    Ok(())
}

/// A long log in the in-game console costs one layout every few frames, however many lines
/// arrive. Unpatched, every line hands the whole log to the text again and the text lays all of
/// it out, so a script that warns every frame halves the frame rate with one line a frame and
/// takes it to a tenth with four. Patched, a line only changes what the log holds; the console
/// hands it to the text when it is drawn, at most once every `CONSOLE_LOG_EVERY` frames (a line
/// after a quiet spell shows at once), and holds a view scrolled up in place by the height the
/// lines added. (which reads: docs/ENGINE_INTERNALS.local.md)
const CONSOLE_LOG_EVERY: i32 = 6;
fn inject_console_batched_layout(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{ObjField, RefField, RefFun, RefInt, RefString, RefType};
    let console = "pxf.core.ImprovedConsole";
    let log_fn = require_fn(code, "log", Some(console))?;
    let sync_fn = require_fn(code, "sync", Some(console))?;
    let set_text = require_fn(code, "set_text", Some("h2d.HtmlText"))?;
    let height = require_fn(code, "get_textHeight", Some("h2d.Text"))?;
    let console_t = require_type(code, console)?;
    let html_t = require_type(code, "h2d.HtmlText")?;
    let field = |code: &Bytecode, t: usize, name: &str| find_field(code, t, name).ok_or_else(|| anyhow::anyhow!("no field {name}"));
    let (log_txt, dy) = (field(code, console_t, "logTxt")?, field(code, console_t, "logDY")?);
    let (text, shown, visible) = (field(code, html_t, "text")?, field(code, html_t, "currentText")?, field(code, html_t, "visible")?);

    // a line: what the log holds changes, and nothing is told
    let li = function_index_by_findex(code, log_fn).ok_or_else(|| anyhow::anyhow!("console log@{log_fn} has no body"))?;
    let lf = &mut code.functions[li];
    let sets: Vec<usize> = lf.ops.iter().enumerate().filter_map(|(i, op)| matches!(op, Opcode::Call2 { fun, .. } if fun.0 == set_text).then_some(i)).collect();
    if sets.len() != 2 { anyhow::bail!("console log@{log_fn}: {} text sets, not the 2 expected", sets.len()); }
    // (the zero the scroll is compared with, borrowed for the draw)
    let zero = lf.ops.iter().find_map(|op| match op { Opcode::Float { ptr, .. } if code.floats[ptr.0] == 0.0 => Some(*ptr), _ => None })
        .ok_or_else(|| anyhow::anyhow!("console log@{log_fn}: no zero to compare the scroll with"))?;
    for &i in &sets {
        let Opcode::Call2 { arg0, arg1, .. } = lf.ops[i] else { unreachable!() };
        lf.ops[i] = Opcode::SetField { obj: arg0, field: RefField(text), src: arg1 };
    }
    // the frames since the log was last handed to the text
    let since_name = add_string(code, "__peptideLogSince");
    let since = {
        let obj = code.types[console_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("the console is not a class"))?;
        let f = ObjField { name: RefString(since_name), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        obj.fields.len() - 1
    };
    let (every, none) = (RefInt(add_int(code, CONSOLE_LOG_EVERY)), RefInt(add_int(code, 0)));
    // the draw: what the log holds, handed to the text
    let si = function_index_by_findex(code, sync_fn).ok_or_else(|| anyhow::anyhow!("console sync@{sync_fn} has no body"))?;
    let sf = &mut code.functions[si];
    let reg = |sf: &mut hlbc::types::Function, t: usize| { sf.regs.push(RefType(t)); Reg(sf.regs.len() as u32 - 1) };
    let (t_html, t_str, t_bool, t_f64) = (html_t, ty::string(), ty::boolean(), ty::float());
    let txt = reg(sf, t_html);
    let (now, was, said) = (reg(sf, t_str), reg(sf, t_str), reg(sf, t_str));
    let vis = reg(sf, t_bool);
    let (h0, h1, d, z) = (reg(sf, t_f64), reg(sf, t_f64), reg(sf, t_f64), reg(sf, t_f64));
    let (n, lim) = (reg(sf, ty::int()), reg(sf, ty::int()));
    let ops = vec![
        Opcode::GetThis { dst: n, field: RefField(since) },
        Opcode::Incr { dst: n },
        Opcode::SetThis { field: RefField(since), src: n },
        Opcode::GetThis { dst: txt, field: RefField(log_txt) },
        Opcode::JNull { reg: txt, offset: 19 },
        Opcode::Field { dst: vis, obj: txt, field: RefField(visible) },
        Opcode::JFalse { cond: vis, offset: 17 },
        Opcode::Field { dst: now, obj: txt, field: RefField(text) },
        Opcode::Field { dst: was, obj: txt, field: RefField(shown) },
        Opcode::JEq { a: now, b: was, offset: 14 },
        Opcode::Int { dst: lim, ptr: every },
        Opcode::JSLt { a: n, b: lim, offset: 12 },
        Opcode::Int { dst: n, ptr: none },
        Opcode::SetThis { field: RefField(since), src: n },
        Opcode::Call1 { dst: h0, fun: RefFun(height), arg0: txt },
        // (the setter does nothing for the text it already holds)
        Opcode::SetField { obj: txt, field: RefField(text), src: was },
        Opcode::Call2 { dst: said, fun: RefFun(set_text), arg0: txt, arg1: now },
        Opcode::GetThis { dst: d, field: RefField(dy) },
        Opcode::Float { dst: z, ptr: zero },
        Opcode::JEq { a: d, b: z, offset: 4 },
        Opcode::Call1 { dst: h1, fun: RefFun(height), arg0: txt },
        Opcode::Sub { dst: h1, a: h1, b: h0 },
        Opcode::Add { dst: d, a: d, b: h1 },
        Opcode::SetThis { field: RefField(dy), src: d },
        Opcode::Label,
    ];
    insert_ops_front(sf, ops);
    eprintln!("inject_console_batched_layout: the console log is laid out at most every {CONSOLE_LOG_EVERY} frames (log@{log_fn}, sync@{sync_fn})");
    Ok(())
}

/// A script that calls a method by a name the object does not have stops with that name in the
/// message: "Invalid function: `getFoo` is null here". Unpatched, the lookup's empty answer is
/// called anyway and the message says only that the function was null, which names nothing to
/// look for. The method call is a lookup by name and then a call on what it found; the check goes
/// between them and leaves every call that finds its method as it was.
fn inject_named_call_error(code: &mut Bytecode, str_add: usize) -> anyhow::Result<()> {
    use hlbc::types::{RefEnumConstruct, RefFun, RefGlobal};
    let fx = require_fn(code, "fcall", Some("hscript.Interp"))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no method call"))?;
    let (Some(Opcode::Call3 { dst: found, arg2: name, .. }), Some(Opcode::Call4 { arg2: called, .. })) =
        (code.functions[fi].ops.first().cloned(), code.functions[fi].ops.get(1).cloned())
        else { anyhow::bail!("the method call is not a lookup and then a call") };
    if called != found { anyhow::bail!("the method call does not call what it looked up"); }
    // the error is made the way the interpreter makes its own, so it carries the script, line and
    // place every other error does: copied from where it reports a name it cannot find
    let rx = require_fn(code, "resolve", Some("hscript.Interp"))?;
    let ri = function_index_by_findex(code, rx).ok_or_else(|| anyhow::anyhow!("no name lookup"))?;
    let made = {
        let r = &code.functions[ri];
        let at = r.ops.iter().position(|op| matches!(op, Opcode::MakeEnum { .. }))
            .ok_or_else(|| anyhow::anyhow!("the name lookup makes no error"))?;
        let ops = &r.ops[at.saturating_sub(1)..];
        let end = ops.iter().position(|op| matches!(op, Opcode::Throw { .. })).ok_or_else(|| anyhow::anyhow!("the name lookup throws nothing"))?;
        let ops = ops[..=end].to_vec();
        let reg_t = |reg: &Reg| r.regs[reg.0 as usize].0;
        let (Opcode::New { dst: err }, Opcode::MakeEnum { dst: kind, .. }) = (&ops[0], &ops[1])
            else { anyhow::bail!("the name lookup's error is not made where expected") };
        let fields: Vec<(usize, usize, usize)> = ops.iter().filter_map(|op| match op {
            Opcode::Field { dst, obj, field } => Some((field.0, reg_t(dst), reg_t(obj))),
            _ => None,
        }).collect();
        let cur = ops.iter().find_map(|op| match op { Opcode::GetThis { field, .. } => Some(field.0), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the name lookup's error reads no position"))?;
        let ctor = ops.iter().find_map(|op| match op { Opcode::CallN { fun, .. } => Some(fun.0), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the name lookup's error is not constructed"))?;
        if fields.len() != 4 { anyhow::bail!("the error's position is not four fields"); }
        (reg_t(err), reg_t(kind), fields, cur, ctor)
    };
    let (err_t, kind_t, fields, cur_f, ctor) = made;
    let custom = match &code.types[kind_t] {
        hlbc::types::Type::Enum { constructs, .. } => constructs.iter().position(|c| s(code, c.name) == "ECustom"),
        _ => None,
    }.ok_or_else(|| anyhow::anyhow!("the errors have no custom kind"))?;
    let (head, tail) = (add_string_const(code, "Invalid function: `"), add_string_const(code, "` is null here (a misspelt name, or not on this object)"));
    let f = &mut code.functions[fi];
    let mut types = vec![ty::string(), ty::string(), err_t, kind_t, fields[0].2, ty::void()];
    types.extend(fields.iter().map(|x| x.1));
    let base = add_regs(f, &types);
    let (said, part, err, kind, cur, void) = (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let pos: Vec<Reg> = (0..fields.len()).map(|k| Reg(base + 6 + k as u32)).collect();
    let mut ops = vec![
        Opcode::JNotNull { reg: found, offset: 0 },
        Opcode::GetGlobal { dst: said, global: RefGlobal(head) },
        Opcode::Call2 { dst: said, fun: RefFun(str_add), arg0: said, arg1: name },
        Opcode::GetGlobal { dst: part, global: RefGlobal(tail) },
        Opcode::Call2 { dst: said, fun: RefFun(str_add), arg0: said, arg1: part },
        Opcode::New { dst: err },
        Opcode::MakeEnum { dst: kind, construct: RefEnumConstruct(custom), args: vec![said] },
    ];
    for (k, (field, _, _)) in fields.iter().enumerate() {
        ops.push(Opcode::GetThis { dst: cur, field: hlbc::types::RefField(cur_f) });
        ops.push(Opcode::NullCheck { reg: cur });
        ops.push(Opcode::Field { dst: pos[k], obj: cur, field: hlbc::types::RefField(*field) });
    }
    let mut args = vec![err, kind];
    args.extend(pos.iter().copied());
    ops.push(Opcode::CallN { dst: void, fun: RefFun(ctor), args });
    ops.push(Opcode::Throw { exc: err });
    let skip = ops.len() as i32 - 1;
    if let Opcode::JNotNull { offset, .. } = &mut ops[0] { *offset = skip; }
    insert_ops_at(f, 1, ops)?;
    eprintln!("inject_named_call_error: a call to a missing method names the method");
    Ok(())
}

/// Mirror EVERY engine error onto the harness socket as a `SCRIPTERR:` line by prepending
/// a socket write to the engine's one error-reporting function. All script-error catches
/// (one-shot eval, per-frame functions, keyframe scripts, the lifecycle runners) funnel
/// through it, so one front-insertion covers them all, and the same errors keep going to
/// the in-game console as before. `reg0` is the
/// message String. Guarded by a g_sock null-check (no-op before the harness connects).
#[allow(clippy::too_many_arguments)]
/// Refuse to play an animation the entity does not have, and SAY SO, instead of crashing.
///
/// Asked for an animation it does not carry, the engine leaves the object with NO animation and
/// dies on the next frame the camera bounds it -- a null access deep in the camera, with nothing
/// said about which script asked for what. The match just ends.
///
/// That is a content mistake, and content mistakes are what a mod developer spends the day
/// making: a renamed animation, a label that became its own animation, a typo. Peptide exists to
/// make them findable, so the patched engine checks the name first, reports it down the same
/// channel every other script error uses, and leaves the object on the animation it was already
/// playing. The move looks wrong, which is a bug you can see and fix, rather than a crash.
///
/// Prepended to the scripting api's `playAnimation`, which is the one door every script goes
/// through. The check asks the engine's own animation lookup, so it agrees with the play by
/// construction. Reg 5 is the function's own Bool scratch, written before the body first uses it.
fn inject_animation_guard(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    str_add: usize, nl_g: usize, sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let play = require_fn(code, "playAnimation", Some("pxf.api.EntityApi"))?;
    let has = require_fn(code, "hasAnimation", Some("pxf.api.EntityApi"))?;
    let fidx = function_index_by_findex(code, play)
        .ok_or_else(|| anyhow::anyhow!("EntityApi.playAnimation@{play} not found"))?;
    let prefix_g = add_string_const(code,
        "SCRIPTERR: playAnimation: this entity has no animation named ");
    let f = &mut code.functions[fidx];
    let (this, name, r_ok) = (Reg(0), Reg(1), Reg(5)); // reg5: the function's own Bool scratch
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_nl, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::Call2 { dst: r_ok, fun: RefFun(has), arg0: this, arg1: name },  // 0
        Opcode::JTrue { cond: r_ok, offset: 0 },                                // 1 -> play it
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },           // 2
        Opcode::JNull { reg: r_sock, offset: 0 },                               // 3 -> nobody listening
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },  // 4
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(prefix_g) },          // 5
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: name }, // 6
        Opcode::GetGlobal { dst: r_nl, global: RefGlobal(nl_g) },               // 7
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_nl }, // 8
        Opcode::Null { dst: r_null },                                           // 9
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 10
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 11
        // leave the entity on whatever it was already playing
        Opcode::Ret { ret: Reg(2) },                                            // 12
    ];
    let ret_at = 12i32;
    let after = ops.len() as i32; // first original op
    if let Opcode::JTrue { offset, .. } = &mut ops[1] { *offset = after - 1 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[3] { *offset = ret_at - 3 - 1; }
    insert_ops_front(f, ops);
    eprintln!(
        "inject_animation_guard: playAnimation@{play} now checks hasAnimation@{has} first — an \
         animation the entity does not have is reported and skipped instead of crashing the match"
    );
    Ok(())
}

/// Mirror what a script SAYS onto the harness socket as a `SCRIPTLOG:` line.
///
/// A converted script logs to say what it is doing -- "Telly Vision initialized" -- and that
/// went to the in-game console and nowhere else. From outside the game there was no way to
/// see it, which is the difference between debugging a projectile and guessing at one: a
/// probe put inside one to find out whether its update runs came back silent, and silence
/// there means nothing at all, because the log was never going to arrive either way.
///
/// Same shape as the error mirror above and the same chokepoint discipline: one front
/// insertion on the single function every log goes through, guarded on the socket being
/// connected, and the in-game console still gets its copy.
fn inject_log_socket_mirror(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    str_add: usize, nl_g: usize, sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let tilde_log = require_fn(code, "log", Some("pxf.core.$Tildebugger"))?;
    let fidx = function_index_by_findex(code, tilde_log)
        .ok_or_else(|| anyhow::anyhow!("log@{tilde_log} not found"))?;
    let scriptlog_g = add_string_const(code, "SCRIPTLOG: ");
    let f = &mut code.functions[fidx];
    let msg_reg = Reg(0);
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_name, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },
        Opcode::JNull { reg: r_sock, offset: 0 },
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(scriptlog_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: msg_reg },
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Null { dst: r_null },
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null },
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },
    ];
    let skip = ops.len() as i32;
    if let Opcode::JNull { offset, .. } = &mut ops[1] { *offset = skip - 1 - 1; }
    insert_ops_front(f, ops);
    eprintln!(
        "inject_log_socket_mirror: SCRIPTLOG socket mirror prepended; what a script says now \
         reaches the harness as well as the in-game console"
    );
    Ok(())
}

fn inject_error_socket_mirror(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    str_add: usize, nl_g: usize, sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let tilde_error = require_fn(code, "error", Some("pxf.core.$Tildebugger"))?;
    let fidx = function_index_by_findex(code, tilde_error)
        .ok_or_else(|| anyhow::anyhow!("Tildebugger.error@{tilde_error} not found"))?;
    let scripterr_g = add_string_const(code, "SCRIPTERR: ");
    let f = &mut code.functions[fidx];
    // reg0 is the error message (String) — prepend runs before the original body touches it.
    let msg_reg = Reg(0);
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_name, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },          // 0
        Opcode::JNull { reg: r_sock, offset: 0 },                              // 1 -> skip (not connected yet)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) }, // 2
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(scripterr_g) },       // 3  "SCRIPTERR: "
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: msg_reg }, // 4  + message
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },             // 5  "\n"
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 6  + "\n"
        Opcode::Null { dst: r_null },                                          // 7
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 8
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },         // 9
    ];
    let skip = ops.len() as i32;
    if let Opcode::JNull { offset, .. } = &mut ops[1] { *offset = skip - 1 - 1; }
    insert_ops_front(f, ops);
    eprintln!(
        "inject_error_socket_mirror: SCRIPTERR socket mirror prepended to Tildebugger.error@{tilde_error}; every engine/script error now also hits the Peptide TCP stream"
    );
    Ok(())
}

/// Set g_ready=true at the start of the main menu's constructor AND send a marker over
/// the harness socket so we can see when the menu is built (= content loaded).
#[allow(clippy::too_many_arguments)]
fn inject_ready_flag(
    code: &mut Bytecode, ctor_findex: usize, g_ready: usize, g_sock: usize,
    out_field: usize, write_str: usize, flush: usize, marker_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    // the loader's start: spawns the worker thread that drains the custom-content
    // load queue. Its function index drifts every recompile (a pinned one once pointed
    // at an unrelated function and crashed), so resolve by name.
    let ttm_init = find_fn(code, "init", Some("pxf.io.$ThreadTaskManager"))
        .ok_or_else(|| anyhow::anyhow!("ThreadTaskManager.init not found"))?;
    // the loader is started only if nothing has started it: a second start is a second worker
    // on the one queue, and two loads decoding at once is something the game never does
    let ttm_t = require_type(code, "pxf.io.$ThreadTaskManager")?;
    let workers_f = require_field(code, "pxf.io.$ThreadTaskManager", "workers")?;
    let array_t = require_type(code, "hl.types.ArrayObj")?;
    let ttm_g = function_index_by_findex(code, ttm_init)
        .and_then(|i| {
            let f = &code.functions[i];
            f.ops.iter().find_map(|op| match op {
                Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == ttm_t => Some(*global),
                _ => None,
            })
        })
        .ok_or_else(|| anyhow::anyhow!("the loader's own state is not reached where it starts"))?;
    let zero = hlbc::types::RefInt(add_int(code, 0));
    let fidx = function_index_by_findex(code, ctor_findex)
        .ok_or_else(|| anyhow::anyhow!("ctor @{ctor_findex} not found"))?;
    let f = &mut code.functions[fidx];
    let started = add_regs(f, &[ttm_t, array_t, ty::int(), ty::int()]);
    let (r_ttm, r_workers, r_count, r_zero) = (Reg(started), Reg(started + 1), Reg(started + 2), Reg(started + 3));
    let base = add_regs(f, &[ty::boolean(), sock_t, out_t, str_t, enc_t, ty::void()]);
    let (r_b, r_sock, r_out, r_str, r_enc, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let mut ops = vec![
        // Our injected boot path skips the screen that normally starts custom-content
        // loading. Loading custom content only queues tasks; the loader's worker thread
        // drains them, and it is normally started during engine init. We start it here
        // (when nothing has), so the worker exists to drain our queued .fra loads even
        // if the headless boot path skipped the normal init. (Verified: without it the
        // `k` pool-key dump showed only private::common, never custom. the call chain is
        // in docs/ENGINE_INTERNALS.local.md.)
        Opcode::GetGlobal { dst: r_ttm, global: ttm_g },
        Opcode::Field { dst: r_workers, obj: r_ttm, field: RefField(workers_f) },
        Opcode::NullCheck { reg: r_workers },
        Opcode::Field { dst: r_count, obj: r_workers, field: RefField(0) },
        Opcode::Int { dst: r_zero, ptr: zero },
        Opcode::JSLt { a: r_zero, b: r_count, offset: 1 }, // one is running: leave it be
        Opcode::Call0 { dst: r_ret, fun: RefFun(ttm_init) },
        // FAST BOOT: do NOT start the local custom-content load here: that scanned custom/ and loaded
        // EVERY custom character (the slow "loading all custom content" screen). We only
        // need the ONE char `s` requests, which the `s`/`l` self-bootstrap loads
        // synchronously on demand. Base/global content (vfx, stages, assists) is loaded
        // by the normal config boot, not UGC, so it's unaffected. (Was: Call0 load_ugc.)
        Opcode::Bool { dst: r_b, value: hlbc::types::ValBool(true) },
        Opcode::SetGlobal { global: RefGlobal(g_ready), src: r_b },
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },
    ];
    let idx_jnull = ops.len();
    ops.push(Opcode::JNull { reg: r_sock, offset: 0 }); // no socket -> skip send
    ops.push(Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: r_str, global: RefGlobal(marker_g) });
    ops.push(Opcode::Null { dst: r_enc });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_str, arg2: r_enc });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let n = ops.len() as i32;
    if let Opcode::JNull { offset, .. } = &mut ops[idx_jnull] { *offset = n - idx_jnull as i32 - 1; }
    let _ = (out_t, str_t, enc_t);
    insert_ops_front(f, ops);
    eprintln!("inject_ready_flag: patched ctor @{ctor_findex}");
    Ok(())
}

/// M1: inject `throw "HARNESS_PROBE_OK"` at the very start of a function, to
/// prove (a) opcode injection round-trips, (b) the function executes at boot.
fn probe_edit(code: &mut Bytecode, target_findex: usize) -> anyhow::Result<()> {
    ty::resolve(code)?;
    // Add our marker string to the constant pool (appended -> no index shifts).
    let marker = "HARNESS_PROBE_OK";
    let str_idx = code.strings.len();
    code.strings.push(hlbc::Str::from(marker));
    eprintln!("added string #{str_idx} = {marker:?}");

    let fidx = function_index_by_findex(code, target_findex)
        .ok_or_else(|| anyhow::anyhow!("function findex {target_findex} not found"))?;
    let f = &mut code.functions[fidx];
    eprintln!(
        "patching fn idx {fidx} (findex {}), name#{}, {} regs, {} ops",
        f.findex.0,
        f.name.0,
        f.regs.len(),
        f.ops.len()
    );

    // Reuse an existing String-typed register if present (type 13 == String),
    // else add a new one.
    let str_reg = match f.regs.iter().position(|t| t.0 == 13) {
        Some(i) => i as u32,
        None => {
            let i = f.regs.len() as u32;
            f.regs.push(hlbc::types::RefType(ty::string()));
            i
        }
    };
    eprintln!("using String reg {str_reg}");

    // Prepend: String rN = "HARNESS_PROBE_OK"; Throw rN
    let inject = vec![
        Opcode::String {
            dst: Reg(str_reg),
            ptr: RefString(str_idx),
        },
        Opcode::Throw {
            exc: Reg(str_reg),
        },
    ];
    insert_ops_front(f, inject);
    eprintln!("injected ops at front; now {} ops", f.ops.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn read_asset_assembles_ui_partials() {
        let html = super::read_asset("peptide_ui.html");
        assert!(html.contains("<style>") && html.contains("</style>"));
        assert!(html.contains("<script>") && html.contains("</script>"));
        assert!(html.contains("function edBatchSet("));
        assert!(html.contains("function projectValidate("));
    }
}

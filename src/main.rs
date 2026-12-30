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
mod library_manifest; // a project's library/manifest.json: its resource id and the content it declares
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
mod places; // where a project may read and write on this computer
mod pack; // `peptide pack` — build the engine package from a project's library
mod trail_engine;
mod trail_stage;
mod game_view;
mod lens; // the page under a piece of glass, as pixels the page can bend
mod plugins; // the plugins Peptide ships with: a Fraymakers half and an SSF2 half each
mod native_frames;
mod native_label;
mod native_marks;
mod native_split;
mod native_project; // the running game's picture inside Peptide's own window (macOS, Windows)
#[cfg(target_os = "macos")]
mod app_menu; // the menu bar on macOS: Edit, and a View menu of the animation editor's panels
mod menu_bar; // the menu bar on Windows and Linux: the page's File, Edit and View as the system's own
mod fray_api; // the published scripting api, from the community reference, for the code editor
mod github; // a project kept on github: signing in, a repository made for it, its changes sent as it is saved
mod github_merge; // two people's changes to one file put together: an entity by animation, a script by line
mod new_project; // a new project from one of the official Fraymakers templates
mod ssf2_new; // a new project kept in SSF2 code: a template written as an SSF2 package
mod project_check; // what is wrong with a project before the game finds out: its manifest, ids, .meta and entities
mod trail_textures; // images of the user's own that a trail is wrapped in, cut for Fraymakers and put in an SSF2 package
mod trail_update; // a project's older copy of the trail brought up to the one built in, with the changes made to it kept
mod trail_view; // `peptide trail-view` + the GUI's trail viewer: a project's trails, boxes and settings as its files state them
mod ssf2; // `peptide ssf2` — SSF2 engine model: physics ground-truth + scaling + quickboot
mod ssf2_link; // host side of the SSF2 runtime link (session/tell/log/send over file-IPC)
mod debug_target; // OOP seam: one Command vocabulary, per-engine DebugTarget backends
mod ssf2_target; // SSF2 DebugTarget backend (AVM2 reflection eval over file-IPC)
mod injections; // injection folders: scripts and hook rows a launch runs inside the game
mod patch; // the bytecode patcher: a Fraymakers build read, inspected or patched
use patch::find_type;

use hlbc::opcodes::Opcode;
use hlbc::types::{Reg, RefString};
use hlbc::Bytecode;

/// the commands the build people download answers (`overlay` is Peptide's own, so not in the help)
const RELEASE_COMMANDS: &[&str] = &["ui", "gui", "tui", "convert", "import", "pack", "export", "injection", "injections",
    "session", "tell", "log", "overlay", "help"];
/// and under `peptide ssf2`
const RELEASE_SSF2: &[&str] = &["doctor", "session", "tell", "log", "send", "help", "-h", "--help"];
const CLI_HELP: &str = "\
peptide                          the app
peptide <file>                   the app, opened on a project or an SSF2 file
peptide convert <file.ssf>       an SSF2 fighter or stage as a Fraymakers project (--help for its options)
peptide import <file.ssf>        an SSF2 package as a project kept in SSF2 code
peptide pack --project <p.fraytools> [--out <dir>]
                                 a project's Fraymakers package, as the game loads it
peptide export --project <p.fraytools> [--out <dir>] [--everywhere]
                                 a project in its own format: an SSF2 project's package (and its
                                 costume table when its colours changed), any other as pack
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
        if args.len() >= 3 && word.ends_with(".dat") && !std::path::Path::new(word).exists() {
            eprintln!("peptide: no file at {word}: give the hlboot-sdl.dat (or hlboot.dat) in the Fraymakers folder");
            std::process::exit(2);
        }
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
        Some("export") => {
            // a project in its own format: one kept in SSF2's as its package, any other as `pack` builds it
            let ssf2_project = arg_val(&args, "--project").or_else(|| args.get(2).filter(|a| !a.starts_with('-')).cloned())
                .map(|p| places::project(std::path::Path::new(&p))).transpose()?
                .inspect(|p| native_project::opened(p))
                .filter(|p| p.parent().is_some_and(|d| native_project::native_of(d) == native_project::Native::Ssf2));
            match ssf2_project {
                Some(project) => ssf2::export(&project, &args.windows(2).filter(|w| w[0] == "--out").map(|w| std::path::PathBuf::from(&w[1])).collect::<Vec<_>>(), args.iter().any(|a| a == "--everywhere"))?,
                None => { pack::pack(&args)?; }
            }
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
                    match trail_engine::live_start(std::path::Path::new(project), &serde_json::Value::Null, animation, file, &mut |n| eprintln!("trail-live-start: {n}"), Box::new(|_, _| {})) {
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
            let problems = project_check::check_read(std::path::Path::new(path), &Default::default());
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
    patch::run(&args)
}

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
    // (a test reads this checkout's own files, whatever the shell or the build folder holds)
    if cfg!(test) { return ["", "src"].map(|d| std::path::Path::new(PEPTIDE_CRATE_DIR).join(d).join(rel)).into(); }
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

/// the app's page and its script. the script is written in the page, or fetched from `script_at` where that is given
pub(crate) fn ui_page(script_at: Option<&str>) -> (String, String) {
    let ui_dir = asset_dir("ui").expect("the peptide UI folder is missing: it ships as data/ui next to the program");
    let part = |name: &str| {
        let p = ui_dir.join(name);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("peptide UI partial {} missing: {e}", p.display()))
    };
    eprintln!("peptide: loaded UI partials from {}", ui_dir.display());
    let script: String = ["dock_glass.js", "look_examples.js", "project_palette.js", "editor.js", "script_editor.js", "look_wizard.js", "app.js"].map(part).concat();
    let tag = match script_at {
        Some(at) => format!("<script crossorigin=\"anonymous\" src=\"{at}\"></script>"),
        None => format!("<script>\n{script}</script>"),
    };
    (format!("{}<style>\n{}</style>\n</head>\n{}{tag}\n</body>\n</html>\n", part("head.html"), part("styles.css"), part("body.html")), script)
}

pub(crate) fn read_asset(rel: &str) -> String {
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_page_is_put_together_with_its_script() {
        let (html, script) = super::ui_page(None);
        assert!(html.contains("<style>") && html.contains("</style>"));
        assert!(html.contains("<script>") && html.contains("</script>"));
        assert!(html.contains("function edBatchSet("));
        assert!(html.contains("function projectValidate("));
        assert!(html.contains(&script));
    }

    /// windows takes a page of 2 MB at most, counted in base64, and the app does not open past it
    #[test]
    fn the_page_windows_is_given_fits() {
        let (html, script) = super::ui_page(Some(crate::lens::SCRIPT_AT));
        assert!(html.contains(crate::lens::SCRIPT_AT) && !html.contains("function edBatchSet(") && script.contains("function edBatchSet("));
        assert!(html.len().div_ceil(3) * 4 < 1024 * 1024, "the page is {} bytes", html.len());
    }
}

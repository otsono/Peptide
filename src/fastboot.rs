//! fastboot — the SINGLE definition of "what a quick boot launches".
//!
//! A quick (fast / headless) boot lands the engine straight in a live match instead
//! of parking the link at READY. The start-match is socket-driven on both engines
//! (Fraymakers `s`, SSF2 `SPAWN`+`GO`), so SOMETHING has to fire it once the engine is
//! ready. That decision — *whether* to autostart, *which* character, and the exact
//! launch command — used to live in four places (FM CLI, SSF2 CLI, FM GUI page-JS,
//! SSF2 GUI host) that didn't even agree. This module is the one home for it, shared by
//! every frontend (CLI + GUI) and parameterized by engine. Tweak fastboot here and both
//! the CLI and the GUI move together.
//!
//! The command is expressed in the engine-agnostic `spawn …` vocabulary (the same one a
//! user types); each transport translates it on the way out (FM: `command_to_wire` →
//! socket; SSF2: `run_command` → reflection). So this module never touches a socket.
//!
//! ── Quick-boot feature parity (OOP seam: shared policy here, per-engine integrations) ──
//!
//! A quick boot is a SET of features. The decision/orchestration is engine-agnostic and
//! lives host-side (this module + the session layer); each feature's *implementation* is
//! owned by the platform-specific integration, because they're different bytecode VMs.
//! Keep this table honest when either engine's quick boot changes:
//!
//!   Feature                 Fraymakers (src/patch/)              SSF2 (crates/…/abc_inject.rs)
//!   ─────────────────────   ──────────────────────────────────   ──────────────────────────────────
//!   skip menus / title      no-op the final boot load-step        inject_quickboot rewrites the
//!                           (skip Title + ugc load)                initial-menu entry point
//!   preload match assets     bake char + the `s` handler           inject_quickboot queues the
//!                           resolves + fetches stage/assist        char + stage assets up front
//!   loading presentation     the start-match path builds + shows   inject_quickboot shows a loading
//!     (boot → match)         a loading screen (NATIVE; see note)    screen, held until the match starts
//!   readiness signal         READY at boot complete                responsiveness heuristic
//!                                                                   (disclaimer is skipped)
//!   auto-spawn into match    `command(Fraymakers, …)` → `s`         `command(Ssf2, …)` → `spawn`
//!
//! NOTE on FM loading presentation: the start-match path already builds and shows the loading
//! screen on the quick-boot path, but it is not visibly held -- under investigation whether the
//! factory is unset on a fast boot or the screen merely flashes because the `s` handler
//! pre-fetches the match content. SSF2's is held because its on-demand asset decrypt genuinely
//! takes seconds.

use crate::config::Config;
use crate::arg_val;

/// Which engine a boot is targeting. The transport/streaming differences live in the
/// session layers; here we only need it to pick the right launch command shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    Fraymakers,
    Ssf2,
}

/// The inputs that decide a quick boot, independent of CLI-vs-GUI. `char_name` is the
/// explicitly chosen character (CLI `--char`, GUI picked project); `None` falls back to
/// the configured default. `full` = a bare link boot (CLI `--full`/`--attach`, GUI
/// "regular boot") that must NOT autostart — you drive it by hand.
#[derive(Clone, Debug, Default)]
pub struct BootOptions {
    pub char_name: Option<String>,
    /// CLI `--stage`. Overrides the configured stage for BOTH the patch-time bake and the
    /// autostart command, so the stage that gets loaded is the stage that gets launched.
    pub stage_name: Option<String>,
    /// CLI `--assist`. Overrides the configured assist for BOTH the patch-time bake and the
    /// autostart command.
    pub assist_name: Option<String>,
    pub full: bool,
}

impl BootOptions {
    /// Build from CLI args. `--full`, `--no-boot`, and `--attach` all mean "link only,
    /// no autostart"; `--char X`, `--stage X`, and `--assist X` set the match content
    /// (else the config defaults are used).
    pub fn from_cli(args: &[String]) -> Self {
        let full = args.iter().any(|a| a == "--full" || a == "--no-boot" || a == "--attach");
        let char_name = arg_val(args, "--char");
        let stage_name = arg_val(args, "--stage");
        let assist_name = arg_val(args, "--assist");
        BootOptions { char_name, stage_name, assist_name, full }
    }
}

/// The canonical start-match command for a quick boot, or `None` to NOT autostart
/// (a `--full`/link boot, or no character available). The ONE place this is decided.
///
/// The character/stage/assist all come from the same source the bake uses (CLI `--char`
/// or the config default + `Config::stage()`/`assist()`), so a fast boot launches exactly
/// what was baked. Stage/assist are made EXPLICIT for Fraymakers on purpose: the engine's
/// `s` handler only fetch-loads the args it's given, so omitting them leaves their content
/// refs null → the null-namespace crash. SSF2 resolves its stage from config inside
/// `Ssf2Target::spawn`, so only the character is needed.
pub fn command(engine: Engine, opts: &BootOptions) -> Option<String> {
    if opts.full {
        return None;
    }
    let cfg = Config::load();
    // CLI `--char` may itself be a comma roster; else fall back to the configured roster
    // (`FRAY_ROSTER`/config `roster`, single `current_char` when unset). SSF2 has a cast of
    // its own, so it falls back to its own default: a fighter the game does not have makes a
    // match that never starts (the stage draws, its class never runs), and every stage-only
    // SSF2 session used to open on the other engine's fighter.
    let ch = opts.char_name.clone().unwrap_or_else(|| match engine {
        Engine::Fraymakers => cfg.roster(),
        Engine::Ssf2 => cfg.ssf2_char(),
    });
    let ch = ch.trim();
    if ch.is_empty() {
        return None;
    }
    Some(match engine {
        // Spawn the full roster (up to 4 players). A SINGLE char is mirrored to an explicit
        // 2-char roster: a lone player lets the engine fall back to its native default player 2,
        // which freezes the match on frame 1; an explicit player 2 loads fine. A multi-char
        // roster is passed through untouched.
        Engine::Fraymakers => {
            let roster = if ch.contains(',') { ch.to_string() } else { format!("{ch},{ch}") };
            let stage = opts.stage_name.clone().unwrap_or_else(|| cfg.stage());
            let assist = opts.assist_name.clone().unwrap_or_else(|| cfg.assist());
            format!("spawn {roster} {stage} {assist}")
        }
        // SSF2 also supports the full roster (Ssf2Target::spawn builds an N-slot versus Game),
        // so pass the comma roster through unchanged. A `--stage` is passed on when given, the
        // same as for Fraymakers — without it the two engines boot different stages from the
        // same command, which makes a cross-engine comparison compare the wrong things.
        // Assists are Fraymakers-only, so there's no third token here.
        Engine::Ssf2 => match opts.stage_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(stage) => format!("spawn {ch} {stage}"),
            None => format!("spawn {ch}"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(parts: &[&str]) -> Vec<String> { parts.iter().map(|s| s.to_string()).collect() }

    /// what a boot with these arguments launches, on a machine set up with a roster, a stage and an assist of its own
    fn launched(engine: Engine, args: &[&str]) -> Option<String> {
        let kept = Config { roster: "kept_a, kept_b".into(), current_ssf2_char: "kept_c".into(), stage: "kept_stage".into(), assist: "kept_assist".into(), ssf2_stage: "kept_yard".into(), ..Config::default() };
        crate::config::with(kept, || command(engine, &BootOptions::from_cli(&argv(args))))
    }

    #[test]
    fn a_boot_asked_for_in_full_or_with_no_fighter_starts_no_match() {
        for engine in [Engine::Fraymakers, Engine::Ssf2] {
            for args in [&["--full"][..], &["--no-boot"], &["--attach"], &["--full", "--char", "hero"], &["--char", "   "]] {
                assert_eq!(launched(engine, args), None, "{engine:?} {args:?}");
            }
        }
    }

    /// Fraymakers is always told both players, the stage and the assist: it only loads what it is given, and a
    /// lone player leaves the second to the game
    #[test]
    fn fraymakers_is_told_the_whole_match() {
        for (args, want) in [
            (&["--char", "hero"][..], "spawn hero,hero kept_stage kept_assist"),
            (&["--char", "hero,rival"], "spawn hero,rival kept_stage kept_assist"),
            (&["--char", "hero,rival,hero,rival"], "spawn hero,rival,hero,rival kept_stage kept_assist"),
            (&["--char", "hero", "--stage", "yard"], "spawn hero,hero yard kept_assist"),
            (&["--char", "hero", "--stage", "yard", "--assist", "drone"], "spawn hero,hero yard drone"),
            (&[], "spawn kept_a,kept_b kept_stage kept_assist"),
        ] {
            assert_eq!(launched(Engine::Fraymakers, args).as_deref(), Some(want));
        }
        // (nothing kept: the game's own)
        assert_eq!(command(Engine::Fraymakers, &BootOptions::default()).unwrap(),
            format!("spawn {0},{0} {1} {2}", crate::config::DEFAULT_FIGHTER, crate::config::DEFAULT_STAGE, crate::config::DEFAULT_ASSIST));
    }

    /// SSF2 is told a stage only when one was asked for, has no assists, and falls back to a fighter of its own cast
    #[test]
    fn ssf2_is_told_the_fighters_and_the_stage_asked_for() {
        for (args, want) in [
            (&["--char", "hero"][..], "spawn hero"),
            (&["--char", "hero,rival,third"], "spawn hero,rival,third"),
            (&["--char", "hero", "--stage", "yard", "--assist", "drone"], "spawn hero yard"),
            (&["--char", "hero", "--stage", " "], "spawn hero"),
            (&[], "spawn kept_c"),
        ] {
            assert_eq!(launched(Engine::Ssf2, args).as_deref(), Some(want));
        }
    }
}

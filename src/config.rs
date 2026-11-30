//! Persisted Peptide configuration + the resolver layer that the rest of the
//! binary reads through.
//!
//! Stored as JSON in the platform config dir:
//!   macOS:   ~/Library/Application Support/peptide/config.json
//!   Windows: %APPDATA%\peptide\config.json
//!   Linux:   ~/.config/peptide/config.json
//!
//! Peptide had no persisted config before — everything was env vars
//! (`FRAY_DIR`, `FRAY_CHAR`, …) plus per-OS defaults. Those env vars still win
//! (back-compat + scripting), then the persisted config, then a built-in default.
//! The setup screen writes this file; the engine harness reads it via the
//! resolver methods so there is one source of truth.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::platform;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    // ── Setup-screen fields ──────────────────────────────────────────────
    /// True once the user has completed the setup wizard at least once. Drives
    /// the first-run wizard: the GUI shows Setup until this is set, even if the
    /// paths happen to autodetect, so the user can confirm/customize them.
    pub configured: bool,
    /// Fraymakers Steam install dir (was the `FRAY_DIR` env var only).
    pub fraymakers_root: String,
    /// FrayTools path — a `.app` bundle on macOS or the executable elsewhere.
    pub fraytools_path: String,
    /// SSF2 application path — the `SSF2.app` bundle on macOS or the executable
    /// elsewhere. Empty = autodetect (was the `PEPTIDE_SSF2_APP` env var only).
    /// Lets "Launch Peptide" target SSF2 with the same console as Fraymakers.
    pub ssf2_app: String,
    /// SSF2 spawn stage id (the SSF2 analogue of `stage`; stage names differ per
    /// engine). Empty = "battlefield".
    pub ssf2_stage: String,
    /// Legacy: the active character. No longer a setup field — the character to
    /// launch is chosen per-launch by picking a `.fraytools` project. Kept for
    /// back-compat (config round-trips) and the `FRAY_CHAR`/CLI fallback path.
    pub current_char: String,

    /// The SSF2-side character id, kept apart from `current_char` because the rosters do not
    /// overlap. Empty = fall back to the ssf2 default.
    #[serde(default)]
    pub current_ssf2_char: String,
    /// Fast-boot roster: comma-separated character ids (up to 4) the quick boot
    /// launches as players 1..N. Empty = mirror the active `current_char`. The
    /// `FRAY_ROSTER` env wins over this. See [`Config::roster`].
    pub roster: String,
    /// Output directory for converted characters (per-char output = `<output>/<char>`).
    pub output_dir: String,

    // ── Converter knobs ────────────────
    /// Optional explicit `misc.ssf` path (empty = auto-detect next to input).
    pub misc_ssf: String,
    /// Auto-add the Fraymakers `custom/<Char>` folder to publish settings.
    pub fraymakers_auto_publish: bool,
    /// Whether the one-time Fraymakers publish prompt has been answered.
    pub fraymakers_prompt_decided: bool,

    // ── Engine-launch knobs (were env-only: FRAY_STAGE/ASSIST/BOOT) ───────
    pub stage: String,
    pub assist: String,
    /// The launch screen's "remember for next quick boot": its stage and assist picks are kept in
    /// `stage`/`assist` while this is on, and cleared back to the defaults when it is off.
    pub remember_launch: bool,
    /// the remembered match picks as the launch screen holds them (a fighter id or a project
    /// path, an assist id; empty = the default), restored the next time it opens
    pub launch_p1: String,
    pub launch_p2: String,
    pub launch_a1: String,
    pub launch_a2: String,
    pub boot_name: String,
    /// HashLink runtime binary name inside the Fraymakers install. Empty = per-OS
    /// default (`Fraymakers.exe` on Windows, `hl` elsewhere). Steam renames the
    /// HashLink runtime to the game name on Windows, so it's not `hl.exe` there.
    pub engine_name: String,
    /// The local port Peptide reaches FrayTools on. 0 = default (9222). Override when
    /// 9222 is already taken by another program on this machine.
    pub fraytools_debug_port: u16,
}

/// The stage and assist a Fraymakers quick boot uses when nothing else is picked.
pub const DEFAULT_STAGE: &str = "thespire";
/// The fighter each player of a quick boot gets when none is picked.
pub const DEFAULT_FIGHTER: &str = "commandervideo";
pub const DEFAULT_ASSIST: &str = "commandervideoassist";

fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("peptide").join("config.json"))
}

impl Config {
    pub fn load() -> Config {
        if let Some(p) = config_path() {
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(cfg) = serde_json::from_str::<Config>(&text) {
                    return cfg;
                }
            }
        }
        Config::default()
    }

    pub fn save(&self) {
        if let Some(p) = config_path() {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(text) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(&p, text);
            }
        }
    }

    /// Delete the persisted config so the next `load()` returns defaults — used by
    /// the Setup screen's "Reset to defaults" button to reopen the first-run wizard.
    pub fn reset() {
        if let Some(p) = config_path() {
            let _ = std::fs::remove_file(p);
        }
    }

    // ── Resolvers (env override → config → default) ──────────────────────
    // The harness (ui.rs / gui.rs) reads through these so env vars keep working
    // for back-compat and scripting, persisted config fills the gap, and a
    // built-in default is the last resort.

    /// Fraymakers install dir. `FRAY_DIR` env → config → per-OS Steam default.
    pub fn fraymakers_root(&self) -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("FRAY_DIR") {
            return Some(PathBuf::from(d));
        }
        if !self.fraymakers_root.trim().is_empty() {
            return Some(platform::game_folder(&self.fraymakers_root, "Fraymakers"));
        }
        platform::default_fraymakers_root()
    }

    /// Resolved FrayTools executable. config (`.app` resolved) → per-OS default.
    pub fn fraytools_exe(&self) -> Option<PathBuf> {
        if !self.fraytools_path.is_empty() {
            return Some(PathBuf::from(platform::resolve_fraytools_exe(&self.fraytools_path)));
        }
        platform::default_fraytools_exe()
    }

    /// Public Fraymakers API type definitions. `PEPTIDE_FM_API_TYPES` env →
    /// per-OS default. `None` when FrayTools isn't installed here, in which case
    /// the checks that use it skip rather than fail.
    pub fn fraymakers_api_types(&self) -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("PEPTIDE_FM_API_TYPES") {
            return Some(PathBuf::from(d));
        }
        platform::default_fraymakers_api_types()
    }

    /// SSF2 application path. `PEPTIDE_SSF2_APP` env → config → autodetect.
    /// Returns the bundle/executable path the SSF2 patcher operates on; `None`
    /// when nothing is configured and autodetect finds no install.
    pub fn ssf2_app(&self) -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("PEPTIDE_SSF2_APP") {
            return Some(platform::ssf2_install(&d.to_string_lossy()));
        }
        if !self.ssf2_app.is_empty() {
            return Some(platform::ssf2_install(&self.ssf2_app));
        }
        platform::default_ssf2_app()
    }

    /// SSF2 spawn stage id. `PEPTIDE_SSF2_STAGE` env → config → "battlefield".
    pub fn ssf2_stage(&self) -> String {
        if let Ok(s) = std::env::var("PEPTIDE_SSF2_STAGE") {
            if !s.is_empty() { return s; }
        }
        if !self.ssf2_stage.is_empty() { return self.ssf2_stage.clone(); }
        "battlefield".to_string()
    }

    /// Active FRAYMAKERS character. `FRAY_CHAR` env → config → "commandervideo" (base-game
    /// default). (was "impostor", but impostor crashes the game on match load — see the open TODO.)
    ///
    /// SSF2 has an entirely different cast, so it takes its own default: see [`Config::ssf2_char`].
    pub fn char_name(&self) -> String {
        if let Ok(c) = std::env::var("FRAY_CHAR") {
            if !c.is_empty() { return c; }
        }
        if !self.current_char.is_empty() { return self.current_char.clone(); }
        DEFAULT_FIGHTER.to_string()
    }

    /// Active SSF2 character. `SSF2_CHAR` env → config → "sandbag".
    ///
    /// A separate default from [`Config::char_name`] on purpose: the two engines share no roster,
    /// so a fraymakers id names nobody in ssf2 and the launch fails on a character that cannot
    /// exist. sandbag is the id this repo tests against on both sides.
    pub fn ssf2_char(&self) -> String {
        if let Ok(c) = std::env::var("SSF2_CHAR") {
            if !c.is_empty() { return c; }
        }
        if !self.current_ssf2_char.is_empty() { return self.current_ssf2_char.clone(); }
        "sandbag".to_string()
    }

    /// Fast-boot roster: the comma-separated character ids a quick boot launches
    /// as players 1..N (up to 4). `FRAY_ROSTER` env → config `roster` → fall back
    /// to a single [`Config::char_name`]. Whitespace-trimmed; empty entries dropped.
    /// A single entry means a 1-character roster (fastboot mirrors it to dodge the
    /// native-default-p2 freeze — see [`crate::fastboot::command`]).
    pub fn roster(&self) -> String {
        let raw = std::env::var("FRAY_ROSTER").ok().filter(|s| !s.is_empty())
            .or_else(|| (!self.roster.is_empty()).then(|| self.roster.clone()));
        match raw {
            Some(r) => r.split(',').map(str::trim).filter(|c| !c.is_empty())
                .collect::<Vec<_>>().join(","),
            None => self.char_name(),
        }
    }

    /// Stage id. `FRAY_STAGE` env → config → "thespire" (a real, loadable base-game stage).
    pub fn stage(&self) -> String {
        if let Ok(s) = std::env::var("FRAY_STAGE") {
            if !s.is_empty() { return s; }
        }
        if !self.stage.is_empty() { return self.stage.clone(); }
        DEFAULT_STAGE.to_string()
    }

    /// Assist id. `FRAY_ASSIST` env → config → "commandervideoassist".
    pub fn assist(&self) -> String {
        if let Ok(a) = std::env::var("FRAY_ASSIST") {
            if !a.is_empty() { return a; }
        }
        if !self.assist.is_empty() { return self.assist.clone(); }
        DEFAULT_ASSIST.to_string()
    }

    /// Boot bytecode filename. `FRAY_BOOT` env → config → "hlboot-sdl.dat".
    pub fn boot_name(&self) -> String {
        if let Ok(b) = std::env::var("FRAY_BOOT") {
            if !b.is_empty() { return b; }
        }
        if !self.boot_name.is_empty() { return self.boot_name.clone(); }
        "hlboot-sdl.dat".to_string()
    }

    /// The boot bytecode inside the install `dir`. an explicit `FRAY_BOOT` / config name is
    /// taken as given; otherwise the first of the builds the game ships that is present (the
    /// SDL build, then the plain one), so an install that only carries `hlboot.dat` still boots.
    pub fn boot_file(&self, dir: &std::path::Path) -> PathBuf {
        let named = self.boot_name();
        let from_env = std::env::var("FRAY_BOOT").is_ok_and(|b| !b.is_empty());
        let from_config = !self.boot_name.is_empty() && self.boot_name != "hlboot-sdl.dat";
        if from_env || from_config {
            return dir.join(named);
        }
        ["hlboot-sdl.dat", "hlboot.dat"].iter().map(|n| dir.join(n)).find(|p| p.is_file())
            .unwrap_or_else(|| dir.join(named))
    }

    /// HashLink runtime binary name. `FRAY_ENGINE` env → config → per-OS default
    /// (`Fraymakers.exe` on Windows, `hl` elsewhere). Steam renames the HashLink
    /// runtime to the game name when packaging for Windows, so it is NOT `hl.exe`
    /// there; macOS/Linux ship the runtime as `hl`.
    pub fn engine_name(&self) -> String {
        if let Ok(e) = std::env::var("FRAY_ENGINE") {
            if !e.is_empty() { return e; }
        }
        if !self.engine_name.is_empty() { return self.engine_name.clone(); }
        if cfg!(target_os = "windows") { "Fraymakers.exe".to_string() } else { "hl".to_string() }
    }

    /// The FrayTools port. `PEPTIDE_FT_DEBUG_PORT` env → config → 9222. Lets a user
    /// move it off 9222 when another program already holds that port.
    pub fn fraytools_debug_port(&self) -> u16 {
        if let Ok(p) = std::env::var("PEPTIDE_FT_DEBUG_PORT") {
            if let Ok(n) = p.trim().parse::<u16>() {
                if n != 0 { return n; }
            }
        }
        if self.fraytools_debug_port != 0 { return self.fraytools_debug_port; }
        9222
    }

    /// Output directory for conversions. config → "./characters".
    pub fn output_dir(&self) -> PathBuf {
        if !self.output_dir.is_empty() {
            return PathBuf::from(&self.output_dir);
        }
        PathBuf::from("./characters")
    }

    /// True when the required setup paths resolve to something usable: the
    /// Fraymakers root exists and FrayTools resolves to an existing exe. The
    /// character is NOT part of setup anymore (it is chosen at launch time by
    /// picking a `.fraytools` project), so it is not checked here.
    pub fn setup_complete(&self) -> bool {
        let fray_ok = self.fraymakers_root().map(|p| p.is_dir()).unwrap_or(false);
        let ft_ok = self.fraytools_exe().map(|p| p.is_file()).unwrap_or(false);
        fray_ok && ft_ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let cfg = Config {
            configured: true,
            fraymakers_root: "/games/Fraymakers".into(),
            fraytools_path: "/Applications/FrayTools.app".into(),
            ssf2_app: "/Applications/SSF2.app".into(),
            ssf2_stage: "finaldestination".into(),
            current_char: "mario".into(),
            current_ssf2_char: "sandbag".into(),
            roster: "mario,sandbag".into(),
            output_dir: "/work/out".into(),
            misc_ssf: "/ssfs/misc.ssf".into(),
            fraymakers_auto_publish: true,
            fraymakers_prompt_decided: true,
            stage: "battlefield".into(),
            assist: "someassist".into(),
            boot_name: "hlboot-sdl.dat".into(),
            engine_name: String::new(),
            fraytools_debug_port: 0,
            remember_launch: true,
            launch_p1: "/work/out/mario/mario.fraytools".into(),
            launch_p2: String::new(),
            launch_a1: "someassist".into(),
            launch_a2: String::new(),
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.current_char, "mario");
        assert_eq!(back.fraytools_path, "/Applications/FrayTools.app");
        assert!(back.fraymakers_auto_publish);
        assert_eq!(back.stage, "battlefield");
        assert_eq!(back.roster, "mario,sandbag");
    }

    #[test]
    fn roster_falls_back_to_char_name_and_normalizes() {
        // FRAY_ROSTER env is not set in this test process, so config drives roster().
        let mut cfg = Config { current_char: "mario".into(), ..Config::default() };
        // empty roster -> single active char
        assert_eq!(cfg.roster(), "mario");
        // explicit roster is trimmed + empty entries dropped
        cfg.roster = " sandbag , mario ,, zelda ".into();
        assert_eq!(cfg.roster(), "sandbag,mario,zelda");
    }

    #[test]
    fn missing_fields_default_and_are_lenient() {
        // A partial config (old/forward-compat) must load, not error.
        let back: Config = serde_json::from_str(r#"{"current_char":"fox"}"#).unwrap();
        assert_eq!(back.current_char, "fox");
        assert_eq!(back.fraymakers_root, "");
        assert!(!back.fraymakers_auto_publish);
    }

    #[test]
    fn output_dir_falls_back_to_characters() {
        let cfg = Config::default();
        assert_eq!(cfg.output_dir(), PathBuf::from("./characters"));
        let cfg = Config { output_dir: "/x/y".into(), ..Default::default() };
        assert_eq!(cfg.output_dir(), PathBuf::from("/x/y"));
    }

    #[test]
    fn setup_incomplete_with_bogus_paths() {
        // Nonexistent paths → setup not complete (independent of any env vars,
        // since explicit non-empty fields take precedence over env/defaults...
        // except FRAY_DIR/FRAY_CHAR env could still satisfy those two. We assert
        // the FrayTools leg, which has no env override, fails on a bogus path.
        let cfg = Config {
            fraytools_path: "/no/such/fraytools/binary".into(),
            ..Default::default()
        };
        assert!(!cfg.fraytools_exe().map(|p| p.is_file()).unwrap_or(false));
        assert!(!cfg.setup_complete());
    }
}

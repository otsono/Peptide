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
}

/// the two builds of itself Fraymakers ships: the one that draws with SDL, on every system, and the
/// one that draws with DirectX, on Windows
pub const SDL_BOOT: &str = "hlboot-sdl.dat";
pub const DIRECTX_BOOT: &str = "hlboot.dat";

/// The stage and assist a Fraymakers quick boot uses when nothing else is picked.
pub const DEFAULT_STAGE: &str = "thespire";
/// The fighter each player of a quick boot gets when none is picked.
pub const DEFAULT_FIGHTER: &str = "commandervideo";
pub const DEFAULT_ASSIST: &str = "commandervideoassist";

/// where projects go when none is set: `~/Documents/Peptide` (the home folder when there is no
/// documents folder).
pub fn default_output_dir() -> PathBuf {
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir).join("Peptide")
}

fn config_path() -> Option<PathBuf> {
    if cfg!(test) { return None; }
    dirs::config_dir().map(|d| d.join("peptide").join("config.json"))
}

/// what the shell sets, over what is saved. a test sees neither: it has the defaults, or what it says itself (`with`)
fn env_os(name: &str) -> Option<std::ffi::OsString> { if cfg!(test) { None } else { std::env::var_os(name) } }
fn env(name: &str) -> Option<String> { env_os(name)?.into_string().ok().filter(|v| !v.is_empty()) }

#[cfg(test)]
thread_local! { static SAID: std::cell::RefCell<Option<Config>> = const { std::cell::RefCell::new(None) }; }

/// `f` with `cfg` as what `Config::load()` answers on this thread
#[cfg(test)]
pub fn with<T>(cfg: Config, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Config>);
    impl Drop for Back { fn drop(&mut self) { SAID.with(|s| *s.borrow_mut() = self.0.take()); } }
    let _back = Back(SAID.with(|s| s.borrow_mut().replace(cfg)));
    f()
}

impl Config {
    pub fn load() -> Config {
        #[cfg(test)]
        if let Some(said) = SAID.with(|s| s.borrow().clone()) { return said; }
        if let Some(p) = config_path() {
            if let Ok(text) = std::fs::read_to_string(&p) {
                match serde_json::from_str::<Config>(&text) {
                    Ok(cfg) => return cfg,
                    Err(e) => {
                        eprintln!("peptide: warning: could not parse {}: {e}", p.display());
                        let backup = p.with_extension("json.corrupt");
                        if !backup.exists() {
                            let _ = std::fs::copy(&p, &backup);
                        }
                    }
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
                let _ = crate::platform::write_atomic(&p, text);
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
        if let Some(d) = env_os("FRAY_DIR") {
            return Some(PathBuf::from(d));
        }
        if !self.fraymakers_root.trim().is_empty() {
            return Some(platform::game_folder(&self.fraymakers_root, "Fraymakers"));
        }
        platform::default_fraymakers_root()
    }

    /// the Fraymakers folder where it holds the game (its boot file), not just a path that was typed.
    /// anything that writes to the game's folders asks this one
    pub fn fraymakers_installed(&self) -> Option<PathBuf> {
        self.fraymakers_root().filter(|d| self.boot_file(d).is_file())
    }

    /// the SSF2 install where it holds the game
    pub fn ssf2_installed(&self) -> Option<PathBuf> {
        self.ssf2_app().filter(|a| crate::ssf2::ssf2_swf_path(a).is_file())
    }

    /// whether a folder entered in Settings holds the game, forgiving what `game_folder` forgives.
    pub fn holds_fraymakers(&self, entered: &str) -> bool {
        !entered.trim().is_empty() && self.boot_file(&platform::game_folder(entered, "Fraymakers")).is_file()
    }

    /// whether a folder entered in Settings has both builds of the game to pick from. only Windows
    /// can: the DirectX one runs nowhere else, though the other systems' installs carry its file
    pub fn picks_graphics(&self, entered: &str) -> bool {
        cfg!(windows) && has_both_builds(&platform::game_folder(entered, "Fraymakers"))
    }

    /// Fraymakers' folder, or what to say where the game isn't there
    pub fn fraymakers_needed(&self) -> Result<PathBuf, String> {
        self.fraymakers_installed().ok_or_else(|| not_found("Fraymakers", "folder", self.fraymakers_root()))
    }

    /// the SSF2 install, or what to say where the game isn't there
    pub fn ssf2_needed(&self) -> Result<PathBuf, String> {
        self.ssf2_installed().ok_or_else(|| not_found("SSF2", "path", self.ssf2_app()))
    }

    /// whether what is entered in Settings holds SSF2, forgiving what `ssf2_install` forgives.
    pub fn holds_ssf2(entered: &str) -> bool {
        !entered.trim().is_empty() && crate::ssf2::ssf2_swf_path(&platform::ssf2_install(entered)).is_file()
    }

    /// whether what is entered in Settings for `game` holds it
    pub fn holds(&self, game: &str, entered: &str) -> bool {
        match game { "ssf2" => Config::holds_ssf2(entered), _ => self.holds_fraymakers(entered) }
    }

    /// SSF2 application path. `PEPTIDE_SSF2_APP` env → config → autodetect.
    /// Returns the bundle/executable path the SSF2 patcher operates on; `None`
    /// when nothing is configured and autodetect finds no install.
    pub fn ssf2_app(&self) -> Option<PathBuf> {
        if let Some(d) = env_os("PEPTIDE_SSF2_APP") {
            return Some(platform::ssf2_install(&d.to_string_lossy()));
        }
        if !self.ssf2_app.is_empty() {
            return Some(platform::ssf2_install(&self.ssf2_app));
        }
        platform::default_ssf2_app()
    }

    /// SSF2 spawn stage id. `PEPTIDE_SSF2_STAGE` env → config → "battlefield".
    pub fn ssf2_stage(&self) -> String {
        if let Some(s) = env("PEPTIDE_SSF2_STAGE") { return s; }
        if !self.ssf2_stage.is_empty() { return self.ssf2_stage.clone(); }
        "battlefield".to_string()
    }

    /// Active FRAYMAKERS character. `FRAY_CHAR` env → config → "commandervideo" (base-game
    /// default).
    ///
    /// SSF2 has an entirely different cast, so it takes its own default: see [`Config::ssf2_char`].
    pub fn char_name(&self) -> String {
        if let Some(c) = env("FRAY_CHAR") { return c; }
        if !self.current_char.is_empty() { return self.current_char.clone(); }
        DEFAULT_FIGHTER.to_string()
    }

    /// Active SSF2 character. `SSF2_CHAR` env → config → "sandbag".
    ///
    /// A separate default from [`Config::char_name`] on purpose: the two engines share no roster,
    /// so a fraymakers id names nobody in ssf2 and the launch fails on a character that cannot
    /// exist. sandbag is the id this repo tests against on both sides.
    pub fn ssf2_char(&self) -> String {
        if let Some(c) = env("SSF2_CHAR") { return c; }
        if !self.current_ssf2_char.is_empty() { return self.current_ssf2_char.clone(); }
        "sandbag".to_string()
    }

    /// Fast-boot roster: the comma-separated character ids a quick boot launches
    /// as players 1..N (up to 4). `FRAY_ROSTER` env → config `roster` → fall back
    /// to a single [`Config::char_name`]. Whitespace-trimmed; empty entries dropped.
    /// A single entry means a 1-character roster (fastboot mirrors it to dodge the
    /// native-default-p2 freeze — see [`crate::fastboot::command`]).
    pub fn roster(&self) -> String {
        let raw = env("FRAY_ROSTER")
            .or_else(|| (!self.roster.is_empty()).then(|| self.roster.clone()));
        match raw {
            Some(r) => r.split(',').map(str::trim).filter(|c| !c.is_empty())
                .collect::<Vec<_>>().join(","),
            None => self.char_name(),
        }
    }

    /// Stage id. `FRAY_STAGE` env → config → "thespire" (a real, loadable base-game stage).
    pub fn stage(&self) -> String {
        if let Some(s) = env("FRAY_STAGE") { return s; }
        if !self.stage.is_empty() { return self.stage.clone(); }
        DEFAULT_STAGE.to_string()
    }

    /// Assist id. `FRAY_ASSIST` env → config → "commandervideoassist".
    pub fn assist(&self) -> String {
        if let Some(a) = env("FRAY_ASSIST") { return a; }
        if !self.assist.is_empty() { return self.assist.clone(); }
        DEFAULT_ASSIST.to_string()
    }

    /// Boot bytecode filename. `FRAY_BOOT` env → config → "hlboot-sdl.dat".
    pub fn boot_name(&self) -> String {
        if let Some(b) = env("FRAY_BOOT") { return b; }
        if !self.boot_name.is_empty() { return self.boot_name.clone(); }
        SDL_BOOT.to_string()
    }

    /// The boot bytecode inside the install `dir`. an explicit `FRAY_BOOT`, or a config name of
    /// neither build the game ships, is taken as given; otherwise the build Settings has, or the
    /// other where that one is not there, so an install that only carries one still boots.
    pub fn boot_file(&self, dir: &std::path::Path) -> PathBuf {
        let named = self.boot_name();
        if env("FRAY_BOOT").is_some() || ![SDL_BOOT, DIRECTX_BOOT].contains(&named.as_str()) {
            return dir.join(named);
        }
        let other = if named == DIRECTX_BOOT { SDL_BOOT } else { DIRECTX_BOOT };
        [named.as_str(), other].iter().map(|n| dir.join(n)).find(|p| p.is_file())
            .unwrap_or_else(|| dir.join(named))
    }

    /// HashLink runtime binary name. `FRAY_ENGINE` env → config → per-OS default
    /// (`Fraymakers.exe` on Windows, `hl` elsewhere). Steam renames the HashLink
    /// runtime to the game name when packaging for Windows, so it is NOT `hl.exe`
    /// there; macOS/Linux ship the runtime as `hl`.
    pub fn engine_name(&self) -> String {
        if let Some(e) = env("FRAY_ENGINE") { return e; }
        if !self.engine_name.is_empty() { return self.engine_name.clone(); }
        if cfg!(target_os = "windows") { "Fraymakers.exe".to_string() } else { "hl".to_string() }
    }

    /// output directory for conversions and new projects: config, else `~/Documents/Peptide`.
    /// always absolute, since an app opened from Finder runs from `/`: a relative saved value
    /// (older configs held `./characters`) is taken under the default's parent folder.
    pub fn output_dir(&self) -> PathBuf {
        let saved = self.output_dir.trim();
        if saved.is_empty() { return default_output_dir(); }
        let p = PathBuf::from(saved);
        if p.is_absolute() { return p; }
        if let (Some(rest), Some(home)) = (saved.strip_prefix("~/"), dirs::home_dir()) { return home.join(rest); }
        let base = default_output_dir().parent().map(PathBuf::from).unwrap_or_else(default_output_dir);
        base.join(p.components().filter(|c| !matches!(c, std::path::Component::CurDir)).collect::<PathBuf>())
    }
}

fn has_both_builds(dir: &std::path::Path) -> bool { [SDL_BOOT, DIRECTX_BOOT].iter().all(|n| dir.join(n).is_file()) }

/// (the page offers Settings beside any message that names it)
fn not_found(game: &str, what: &str, at: Option<PathBuf>) -> String {
    format!("{game} wasn't found{}. Set the {game} {what} in Settings.", at.map(|p| format!(" at {}", p.display())).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let cfg = Config {
            configured: true,
            fraymakers_root: "/games/Fraymakers".into(),
            ssf2_app: "/games/SSF2.app".into(),
            ssf2_stage: "plain".into(),
            current_char: "hero".into(),
            current_ssf2_char: "rival".into(),
            roster: "hero,rival".into(),
            output_dir: "/work/out".into(),
            misc_ssf: "/ssfs/misc.ssf".into(),
            fraymakers_auto_publish: true,
            fraymakers_prompt_decided: true,
            stage: "yard".into(),
            assist: "someassist".into(),
            boot_name: DIRECTX_BOOT.into(),
            engine_name: String::new(),
            remember_launch: true,
            launch_p1: "/work/out/hero/hero.fraytools".into(),
            launch_p2: String::new(),
            launch_a1: "someassist".into(),
            launch_a2: String::new(),
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!((back.current_char.as_str(), back.stage.as_str(), back.roster.as_str()), ("hero", "yard", "hero,rival"));
        assert!(back.fraymakers_auto_publish);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }

    #[test]
    fn roster_falls_back_to_char_name_and_normalizes() {
        let mut cfg = Config { current_char: "hero".into(), ..Config::default() };
        // empty roster -> single active char
        assert_eq!(cfg.roster(), "hero");
        // explicit roster is trimmed + empty entries dropped
        cfg.roster = " rival , hero ,, third ".into();
        assert_eq!(cfg.roster(), "rival,hero,third");
    }

    #[test]
    fn a_test_has_the_defaults_or_what_it_says_never_this_machines() {
        assert_eq!(serde_json::to_value(Config::load()).unwrap(), serde_json::to_value(Config::default()).unwrap());
        assert_eq!((Config::load().fraymakers_root(), Config::load().ssf2_app()), (None, None));
        // (nor is there a file a test could save over)
        assert_eq!(config_path(), None);
        with(Config { stage: "yard".into(), ..Config::default() }, || assert_eq!(Config::load().stage(), "yard"));
        assert_eq!(Config::load().stage(), DEFAULT_STAGE);
    }

    #[test]
    fn missing_fields_default_and_are_lenient() {
        // A partial config (old/forward-compat) must load, not error.
        let back: Config = serde_json::from_str(r#"{"current_char":"guest"}"#).unwrap();
        assert_eq!(back.current_char, "guest");
        assert_eq!(back.fraymakers_root, "");
        assert!(!back.fraymakers_auto_publish);
    }

    #[test]
    fn output_dir_is_always_absolute() {
        let cfg = Config::default();
        assert_eq!(cfg.output_dir(), default_output_dir());
        assert!(cfg.output_dir().is_absolute());
        // (a path that is absolute on this system: one from the root has no drive on Windows)
        let kept = if cfg!(windows) { r"C:\x\y" } else { "/x/y" };
        let cfg = Config { output_dir: kept.into(), ..Default::default() };
        assert_eq!(cfg.output_dir(), PathBuf::from(kept));
        // an older relative value is kept, under the default's parent, never the process's cwd
        let cfg = Config { output_dir: "./characters".into(), ..Default::default() };
        assert!(cfg.output_dir().is_absolute() && cfg.output_dir().ends_with("characters"));
        assert_eq!(cfg.output_dir().parent(), default_output_dir().parent());
    }

    #[test]
    fn the_build_picked_is_the_one_run_where_it_is_there() {
        let dir = std::env::temp_dir().join(format!("peptide-builds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let runs = |name: &str| Config { boot_name: name.into(), ..Default::default() }.boot_file(&dir).file_name().unwrap().to_string_lossy().into_owned();
        // (one build in the folder is the one run, whichever is picked)
        std::fs::write(dir.join(DIRECTX_BOOT), "").unwrap();
        assert_eq!((runs(""), runs(SDL_BOOT), runs(DIRECTX_BOOT)), (DIRECTX_BOOT.into(), DIRECTX_BOOT.into(), DIRECTX_BOOT.into()));
        assert!(!has_both_builds(&dir));
        std::fs::write(dir.join(SDL_BOOT), "").unwrap();
        assert_eq!((runs(""), runs(SDL_BOOT), runs(DIRECTX_BOOT)), (SDL_BOOT.into(), SDL_BOOT.into(), DIRECTX_BOOT.into()));
        assert!(has_both_builds(&dir));
        assert_eq!(Config::default().picks_graphics(&dir.display().to_string()), cfg!(windows));
        std::fs::remove_file(dir.join(DIRECTX_BOOT)).unwrap();
        assert_eq!((runs(DIRECTX_BOOT), runs("mine.dat")), (SDL_BOOT.into(), "mine.dat".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_game_counts_only_where_its_files_are() {
        let dir = std::env::temp_dir().join(format!("peptide-games-{}", std::process::id()));
        let (fray, ssf2) = (dir.join("Fraymakers"), dir.join("SSF2.app"));
        let cfg = Config { fraymakers_root: fray.display().to_string(), ssf2_app: ssf2.display().to_string(), ..Default::default() };
        let swf = crate::ssf2::ssf2_swf_path(&ssf2);
        std::fs::create_dir_all(&fray).unwrap();
        std::fs::create_dir_all(swf.parent().unwrap()).unwrap();
        // (a folder that is there but holds no game is not one)
        assert_eq!((cfg.fraymakers_installed(), cfg.ssf2_installed()), (None, None));
        assert_eq!(cfg.ssf2_needed().unwrap_err(), format!("SSF2 wasn't found at {}. Set the SSF2 path in Settings.", ssf2.display()));
        assert_eq!(Config::default().fraymakers_needed().unwrap_err(), "Fraymakers wasn't found. Set the Fraymakers folder in Settings.");
        std::fs::write(fray.join("hlboot.dat"), "").unwrap();
        std::fs::write(swf, "").unwrap();
        assert_eq!((cfg.fraymakers_installed(), cfg.ssf2_installed()), (Some(fray), Some(ssf2.clone())));
        assert!(Config::holds_ssf2(&ssf2.display().to_string()) && !Config::holds_ssf2(" "));
        assert_eq!((Config::default().fraymakers_installed(), Config::default().ssf2_installed()), (None, None));
        let _ = std::fs::remove_dir_all(dir);
    }
}

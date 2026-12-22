//! injections: folders a user installs that add to what Peptide does in a game, in the same script
//! language the debugger speaks, on either engine.
//!
//! an injection is a folder with a `injection.jsonc` beside its scripts:
//!
//! ```jsonc
//! {
//!   "id": "hit-counter",            // the folder's name, and how a launch names it
//!   "name": "Hit counter",
//!   "version": "0.1.0",
//!   "author": "who wrote it",
//!   "category": "Training",        // one word or two, how the menu groups it
//!   "description": "counts the hits each fighter lands",
//!   "engines": ["fraymakers", "ssf2"],
//!   "online_safe": true,            // true: fine against anyone. "fallback": fine against
//!                                   // anyone, works only when every player has it. false:
//!                                   // every player needs it (also write "changes_match": true)
//!   "scripts": ["main.hsx"],        // loaded after commands.hsx, in this order
//!   "hooks": { "fraymakers": [], "ssf2": [] },  // more rows of the hooks.jsonc kind
//!   "peptide": {                    // what it adds to Peptide itself
//!     "script": "peptide.hsx",      // its own code, run in the app
//!     "commands": [ { "name": "hitcount", "help": "hits each fighter has taken", "run": "hitCounter()" } ],
//!     "panels":   [ { "title": "Hits", "listen": "hit-counter" } ]
//!   }
//! }
//! ```
//!
//! a command is a word typed at the debugger that runs the injection's script in the game
//! (`$1`, `$2`... are the words typed after it, `$*` all of them). Peptide's own words win: an
//! injection cannot take one over. a panel shows, in the app, the
//! latest thing the script sent Peptide on its channel: `Peptide.send("hit-counter", text)`, which a
//! script can call from any listener. that is how something that happens in the game reaches
//! Peptide.
//!
//! `"script"` is the injection's own code on Peptide's side, in the same script language. the
//! app runs it in a sandboxed frame. it hears what the game sent
//! (`Peptide.addEventListener("channel", func)`), runs script in the game over the connection
//! Peptide already holds (`Peptide.eval("p0.getX()", func)`), and reaches other programs with
//! `Peptide.connect(address)`, a connection that retries by itself and speaks JSON. that is the
//! link between the game and anything else. what it is given is `src/peptide_side/frame.js`.
//!
//! `"images": ["marker.png"]` lists PNG files of the folder a script can draw
//! (`draw.image(x, y, "marker.png")`).
//!
//! where a script needs something inside the game, Peptide gives it a plain name
//! (`Peptide.getFrameRate()`): the path to it is a row in `wrappers.rs`, not something the
//! script spells out.
//!
//! a script can also override a function of the game, written as a class with `override
//! function` and `super`, and name a class of the game with `import` (`overrides.rs`). work a
//! script is too slow for, the manifest hands to Peptide's own patcher: `"native": [...]`
//! (`native_parts.rs`).
//!
//! installed injections live in the injections folder (`injections_dir`). a launch runs the ones named in
//! `PEPTIDE_INJECTIONS` (`--inject a,b` on a session, the app's Injections menu): their hook rows
//! are added to the patch, and their scripts are loaded into the game's interpreter.
//!
//! the ones anybody can install are listed by a registry: a public repository whose `index.json`
//! names each injection, its files and their checksums (`fetch_index`, `install_listed`).

mod cli;
#[cfg(test)]
mod freshness;
mod launch;
#[cfg(test)]
mod api_notes;
mod manifest;
pub mod native_parts;
mod overrides;
mod registry;
pub mod wrappers;

pub use cli::cmd;
pub use launch::{
    added_commands, choose, chosen, enabled, expand_command, hook_rows, hooks_on, imports, installed, launch_also, launch_with, override_left_out, overrides, too_new,
    overrides_left_out, panels, peptide_scripts, scripts_for,
};
pub use overrides::{short_name, Override, MOST_ARGS};
pub use manifest::{engine_name, injections_dir, read, read_jsonc, too_old_for, AddedCommand, Injection, Panel};
pub use registry::{fetch_index, index_url, install_listed, remove, MARKETPLACE_URL};

#[cfg(test)]
mod tests {
    use super::manifest::{wrapped, OnlineSafe};
    use super::*;
    use std::path::Path;

    /// the tests that set which injections are on take turns: the variables are the whole process's
    static CHOSEN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn injection_in(dir: &Path, manifest: &str, script: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("injection.jsonc"), manifest).unwrap();
        std::fs::write(dir.join("main.hsx"), script).unwrap();
    }

    #[test]
    fn an_injection_made_for_a_newer_peptide_is_said_to_be() {
        use super::manifest::{is_newer, THIS_PEPTIDE};
        assert!(is_newer("1.2.0", "1.1.9") && is_newer("0.10.0", "0.9.2") && is_newer("1.0.1", "1.0"));
        assert!(!is_newer("1.1.9", "1.2.0") && !is_newer("1.2", "1.2.0") && !is_newer("", "0.1.0"));
        assert!(too_old_for("999.0.0").is_some_and(|why| why.contains("needs Peptide 999.0.0")));
        assert!(too_old_for(THIS_PEPTIDE).is_none() && too_old_for("").is_none());
    }

    #[test]
    fn the_injections_that_come_with_peptide_are_listed_first_and_do_something() {
        let _turn = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
        let all = installed();
        assert!(all.len() >= 4 && all[..4].iter().all(|s| s.built_in));
        for own in all.iter().filter(|s| s.built_in) {
            assert!(!own.native.is_empty() || !own.scripts.is_empty(), "{} does nothing", own.id);
        }
        std::env::remove_var("PEPTIDE_HOOKS");
        std::env::set_var("PEPTIDE_INJECTIONS", "better-rollback,fps-limiter-fix");
        assert!(!hooks_on(), "one that is only native parts listens at no hook");
        assert!(native_parts::on("fraymakers", native_parts::ROLLBACK_IMPROVEMENTS));
        assert!(native_parts::on("fraymakers", native_parts::FPS_LIMITER_FIX), "better rollback brings the limiter fix");
        assert!(native_parts::on("fraymakers", native_parts::ROLLBACK_AUDIO), "better rollback brings the sound fix");
        assert!(native_parts::unknown("fraymakers").is_empty());
        std::env::remove_var("PEPTIDE_INJECTIONS");
        assert!(!native_parts::on("fraymakers", native_parts::ROLLBACK_IMPROVEMENTS));
    }

    #[test]
    fn an_injection_adds_a_command_and_a_panel_to_peptide() {
        let _turn = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("peptide-injection-test3-{}", std::process::id()));
        let manifest = r#"{ "id": "counter", "engines": ["ssf2"], "scripts": ["main.hsx"],
            "peptide": { "commands": [ { "name": "count", "run": "counter($1, '$*')" } ],
                         "panels": [ { "title": "Count", "listen": "counter" } ] } }"#;
        injection_in(&base.join("counter"), manifest, "");
        let read_back = read(&base.join("counter")).unwrap();
        assert_eq!((read_back.commands.len(), read_back.panels[0].listen.as_str()), (1, "counter"));
        std::env::set_var("PEPTIDE_INJECTIONS_DIR", &base);
        std::env::set_var("PEPTIDE_INJECTIONS", "counter");
        assert_eq!(expand_command("count", &["p1", "now"]).as_deref(), Some("counter(p1, 'p1 now')"));
        assert!(expand_command("other", &[]).is_none());
        std::env::remove_var("PEPTIDE_INJECTIONS");
        std::env::remove_var("PEPTIDE_INJECTIONS_DIR");
        // a command is one word
        let two_words = r#"{ "id": "bad", "engines": ["ssf2"], "scripts": [],
            "peptide": { "commands": [ { "name": "two words", "run": "x()" } ] } }"#;
        injection_in(&base.join("bad"), two_words, "");
        assert!(read(&base.join("bad")).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_registry_offers_the_newest_version_this_peptide_runs() {
        use sha2::Digest;
        let _turn = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("peptide-injection-test4-{}", std::process::id()));
        let manifest = |version: &str| format!(r#"{{ "id": "counter", "version": "{version}", "engines": ["ssf2"], "scripts": ["main.hsx"] }}"#);
        // the files of each version, kept apart the way the registry keeps them at their own commit
        let files = |dir: &str, version: &str| {
            injection_in(&base.join(dir).join("counter"), &manifest(version), "");
            let sum = |name: &str| sha2::Sha256::digest(std::fs::read(base.join(dir).join("counter").join(name)).unwrap())
                .iter().map(|b| format!("{b:02x}")).collect::<String>();
            serde_json::json!([{ "path": "injection.jsonc", "sha256": sum("injection.jsonc") }, { "path": "main.hsx", "sha256": sum("main.hsx") }])
        };
        let (new, middle, old) = (files("new", "3.0.0"), files("middle", "2.0.0"), files("old", "1.0.0"));
        let url = |dir: &str| format!("file://{}", base.join(dir).display());
        let index = serde_json::json!({ "base": "new", "injections": [
            { "id": "counter", "version": "3.0.0", "description": "newest", "needs_peptide": "999.0.0", "engines": ["ssf2"],
              "online_safe": true, "files": new, "older": [
                { "version": "2.0.0", "description": "middle", "needs_peptide": "998.0.0", "files": middle, "base": url("middle") },
                { "version": "1.0.0", "description": "oldest", "needs_peptide": "0.1.0", "files": old, "base": url("old") } ] },
            { "id": "unreachable", "version": "1.0.0", "needs_peptide": "999.0.0", "engines": ["ssf2"], "files": new } ] });
        std::fs::write(base.join("index.json"), index.to_string()).unwrap();
        std::env::set_var("PEPTIDE_INJECTIONS_INDEX", url("index.json"));
        std::env::set_var("PEPTIDE_INJECTIONS_DIR", base.join("installed"));

        let listed = fetch_index().unwrap();
        // the newest this Peptide runs, saying what it is held back from, and the row's own word where the version says nothing
        let counter = listed.iter().find(|l| l.id == "counter").unwrap();
        assert_eq!((counter.version.as_str(), counter.description.as_str()), ("1.0.0", "oldest"));
        assert_eq!(counter.held_back, Some(("3.0.0".into(), "999.0.0".into())));
        assert!(matches!(counter.online_safe, manifest::OnlineSafe::Yes) && counter.engines == ["ssf2"]);
        // one it runs no version of is offered as it is, to say what it needs
        let unreachable = listed.iter().find(|l| l.id == "unreachable").unwrap();
        assert!(unreachable.held_back.is_none() && too_old_for(&unreachable.needs_peptide).is_some());
        // installing takes that version's own files, checked against its own checksums
        assert_eq!(install_listed("counter").unwrap().version, "1.0.0");
        assert!(install_listed("unreachable").err().is_some_and(|why| why.contains("needs Peptide 999.0.0")));

        std::env::remove_var("PEPTIDE_INJECTIONS_DIR");
        std::env::remove_var("PEPTIDE_INJECTIONS_INDEX");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn online_safe_reads_three_ways_and_the_older_field() {
        let of = |text: &str| OnlineSafe::of(&serde_json::from_str(text).unwrap());
        assert_eq!(of(r#"{"online_safe": true}"#), Ok(OnlineSafe::Yes));
        assert_eq!(of(r#"{"online_safe": "fallback"}"#), Ok(OnlineSafe::Fallback));
        assert_eq!(of(r#"{"online_safe": false, "changes_match": true}"#), Ok(OnlineSafe::No));
        assert!(of(r#"{"online_safe": "yes"}"#).is_err());
        // a manifest written before online_safe
        assert_eq!(of(r#"{"changes_match": false}"#), Ok(OnlineSafe::Yes));
        assert_eq!(of(r#"{"changes_match": true}"#), Ok(OnlineSafe::No));
        // one that says nothing is not safe online
        assert_eq!(of("{}"), Ok(OnlineSafe::No));
    }

    #[test]
    fn an_injection_reads_and_wraps() {
        let dir = std::env::temp_dir().join(format!("peptide-injection-test-{}", std::process::id())).join("counter");
        let manifest = r#"// a comment
            { "id": "counter", "engines": ["ssf2"], "scripts": ["main.hsx"], "online_safe": true,
              "hooks": { "ssf2": [ { "name": "x" } ] } }"#;
        injection_in(&dir, manifest, "var n = 0;");
        let s = read(&dir).unwrap();
        assert_eq!((s.id.as_str(), s.name.as_str(), s.online_safe), ("counter", "counter", OnlineSafe::Yes));
        let w = wrapped(&s, &s.scripts[0].1);
        assert!(w.starts_with("INJECTION = \"counter\";") && w.contains("var n = 0;"));
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_injection_cannot_name_a_script_outside_its_folder_or_an_odd_id() {
        let base = std::env::temp_dir().join(format!("peptide-injection-test2-{}", std::process::id()));
        injection_in(&base.join("a"), "{ \"id\": \"a\", \"engines\": [\"ssf2\"], \"scripts\": [\"../x.hsx\"] }", "");
        assert!(read(&base.join("a")).is_err());
        injection_in(&base.join("b"), "{ \"id\": \"b\\\"; boom\", \"engines\": [\"ssf2\"], \"scripts\": [] }", "");
        assert!(read(&base.join("b")).is_err());
        injection_in(&base.join("c"), "{ \"id\": \"c\", \"scripts\": [] }", "");
        assert!(read(&base.join("c")).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }
}

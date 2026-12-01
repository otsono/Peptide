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
//!   "changes_match": false,         // true: it alters what a match computes, so two players
//!                                   // only stay in step if both run it
//!   "scripts": ["main.hsx"],        // loaded after commands.hsx, in this order
//!   "hooks": { "fraymakers": [], "ssf2": [] },  // more rows of the hooks.jsonc kind
//!   "peptide": {                    // what it adds to Peptide itself
//!     "commands": [ { "name": "hitcount", "help": "hits each fighter has taken", "run": "hitCounter()" } ],
//!     "panels":   [ { "title": "Hits", "listen": "hit-counter" } ]
//!   }
//! }
//! ```
//!
//! a command is a word typed at the debugger that runs the injection's script in the game
//! (`$1`, `$2`... are the words typed after it, `$*` all of them). Peptide's own words win: an
//! injection cannot take one over. a panel shows, in the app, the
//! latest thing the script told Peptide on its channel: `tell("hit-counter", text)`, which a
//! script can call from any hook. that is how something that happens in the game reaches
//! Peptide.
//!
//! installed injections live in the injections folder (`injections_dir`). a launch runs the ones named in
//! `PEPTIDE_INJECTIONS` (`--inject a,b` on a session, the app's Injections menu): their hook rows
//! are added to the patch, and their scripts are loaded into the game's interpreter.
//!
//! the ones anybody can install are listed by a registry: a public repository whose `index.json`
//! names each injection, its files and their checksums (`fetch_index`, `install_listed`).

mod built_in;
mod cli;
mod launch;
mod manifest;
mod registry;

pub use cli::cmd;
pub use launch::{
    added_commands, choose, chosen, enabled, expand_command, hook_rows, hooks_on, installed, launch_with, panels,
};
pub use manifest::{engine_name, injections_dir, read, read_jsonc, wrapped, AddedCommand, Injection, Panel};
pub use registry::{fetch_index, index_url, install_listed, remove};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn injection_in(dir: &Path, manifest: &str, script: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("injection.jsonc"), manifest).unwrap();
        std::fs::write(dir.join("main.hsx"), script).unwrap();
    }

    #[test]
    fn built_in_injections_are_listed_first_and_need_no_hooks() {
        let all = installed();
        assert!(all.len() >= 3 && all[..3].iter().all(|s| s.built_in));
        assert!(read(Path::new("anywhere/better-rollback")).unwrap().built_in);
        std::env::remove_var("PEPTIDE_HOOKS");
        std::env::set_var("PEPTIDE_INJECTIONS", "better-rollback,unlocked-fps");
        assert!(!hooks_on());
        assert!(enabled("fraymakers").is_empty());
        std::env::remove_var("PEPTIDE_INJECTIONS");
    }

    #[test]
    fn an_injection_adds_a_command_and_a_panel_to_peptide() {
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
    fn an_injection_reads_and_wraps() {
        let dir = std::env::temp_dir().join(format!("peptide-injection-test-{}", std::process::id())).join("counter");
        let manifest = r#"// a comment
            { "id": "counter", "engines": ["ssf2"], "scripts": ["main.hsx"],
              "hooks": { "ssf2": [ { "name": "x" } ] } }"#;
        injection_in(&dir, manifest, "var n = 0;");
        let s = read(&dir).unwrap();
        assert_eq!((s.id.as_str(), s.name.as_str(), s.changes_match), ("counter", "counter", false));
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

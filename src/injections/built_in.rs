//! the injections that come with Peptide: changes it makes to the game itself as it patches.

use super::Injection;

/// The injections that come with Peptide. Each is a change Peptide itself makes to the game as it
/// patches it (in Rust, not a script), switched by the setting named here; listing them as injections
/// puts every optional change to a launch in one place.
pub(super) struct BuiltIn {
    pub(super) id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    /// the setting the patcher reads, and what it holds with the injection on and off (`None`: unset)
    setting: &'static str,
    on: Option<&'static str>,
    off: Option<&'static str>,
    /// on until the Injections menu says otherwise
    pub(super) default_on: bool,
}

pub(super) const BUILT_IN: &[BuiltIn] = &[
    BuiltIn {
        id: "better-rollback",
        name: "Better Rollback",
        category: "Netplay",
        description: "A match that rolls back runs better on this machine: a rollback whose \
            inputs were guessed right is not replayed, and a sound a rollback replays carries on \
            instead of starting over. Checked in local matches only, not yet online against a \
            game without it.",
        setting: "PEPTIDE_ROLLBACK_IMPROVEMENTS", on: Some("1"), off: None, default_on: false,
    },
    BuiltIn {
        id: "unlocked-fps",
        name: "Unlocked FPS",
        category: "Display",
        description: "Draws motion between ticks, so a display faster than 60 Hz shows every \
            refresh. The match is unchanged and shown one tick late. May cause motion sickness: \
            Fraymakers moves its camera a lot, and at a higher frame rate that is more \
            noticeable. Turn it off if you feel unwell.",
        setting: "PEPTIDE_SMOOTH_MOTION", on: Some("1"), off: None, default_on: false,
    },
    BuiltIn {
        id: "more-hscript-errors",
        name: "More Hscript Errors",
        category: "Debugging",
        description: "Shows script errors the game would swallow, with their line and where \
            they came from, in the game's console.",
        // on is how the patcher runs with nothing set: only off is written down
        setting: "PEPTIDE_ENGINE_LOGGING", on: None, off: Some("0"), default_on: true,
    },
];

pub(super) fn built_in(id: &str) -> Option<&'static BuiltIn> {
    BUILT_IN.iter().find(|b| b.id == id)
}

pub(super) fn built_in_injection(b: &BuiltIn) -> Injection {
    Injection {
        id: b.id.into(),
        name: b.name.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        author: "Peptide".into(),
        category: b.category.into(),
        description: b.description.into(),
        engines: vec!["fraymakers".into()],
        changes_match: false,
        scripts: Vec::new(),
        hooks: serde_json::Value::Null,
        commands: Vec::new(),
        panels: Vec::new(),
        built_in: true,
    }
}

/// Switch the built-in injections' settings to match a list of ids. `only_on` leaves a setting
/// that is already on alone (a command line's own flag may have set it).
pub(super) fn set_built_ins(ids: &[&str], only_on: bool) {
    let set = |name: &str, value: Option<&str>| match value {
        Some(v) => std::env::set_var(name, v),
        None => std::env::remove_var(name),
    };
    for b in BUILT_IN {
        if ids.contains(&b.id) {
            set(b.setting, b.on);
        } else if !only_on {
            set(b.setting, b.off);
        }
    }
}

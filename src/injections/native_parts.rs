//! native parts: work an injection asks Peptide's own patcher to do.
//!
//! an injection is script wherever script will do. where it will not (too slow, or a change
//! to the game no script can make), its manifest names the part it leaves to Peptide:
//!
//! ```jsonc
//! "native": ["draw-objects-between-ticks", "fps-limiter-fix"]
//! ```
//!
//! that is the only way a part is switched on by a person: the injections that come with
//! Peptide (`injections/built-in`) are manifests that name one or two of these and nothing
//! else. nothing outside this file describes a part.
//!
//! each part also has a setting the patcher reads, which is how a test or a session's own
//! flag switches one on with no injection.

use super::launch::enabled;
use super::Injection;

/// a part, and the setting that switches it
pub struct NativePart {
    pub name: &'static str,
    setting: &'static str,
    /// what the setting holds with the part on and off (`None`: unset)
    on: Option<&'static str>,
    off: Option<&'static str>,
}

/// a rollback whose inputs were guessed right is not replayed.
pub const ROLLBACK_IMPROVEMENTS: &str = "rollback-improvements";
/// a sound a rollback replays carries on from where it was instead of starting over. more than
/// one injection may name it.
pub const ROLLBACK_AUDIO: &str = "rollback-audio";
/// an online match that has lost inputs asks for them after a few ticks, not after about three
/// seconds. it is the game's own request, so a player without it answers.
pub const ROLLBACK_RESEND: &str = "rollback-resend";

/// every packet of inputs ends with the frame this side holds everyone's inputs up to, and once
/// every other player sends that too, a packet carries every frame since the oldest of theirs
/// (between the game's own amount and the prediction limit's worth). an unpatched game reads
/// past the four bytes; with one in the match, packets are what they would be without this.
pub const ROLLBACK_ACKS: &str = "rollback-acks";

/// the match works out whether it is behind the other players on every tick, not only once it
/// has stopped to wait for them, so a drift is caught up while it is small.
pub const ROLLBACK_TIME_SYNC: &str = "rollback-time-sync";
/// where every object stood on its last two ticks, drawn between them on each frame. hundreds
/// of objects a tick is too many calls for a script, so this half of unlocked fps is here and
/// the rest (the camera, the pace) is script.
pub const DRAW_OBJECTS_BETWEEN_TICKS: &str = "draw-objects-between-ticks";
/// with vsync off, the game's loop runs at the rate it is asked for. as shipped it falls short.
pub const FPS_LIMITER_FIX: &str = "fps-limiter-fix";
/// script errors the game would swallow are shown. on unless something says off: a session
/// with no injections at all still shows them.
pub const MORE_HSCRIPT_ERRORS: &str = "more-hscript-errors";

/// two things SSF2 redoes on every frame are done once: a fighter's pictures are recoloured
/// for its costume when they first show, and a ground query with no options of its own shares
/// one set where it made a new one each call. neither changes what a match computes.
pub const ENGINE_SLOWDOWN_FIXES: &str = "engine-slowdown-fixes";

/// the game's online matchmaking is switched off: its entry in the online menu is greyed out
/// and does nothing. Peptide asks for this itself whenever an injection that is not safe online
/// is on, so a match that would fall out of step with a stranger's cannot be started. a lobby
/// with people you chose is left alone.
pub const NO_MATCHMAKING: &str = "no-matchmaking";

const NATIVE_PARTS: &[NativePart] = &[
    NativePart { name: ROLLBACK_IMPROVEMENTS, setting: "PEPTIDE_ROLLBACK_IMPROVEMENTS", on: Some("1"), off: None },
    NativePart { name: ROLLBACK_AUDIO, setting: "PEPTIDE_ROLLBACK_AUDIO", on: Some("1"), off: None },
    NativePart { name: ROLLBACK_RESEND, setting: "PEPTIDE_ROLLBACK_RESEND", on: Some("1"), off: None },
    NativePart { name: ROLLBACK_ACKS, setting: "PEPTIDE_ROLLBACK_ACKS", on: Some("1"), off: None },
    NativePart { name: ROLLBACK_TIME_SYNC, setting: "PEPTIDE_ROLLBACK_TIME_SYNC", on: Some("1"), off: None },
    NativePart { name: DRAW_OBJECTS_BETWEEN_TICKS, setting: "PEPTIDE_SMOOTH_OBJECTS", on: Some("1"), off: None },
    NativePart { name: FPS_LIMITER_FIX, setting: "PEPTIDE_FPS_LIMITER_FIX", on: Some("1"), off: None },
    NativePart { name: NO_MATCHMAKING, setting: "PEPTIDE_NO_MATCHMAKING", on: Some("1"), off: None },
    NativePart { name: ENGINE_SLOWDOWN_FIXES, setting: "PEPTIDE_ENGINE_SLOWDOWN_FIXES", on: Some("1"), off: None },
    NativePart { name: MORE_HSCRIPT_ERRORS, setting: "PEPTIDE_ENGINE_LOGGING", on: None, off: Some("0") },
];

/// whether this launch does the part: its setting is on, or an injection of the launch names it
pub fn on(engine: &str, part: &str) -> bool {
    let by_setting = NATIVE_PARTS.iter().find(|known| known.name == part)
        .is_some_and(|known| known.on.is_some() && std::env::var(known.setting).ok().as_deref() == known.on);
    by_setting || names(&enabled(engine), part)
}

fn names(injections: &[Injection], part: &str) -> bool {
    injections.iter().any(|injection| injection.native.iter().any(|asked| asked == part))
}

/// Whether an injection of this launch is not safe against an opponent who does not have it:
/// with one on, the game is kept out of matchmaking.
pub fn not_safe_online(engine: &str) -> bool {
    enabled(engine).iter().any(|injection| injection.online_safe == super::manifest::OnlineSafe::No)
}

/// Set every part's setting from the injections that are on. `only_on` leaves a setting that
/// is already on alone (a command line's own flag may have set it).
pub fn set_from(injections: &[Injection], only_on: bool) {
    let set = |name: &str, value: Option<&str>| match value {
        Some(v) => std::env::set_var(name, v),
        None => std::env::remove_var(name),
    };
    for part in NATIVE_PARTS {
        if names(injections, part.name) {
            set(part.setting, part.on);
        } else if !only_on {
            set(part.setting, part.off);
        }
    }
}

/// the parts this launch's injections ask for that Peptide does not have, said for each
pub fn unknown(engine: &str) -> Vec<String> {
    let known = |asked: &String| NATIVE_PARTS.iter().any(|part| part.name == asked);
    enabled(engine).iter()
        .flat_map(|injection| injection.native.iter().filter(|asked| !known(asked))
            .map(|asked| format!("{}: Peptide has no native part {asked:?}", injection.id)).collect::<Vec<_>>())
        .collect()
}

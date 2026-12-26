//! Tests for the JSONC-loaded mapping tables and the helpers that consume
//! them. Catches accidental regressions in:
//!   - the JSONC parser (`strip_jsonc`)
//!   - the cached accessors (`character_animations`, `character_stats`,
//!     `character_hitbox_stats`, `api_commands`)
//!   - the per-stat scaling / offset / derivation logic that
//!     CharacterStats.hx generation depends on
//!   - the SSF2→FM hitbox field-name canon + isframe flag

use ssf2_converter::mappings::{
    api_commands, character_animations, character_hitbox_stats,
    character_stats, evaluate_stat_derivation,
};
use std::collections::BTreeMap;

// ─── JSONC accessors load cleanly ────────────────────────────────────────

#[test]
fn animations_table_loads() {
    let a = character_animations();
    // ssf2_to_fm must contain at least the canonical SSF2 names.
    assert!(a.ssf2_to_fm.contains_key("stand"),
        "`stand` must be in the SSF2→FM animation table");
    assert!(a.ssf2_to_fm.contains_key("a_air"),
        "`a_air` must be in the SSF2→FM animation table");
    // Fraymakers' canonical standing-state animation is named `stand`
    // (CState.STAND; see the official character template's AnimationStats.hx,
    // which defines `stand: {}` and has no `idle` motion), so ssf2_to_fm maps
    // `stand → stand`.
    assert_eq!(a.ssf2_to_fm.get("stand").map(String::as_str), Some("stand"));
}

#[test]
fn a_stat_is_read_by_its_names_in_order() {
    let s = character_stats();
    let of = |f: &str| s.keys_for(f).iter().map(String::as_str).collect::<Vec<_>>();
    assert_eq!(of("weight"), ["weight1", "weight"]);
    assert_eq!(of("gravity"), ["gravity"]);
    assert_eq!(of("fall_speed"), ["max_ySpeed", "fallSpeed"]);
    assert_eq!(of("walk_speed"), ["norm_xSpeed", "walkSpeed"]);
    assert_eq!(of("max_jumps"), ["max_jump", "maxJumps"]);
    assert_eq!(of("a_totally_unconfigured_stat"), Vec::<&str>::new());
}

/// a world 1.3 the size, at 60 frames for 30: a speed is 1.3 / 2 of itself, an acceleration 1.3 / 4,
/// and neither has a floor
#[test]
fn a_physics_stat_scales_by_size_and_rate() {
    let s = character_stats();
    assert_eq!((s.scaling.size_multiplier, s.scaling.velocity_scale(), s.scaling.accel_scale()), (1.3, 0.65, 0.325));
    let near = |name: &str, raw: f64, want: f64| assert!((s.scale(name, raw) - want).abs() < 1e-9, "{name} of {raw} is {}, not {want}", s.scale(name, raw));
    for speed in ["speed", "jump", "walk", "dash", "fall"] { near(speed, 10.0, 6.5); near(speed, 0.0, 0.0); }
    for accel in ["gravity", "air_friction", "friction", "walk_accel", "air_accel"] { near(accel, 2.0, 0.65); near(accel, 0.0, 0.0); }
    near("not_a_physics_stat", 7.0, 7.0);
}

#[test]
fn stats_offset_max_jumps_plus_one() {
    let s = character_stats();
    // SSF2 max_jump counts midair jumps; FM counts total jumps. The
    // canonical offset is +1.
    assert_eq!(s.offset("max_jumps"), 1,
        "max_jumps offset should be +1 to bridge SSF2/FM jump semantics");
}

#[test]
fn stats_offset_default_zero() {
    let s = character_stats();
    assert_eq!(s.offset("a_totally_unconfigured_stat"), 0,
        "unconfigured offsets must default to 0");
}

#[test]
fn stats_constants_are_literals_and_a_missing_one_shows() {
    let s = character_stats();
    assert_eq!(s.constant("friction"), "0.57");
    assert_eq!(s.constant("shieldFrontNineSliceContent"), "\"global::vfx.vfx_shield_front\"");
    assert_eq!(s.constant("attackVoiceIds"), "[]");
    assert_eq!(s.constant("__not_in_jsonc__"), "0 /*MISSING:__not_in_jsonc__*/");
}

#[test]
fn a_derived_stat_is_worked_out_from_its_variables() {
    let of = |name: &str, vars: &[(&str, f64)]| evaluate_stat_derivation(name, &vars.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>());
    // 0.55 of the jump
    assert!((of("shortHopSpeed", &[("jump_speed", 10.0)]).unwrap() - 5.5).abs() < 1e-9);
    // five times the larger of the two
    assert_eq!(of("aerialSpeedCap", &[("air_mobility_raw", 1.0), ("aerial_friction", 0.5)]), Some(5.0));
    assert_eq!(of("aerialSpeedCap", &[("air_mobility_raw", 0.25), ("aerial_friction", 0.5)]), Some(2.5));
    // one with a variable nobody gives, or that is not in the table, has no value
    assert_eq!(of("shortHopSpeed", &[]), None);
    assert_eq!(of("not_a_derived_stat", &[("jump_speed", 10.0)]), None);
}

// ─── HitboxStats canon ───────────────────────────────────────────────────

#[test]
fn hitbox_field_mapping_canonical_names() {
    let h = character_hitbox_stats();
    let of = |f: &str| h.keys_for(f).iter().map(String::as_str).collect::<Vec<_>>();
    assert_eq!(of("damage"), ["damage"]);
    assert_eq!(of("angle"), ["direction", "angle"]);
    assert_eq!(of("baseKnockback"), ["power", "weightKB"]);
    assert_eq!(of("knockbackGrowth"), ["kbConstant"]);
    assert_eq!(of("hitstop"), ["hitStun"]);
    assert_eq!(of("selfHitstop"), ["selfHitStun"]);
    assert_eq!(of("hitstun"), ["hitLag"]);
}

#[test]
fn hitbox_isframe_flag_on_frame_count_fields() {
    let h = character_hitbox_stats();
    // hitstop / selfHitstop / hitstun should all be flagged as frame counts
    // so they get doubled for the 30→60fps move.
    assert!(h.is_frame("hitstop"),
        "hitstop must be flagged as isframe (it's a frame count)");
    assert!(h.is_frame("selfHitstop"), "selfHitstop must be flagged as isframe");
    assert!(h.is_frame("hitstun"),
        "hitstun must be flagged as isframe");
    // damage / angle / baseKnockback are NOT frame counts.
    assert!(!h.is_frame("damage"),
        "damage must NOT be flagged as isframe");
    assert!(!h.is_frame("angle"),
        "angle must NOT be flagged as isframe");
    assert!(!h.is_frame("baseKnockback"),
        "baseKnockback must NOT be flagged as isframe");
}

#[test]
fn hitbox_keys_unknown_field_is_empty() {
    let h = character_hitbox_stats();
    assert!(h.keys_for("absolutely_made_up_field").is_empty(),
        "unknown fields must return an empty key list");
}

// ─── ApiCommands sanity ──────────────────────────────────────────────────

#[test]
fn api_commands_loads_with_required_sections() {
    let c = api_commands();
    assert!(!c.replacements.is_empty(), "replacements must not be empty");
    assert!(!c.call_splits.is_empty(), "call_splits must not be empty");
    assert!(!c.frame_params.is_empty(), "frame_params must not be empty");
    // updateAttackStats is the canonical call_split (see DEVELOPMENT.md).
    assert!(c.call_splits.contains_key("updateAttackStats"),
        "call_splits must include updateAttackStats");
}

#[test]
fn api_commands_replacements_collapse_self_self() {
    // The literal table must collapse `self.self.` to `self.` — this is
    // load-bearing for every translated frame script.
    let c = api_commands();
    let found = c.replacements.iter().any(|r| r.from == "self.self." && r.to == "self.");
    assert!(found,
        "replacements must collapse `self.self.` to `self.`");
}

#[test]
fn api_commands_frame_params_isframe_only() {
    let c = api_commands();
    // Every frame_param entry that's actually doubled must have isframe=true.
    // The double_frame_counts pass keys on that flag — if all entries have
    // it false, nothing doubles.
    let any_isframe = c.frame_params.iter().any(|p| p.isframe);
    assert!(any_isframe,
        "at least one frame_params entry must have isframe=true");
}

/// A `//` line-comment in a replacement `to` value eats the rest of the line —
/// including the statement-terminating `;` that follows the matched `from`. That
/// produces an unterminated statement (e.g. `self.toState(CState.LAND) //…` then
/// the next line is "Unexpected token …"). Use a `/* … */` block comment instead,
/// UNLESS the `from` itself consumes the whole statement (ends in `;`).
#[test]
fn replacement_line_comments_dont_eat_semicolons() {
    let c = api_commands();
    for r in &c.replacements {
        if r.to.contains("//") && !r.from.trim_end().ends_with(';') {
            panic!(
                "replacement {:?} -> {:?} uses a // line-comment but its `from` \
                 doesn't end with ';', so the following statement terminator is \
                 swallowed. Use a /* block comment */ instead.",
                r.from, r.to
            );
        }
    }
}

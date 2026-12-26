//! a fighter's movement stats, worked out by hand from what its package states: lengths are
//! 1.3 times as long there, and this engine runs two frames for each of the source's, so a speed
//! is times 0.65 and an acceleration times 0.325

use crate::common::Project;
use std::sync::OnceLock;
use test_content::Fighter;

/// one fighter that states everything, and one that leaves most of it out
fn both() -> &'static Project {
    static ONE: OnceLock<Project> = OnceLock::new();
    ONE.get_or_init(|| {
        let small = |id: &str, stats: &str| Fighter::rival().edit(|f| {
            (f.id, f.display, f.stats) = (id.into(), id.into(), stats.into());
            f.moves.truncate(3);
        });
        let all = small("whole", "width: 24, height: 50, weight1: 103, gravity: 1.2, max_ySpeed: 12, fastFallSpeed: 18, \
            jumpSpeed: 20, shortHopSpeed: 10, jumpSpeedMidair: 13, jumpSpeedList: \"16,14\", max_jump: 3, norm_xSpeed: 6, max_xSpeed: 14, max_jumpSpeed: 9, \
            accel_start: 0.5, accel_start_dash: 0.5, accel_rate: 1, accel_rate_air: 0.7, decel_rate: -1, decel_rate_air: -0.4");
        let few = small("sparse", "width: 24, height: 50, max_ySpeed: 12");
        Project::convert(&[("both", &test_content::fighters(&[all, few]))], |_| {})
    })
}

/// what a stat is written as, its comment too
fn stat(who: &str, field: &str) -> String {
    let text = both().text(&format!("whole/library/scripts/{who}/CharacterStats.hx"));
    let line = text.lines().find_map(|l| l.trim().strip_prefix(field)?.strip_prefix(':')).unwrap_or_else(|| panic!("no {field} in\n{text}"));
    line.trim().trim_end_matches(',').to_string()
}

fn number(who: &str, field: &str) -> f64 { let s = stat(who, field); s.parse().unwrap_or_else(|_| panic!("{field}: {s}")) }

#[test]
fn stated_stats_are_scaled() {
    for (field, want) in [
        ("weight", 103.0),
        ("gravity", 1.2 * 0.325),
        // (a jump leaves the ground at its speed less one and a half of this engine's steps of gravity)
        ("shortHopSpeed", 10.0 * 0.65 - 1.5 * 0.39),
        ("jumpSpeed", 20.0 * 0.65 - 1.5 * 0.39),
        ("terminalVelocity", 12.0 * 0.65),
        ("fastFallSpeed", 18.0 * 0.65),
        ("friction", 1.0 * 0.325),
        // (its first step, and one and a half more of its acceleration)
        ("walkSpeedInitial", 0.5 * 6.0 * 0.65 + 1.5 * 0.325),
        ("walkSpeedAcceleration", 1.0 * 0.325),
        ("walkSpeedCap", 6.0 * 0.65),
        ("dashSpeed", 14.0 * 0.65),
        ("runSpeedInitial", 0.5 * 14.0 * 0.65),
        ("runSpeedAcceleration", 1.0 * 0.325),
        ("runSpeedCap", 14.0 * 0.65),
        ("groundSpeedAcceleration", 1.0 * 0.325),
        ("groundSpeedCap", 14.0 * 0.65),
        ("aerialSpeedAcceleration", 0.7 * 0.325),
        ("aerialSpeedCap", 9.0 * 0.65),
        ("aerialFriction", 0.4 * 0.325),
    ] {
        let got = number("Whole", field);
        assert!((got - want).abs() < 1e-3, "{field}: {got}, not {want}");
    }
    // (three jumps in the air: the two its list gives a speed for, then the list's last again, each less the same gravity)
    let air: Vec<f64> = stat("Whole", "doubleJumpSpeeds").trim_matches(['[', ']']).split(',').map(|n| n.trim().parse().unwrap()).collect();
    let want = [16.0, 14.0, 14.0].map(|v| v * 0.65 - 1.5 * 0.39);
    assert!(air.len() == 3 && air.iter().zip(want).all(|(a, w)| (a - w).abs() < 1e-3), "{air:?}, not {want:?}");
}

/// what a package does not state is the template's own number, and says so: nothing of the other
/// fighter's in the package
#[test]
fn stats_left_out_are_the_templates() {
    assert!((number("Sparse", "terminalVelocity") - 7.8).abs() < 1e-3);
    assert!(stat("Sparse", "shortHopSpeed").starts_with("8.25 /*TODO: estimated"), "{}", stat("Sparse", "shortHopSpeed"));
    for (field, want) in [("weight", "100"), ("gravity", "0.8"), ("jumpSpeed", "15"), ("doubleJumpSpeeds", "[15.5]"), ("fastFallSpeed", "13.75"),
        ("friction", "0.57"), ("walkSpeedCap", "3.25"), ("dashSpeed", "9.5"), ("groundSpeedCap", "11"), ("aerialSpeedCap", "6.5"), ("aerialFriction", "0.22")] {
        let is = stat("Sparse", field);
        let (value, note) = is.split_once(" /*").unwrap_or((&is, ""));
        assert_eq!(value, want, "{field}");
        assert!(field == "groundSpeedCap" || !note.is_empty(), "{field} does not say it is the template's: {is}");
    }
}

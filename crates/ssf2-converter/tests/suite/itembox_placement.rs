//! the box a fighter holds an item in turns about the hand, so wherever it is written its hand is
//! where the package places it: checked on the written entities, for the fighter and for what it throws

use crate::common::Project;
use serde_json::Value;
use std::sync::OnceLock;
use test_content::{turn, Fighter, Move, Place, Shot, What};

const TURNS: [f64; 5] = [0.0, 37.0, 90.0, 200.0, 315.0];
/// the hand on each frame, in its clip
fn hand(frame: usize) -> (f64, f64) { (12.0 + 3.0 * frame as f64, -30.0 - 2.0 * frame as f64) }
/// how the jab's clip is placed in the fighter's own timeline: twice the size, moved
const PLACED: [f64; 6] = [2.0, 0.0, 0.0, 2.0, 7.0, -5.0];

fn project() -> &'static Project {
    static ONE: OnceLock<Project> = OnceLock::new();
    ONE.get_or_init(|| {
        let f = Fighter::rival().edit(|f| {
            f.moves.retain(|m| ["stand", "a"].contains(&m.label.as_str()));
            f.moves.push(Move::new("flying", 5));
            for label in ["a", "flying"] {
                let m = f.of(label);
                m.frames = 5;
                m.boxes[0].3 = 4;
                m.code.clear();
                m.turned = TURNS.iter().enumerate().map(|(n, d)| ("itemBox".into(), turn(*d, 0.5, hand(n).0, hand(n).1), n, n)).collect();
            }
            f.shots = vec![Shot { name: "orb".into(), frames: 5, class: None, stats: "width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, attack_idle: { attackBoxes: { attackBox: { damage: 6, direction: 45, power: 40, kbConstant: 50 } } }".into() }];
            f.moves.push(Move::new("b", 3).coded(1, "self.fireProjectile(\"rival_orb\");"));
        });
        let package = test_content::fighters_with(&[f], |parts, _| {
            let at = |c: &str| parts.clips.iter().position(|p| p.class.as_deref() == Some(c)).unwrap();
            let (root, orb) = (at("rival_fighter"), at("rival_orb"));
            parts.clips[root].frames[1][0].matrix = PLACED;
            // (the shot's drawn clip is the one before the clip it is linked as)
            let square = parts.clips[orb - 1].frames[0].iter().find_map(|p| match p.what { What::Clip(i) => Some(i), _ => None }).unwrap();
            for (n, frame) in parts.clips[orb - 1].frames.iter_mut().enumerate() {
                frame.push(Place { depth: 9, what: What::Clip(square), matrix: turn(TURNS[n], 0.5, hand(n).0, hand(n).1), name: Some("itemBox".into()), alpha: 0.0 });
            }
        });
        Project::convert(&[("rival", &package)], |_| {})
    })
}

/// the item boxes an animation shows, in order
fn boxes(entity: &str, animation: &str) -> Vec<Value> {
    let e = project().json(&format!("rival/library/entities/{entity}.entity"));
    let by = |list: &str, id: &Value| e[list].as_array().unwrap().iter().find(|x| x["$id"] == *id).unwrap_or_else(|| panic!("{list} {id}")).clone();
    let a = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == animation).unwrap_or_else(|| panic!("no {animation}")).clone();
    let layer = a["layers"].as_array().unwrap().iter().map(|l| by("layers", l)).find(|l| l["name"] == "itembox0").unwrap_or_else(|| panic!("{animation} has no item box"));
    layer["keyframes"].as_array().unwrap().iter().map(|k| by("keyframes", k)).filter(|k| !k["symbol"].is_null()).map(|k| by("symbols", &k["symbol"])).collect()
}

/// each box is turned as the source's is (and `by` more), its size is the source's, and the point it turns about,
/// its corner and its pivot turned with it, is where the hand is
#[track_caller]
fn held(boxes: &[Value], size: f64, by: f64, hands: impl Fn(usize) -> (f64, f64)) {
    assert_eq!(boxes.len(), TURNS.len(), "a box for each turn");
    for (n, b) in boxes.iter().enumerate() {
        let of = |k: &str| b[k].as_f64().unwrap();
        assert!((of("rotation") - (TURNS[n] + by) % 360.0).abs() < 0.02, "turn {n}: {b}");
        assert!((of("scaleX") - 3.7 * size).abs() < 0.02 && (of("scaleY") - 21.9 * size).abs() < 0.02, "size {n}: {b}");
        assert!((of("pivotX") - of("scaleX") / 2.0).abs() < 0.02 && (of("pivotY") - of("scaleY")).abs() < 0.02, "it is held by the middle of its foot: {b}");
        let (sin, cos) = of("rotation").to_radians().sin_cos();
        let at = (of("x") + of("pivotX") * cos - of("pivotY") * sin, of("y") + of("pivotX") * sin + of("pivotY") * cos);
        let want = hands(n);
        assert!((at.0 - want.0).abs() < 0.05 && (at.1 - want.1).abs() < 0.05, "at {} degrees the hand is at {at:?}, not {want:?}", TURNS[n]);
    }
}

#[test]
fn a_fighters_item_box_stays_in_its_hand() {
    held(&boxes("Rival", "jab1"), 0.5 * 2.0, 0.0, |n| { let (x, y) = hand(n); (x * 2.0 + 7.0, y * 2.0 - 5.0) });
}

/// a launched fighter is moved so that its body, (-12, -50) to (12, 0), is centred on where it is,
/// and turned a quarter clockwise there: its hand goes with it
#[test]
fn a_launched_fighters_hand_moves_with_its_body() {
    held(&boxes("Rival", "hurt_heavy"), 0.5, 90.0, |n| { let (x, y) = hand(n); (-(y + 25.0), x) });
}

#[test]
fn a_shots_item_box_stays_where_it_is_placed() {
    held(&boxes("rivalorbProjectile", "projectileIdle"), 0.5, 0.0, hand);
}

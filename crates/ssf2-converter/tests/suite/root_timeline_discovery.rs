//! the clip that is the fighter: the one its declaration names, else the one shaped as a fighter's
//! timeline is, a `stance` placed for each move, the nearest in name where there are several

use ssf2_converter::sprite_parser::extract_xframe_transforms;
use std::collections::BTreeMap;
use test_content::{fighters_with, placed, timeline, Clip, Fighter};

/// a fighter of so many moves
fn fighter(id: &str, moves: usize) -> Fighter { Fighter::hero().edit(|f| { (f.id, f.display) = (id.into(), id.into()); f.shots.clear(); f.effects.clear(); f.moves.truncate(moves); for m in &mut f.moves { m.code.clear(); } }) }

/// the package of these, each one's timeline linked under a name of its own and its clips placed at
/// an x of its own; `says` leaves each fighter's declaration of its clip in
fn package(all: &[(Fighter, &str, f64)], says: bool, extra: Option<&str>) -> Vec<u8> {
    let fighters: Vec<Fighter> = all.iter().map(|a| a.0.clone()).collect();
    ssf2_converter::ssf::decompress(&fighters_with(&fighters, |parts, sources| {
        for (f, linked, x) in all {
            let was = format!("{}_fighter", f.id);
            let root = parts.clips.iter_mut().find(|c| c.class.as_deref() == Some(&was)).unwrap();
            root.class = Some(linked.to_string());
            for frame in &mut root.frames { frame[0].matrix[4] = *x; }
            for s in sources.iter_mut() { s.text = s.text.replace(&was, linked); s.path = s.path.replace(&was, linked); }
            let main = sources.last_mut().unwrap();
            if !says { main.text = main.text.replace(&format!("linkage_id: \"{linked}\", "), ""); assert!(!main.text.contains(&format!("linkage_id: \"{linked}\""))); }
        }
        // a clip with a few stances, as a helper of a move has, under a fighter's very name
        if let Some(name) = extra {
            parts.clips.push(Clip { class: Some(name.into()), frames: (0..3).map(|f| vec![placed(1, f, 99.0, 0.0, "stance")]).collect(), labels: BTreeMap::from([(0, "stand".into())]) });
            sources.push(timeline(name, "", &[]));
        }
    })).unwrap()
}

/// where the clips of the timeline found for a fighter are placed
fn found(swf: &[u8], id: &str) -> f64 {
    let all = extract_xframe_transforms(swf, id, &BTreeMap::from([("stand".to_string(), "stand".to_string())])).unwrap();
    all.get("stand").unwrap_or_else(|| panic!("no stand for {id} in {:?}", all.keys())).tx
}

/// a package whose list of its own clips is another fighter's still converts by what it declares
#[test]
fn a_stale_list_of_clips_hides_nothing() {
    let f = fighter("ann", 21);
    let p = fighters_with(&[f], |parts, sources| {
        for frame in &mut parts.clips.iter_mut().find(|c| c.class.as_deref() == Some("ann_fighter")).unwrap().frames { frame[0].matrix[4] = 6.0; }
        let main = sources.last_mut().unwrap();
        main.text = main.text.replace("movieclips: [\"ann_fighter\"]", "movieclips: [\"bob_fighter\", \"bob_dart\"]");
        assert!(main.text.contains("bob_dart"));
    });
    assert_eq!(found(&ssf2_converter::ssf::decompress(&p).unwrap(), "ann"), 6.0);
}

/// the declaration is taken over any likeness of names
#[test]
fn the_declared_clip_is_the_fighter() {
    let p = package(&[(fighter("ann", 21), "bobbase", 4.0), (fighter("bob", 21), "annbase", 8.0)], true, None);
    assert_eq!((found(&p, "ann"), found(&p, "bob")), (4.0, 8.0));
}

/// one that declares none is known by its shape, whatever it is called, and a clip that has the
/// fighter's own name but a move's shape is not it
#[test]
fn an_undeclared_clip_is_known_by_its_shape() {
    let p = package(&[(fighter("ann", 21), "walrus", 5.0)], false, Some("ann"));
    assert_eq!(found(&p, "ann"), 5.0);
}

/// of several, each fighter's is the nearest to its name, not the longest: the name itself, with
/// or without underscores, before one that only starts the same
#[test]
fn several_undeclared_clips_go_by_name() {
    let p = package(&[(fighter("ann", 21), "annbase", 5.0), (fighter("bobcat", 16), "bob_cat", 7.0), (fighter("bob", 18), "bobcatgirl", 9.0)], false, None);
    assert_eq!(found(&p, "ann"), 5.0);
    assert_eq!(found(&p, "bobcat"), 7.0, "not `bobcatgirl`, which starts with its name and has more moves");
}

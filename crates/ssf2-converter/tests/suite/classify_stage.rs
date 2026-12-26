//! what a package is, told from what it holds: a stage, a character pack, or neither.

use ssf2_converter::{classify_ssf, test_fixture, AssetKind, SsfClassification};
use test_content::{package, source, timeline, write, Clip, Fighter, Parts, Stage};

fn classify(bytes: &[u8]) -> SsfClassification {
    let dir = tempfile::tempdir().unwrap();
    classify_ssf(&write(dir.path(), "it", bytes)).unwrap()
}

#[test]
fn a_stage_classifies_as_a_stage() {
    let made = classify(&Stage::plain().package());
    assert_eq!((made.kind, made.id.as_deref()), (AssetKind::Stage, Some("meadow")));
    let mut markers = made.markers;
    markers.sort();
    assert_eq!(markers, ["camBoundary", "deathBoundary", "meadow_boundary"]);
    // (a bare movie and the same one in the container the game opens are the same stage)
    for bytes in [test_fixture::build_fixture_swf(), test_fixture::build_fixture_dat()] {
        let made = classify(&bytes);
        assert_eq!((made.kind, made.id.as_deref()), (AssetKind::Stage, Some(test_fixture::FIXTURE_ID)));
    }
}

/// a fighter whose package also carries a clip named like a stage's edge is still a fighter
#[test]
fn a_character_is_not_a_stage() {
    let hero = classify(&Fighter::hero().package());
    assert_eq!((hero.kind, hero.markers), (AssetKind::Character(vec!["hero".into()]), vec![]));
    let edged = test_content::fighters_with(&[Fighter::hero()], |parts, sources| {
        parts.clips.push(Clip { class: Some("hero_boundary".into()), frames: vec![vec![test_content::rect(1, [0.0, 0.0, 9.0, 9.0], [1, 2, 3])]], labels: Default::default() });
        sources.push(timeline("hero_boundary", "", &[]));
    });
    let edged = classify(&edged);
    assert_eq!((edged.kind, edged.markers), (AssetKind::Character(vec!["hero".into()]), vec!["hero_boundary".to_string()]));
}

#[test]
fn a_package_with_neither_is_other() {
    let main = "package {\n\tpublic dynamic class Main extends SSF2Asset {\n\t\tpublic function Main() {\n\t\t\tsuper();\n\t\t\tregister(\"id\", \"extras\");\n\t\t}\n\t}\n}\n";
    let made = classify(&package(Parts::default(), &[source("Main", main)]));
    assert_eq!((made.kind, made.id.as_deref(), made.markers), (AssetKind::Other, Some("extras"), vec![]));
}

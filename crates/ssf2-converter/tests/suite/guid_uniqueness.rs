//! every object a conversion writes has an identity of its own: two sharing one make the editor
//! drop one of them. it holds for a fighter, and for several in one project whose clips and boxes
//! go by the same names

use crate::common::{self, Project};
use std::collections::BTreeMap;

/// what is defined by an identity: a file's own (`guid`), and each part inside one (`$id`)
fn defined(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(o) => for (k, v) in o {
            match v.as_str() { Some(id) if k == "guid" || k == "$id" => out.push(id.into()), _ => defined(v, out) }
        },
        serde_json::Value::Array(a) => a.iter().for_each(|v| defined(v, out)),
        _ => {}
    }
}

pub fn check(p: &Project, at_least: usize) {
    let mut seen: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (path, text) in p.texts() {
        if path.ends_with(".hx") { continue }
        let mut ids = vec![];
        defined(&serde_json::from_str(text).unwrap_or_else(|e| panic!("{path}: {e}")), &mut ids);
        assert!(ids.iter().all(|i| i.len() == 36 && i.matches('-').count() == 4), "{path}: {ids:?}");
        for i in ids { seen.entry(i).or_default().push(path); }
    }
    let twice: Vec<_> = seen.iter().filter(|(_, at)| at.len() > 1).collect();
    assert!(twice.is_empty(), "the same identity twice: {twice:#?}");
    assert!(seen.len() >= at_least, "only {} identities were read", seen.len());
}

#[test]
fn a_fighters_are_all_different() { check(common::hero(), 500) }

#[test]
fn several_fighters_share_none() { check(common::trio(), 1500) }

/// two labels on one frame of a shot's clip: both are kept, and the parts they are kept in are two
#[test]
fn two_labels_on_one_frame_are_two() {
    use swf::{FrameLabel, SwfStr, Tag};
    let package = test_content::media::edited(&crate::crafty::package(""), |tags| {
        let (sprite, at) = tags.iter_mut().find_map(|t| { let Tag::DefineSprite(s) = t else { return None }; let at = s.tags.iter().position(|t| matches!(t, Tag::FrameLabel(l) if l.label == "fly"))?; Some((s, at)) }).expect("the dart's clip");
        sprite.tags.insert(at + 1, Tag::FrameLabel(FrameLabel { label: SwfStr::from_utf8_str("soar"), is_anchor: false }));
    });
    let p = Project::convert(&[("crafty", &package)], |_| {});
    check(&p, 500);
    let labels = p.texts().into_iter().filter(|(f, t)| f.ends_with(".entity") && t.contains("\"fly\"")).flat_map(|(_, t)| serde_json::from_str::<serde_json::Value>(t).unwrap()["keyframes"].as_array().unwrap().clone())
        .filter(|k| k["type"] == "LABEL").map(|k| (k["name"].as_str().unwrap().to_string(), k["length"].as_u64().unwrap())).collect::<Vec<_>>();
    // (they are on the second of the four frames before the clip's next label, and one of its frames is two of the engine's)
    assert_eq!(labels, [(String::new(), 2), ("fly".to_string(), 1), ("soar".to_string(), 5)]);
}

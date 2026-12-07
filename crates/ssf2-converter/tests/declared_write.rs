//! a fighter's declared values written back into its package, and read back the way an import reads them.

mod common;

use ssf2_converter::declared_write::{box_changes, read_from, write_into};

#[test]
fn a_changed_value_is_written_into_the_package_and_nothing_else_moves() {
    let path = common::ssf("mario");
    if !common::present(&path) { return; }
    let swf = ssf2_converter::ssf::decompress(&std::fs::read(&path).unwrap()).unwrap();
    let was = read_from(&swf, "mario").unwrap();
    let mut want = read_from(&swf, "mario").unwrap();
    let hit = want.attacks.get_mut("aerial_back").unwrap().hitboxes.get_mut(0).unwrap();
    hit.insert("damage".into(), 21.5);
    hit.insert("direction".into(), 135.0);
    let gravity = want.stats.as_ref().unwrap().values["gravity"] + 0.25;
    want.stats.as_mut().unwrap().values.insert("gravity".into(), gravity);

    let (out, written) = write_into(&swf, "mario", &want).unwrap();
    assert_eq!(written.changed.len(), 3, "{written:?}");
    assert!(written.not_written.is_empty(), "{written:?}");
    let got = read_from(&out, "mario").unwrap();
    assert_eq!(serde_json::to_value(&got).unwrap(), serde_json::to_value(&want).unwrap());

    // only box values changed between the two: what a running game can take in place
    let mut boxes_only = read_from(&swf, "mario").unwrap();
    boxes_only.attacks.get_mut("aerial_back").unwrap().hitboxes[0].insert("damage".into(), 9.0);
    let (just_boxes, _) = write_into(&swf, "mario", &boxes_only).unwrap();
    let changes = box_changes(&swf, &just_boxes, "mario").unwrap().expect("box values only");
    assert_eq!(changes.len(), 1);
    assert_eq!((changes[0].box_key.as_str(), changes[0].field.as_str(), changes[0].was, changes[0].now), ("attackBox", "damage", was.attacks["aerial_back"].hitboxes[0]["damage"], 9.0));
    // and a stat is not one
    assert!(box_changes(&swf, &out, "mario").unwrap().is_none());
}

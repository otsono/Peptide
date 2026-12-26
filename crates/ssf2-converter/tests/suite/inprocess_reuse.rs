//! a conversion leaves nothing behind for the next one in the same program: a package converted
//! again, after another with names of its own, comes out the same to the byte

use crate::common::{self, Project};

#[test]
fn a_conversion_is_the_same_after_another() {
    let first = common::hero();
    common::trio();
    let again = Project::convert(&[("hero", common::hero_package()), ("misc", common::misc_package())], |_| {});
    let names = |p: &Project| p.files.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(first), names(&again), "the files written");
    let other: Vec<_> = first.files.iter().filter(|(k, b)| again.files[*k] != **b).map(|(k, _)| k).collect();
    assert!(other.is_empty(), "written otherwise the second time: {other:#?}");
}

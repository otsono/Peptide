//! the editor page's own functions run in node on a made-up animation

use std::path::Path;
use test_content::node;

/// sounds, cut keyframes, duplicated layers and new points are sent to the save as the page shows them
#[test]
fn what_the_page_shows_of_a_shape_is_what_it_saves() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    node::run([root.join("tests/suite/editor_page/shapes.js"), root.into()]);
}

/// a flip and an align put pictures and boxes where they should be, between tweened keyframes too, and are saved
#[test]
fn flipped_and_aligned_keyframes_are_where_the_page_shows_them() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    node::run([root.join("tests/suite/editor_page/placed.js"), root.into()]);
}

/// what an export or Live leaves out is said, files changed on disk go to the match, and only the settings Live uses are offered
#[test]
fn what_live_and_an_export_leave_out_is_said() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    node::run([root.join("tests/suite/editor_page/live.js"), root.into()]);
}

/// points, stage pieces and manifest links are offered only in a project whose format carries them
#[test]
fn only_what_the_format_carries_is_offered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    node::run([root.join("tests/suite/editor_page/format.js"), root.into()]);
}

/// what a conversion warned of and left out is listed when it is done, and a clean one says nothing
#[test]
fn what_a_conversion_leaves_out_is_listed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    node::run([root.join("tests/suite/editor_page/convert.js"), root.into()]);
}

/// the project file's own frame rate changes nothing played or published, so it is not offered as a setting
#[test]
fn project_settings_offers_no_setting_that_does_nothing() {
    let page = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/project_palette.js")).unwrap();
    assert!(page.contains("projSet('snapToPixel'") && !page.contains("projSet('frame_rate'"));
}

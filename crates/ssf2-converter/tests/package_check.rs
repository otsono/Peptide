//! opening a file as an SSF2 package: one is let in, a file that isn't one is turned away with
//! what it is instead.

mod common;

use ssf2_converter::classify::check_package;

fn scratch(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("peptide-package-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn a_file_that_is_not_flash_is_turned_away() {
    let p = scratch("notes.swf", b"just some text, not a Flash file at all");
    assert_eq!(check_package(&p), Err("it isn't a Flash file".into()));
}

#[test]
fn a_flash_file_without_ssf2_code_is_turned_away() {
    // a whole SWF of one empty frame: header, an empty stage rect, 24 fps, one frame, the end tag
    let body = [0x00u8, 0x00, 0x18, 0x01, 0x00, 0x00, 0x00];
    let mut swf = b"FWS\x0a".to_vec();
    swf.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
    swf.extend_from_slice(&body);
    let p = scratch("game.swf", &swf);
    assert_eq!(check_package(&p), Err("it's a Flash file, but not one made for SSF2".into()));
}

#[test]
fn a_character_and_a_stage_are_ssf2_packages() {
    let fighter = common::ssf("sandbag");
    if !common::present(&fighter) { return; }
    assert_eq!(check_package(&fighter), Ok(()));
    let stages = common::ssfs_dir().join("stages");
    let Some(stage) = std::fs::read_dir(&stages).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "ssf"))) else { return };
    assert_eq!(check_package(&stage), Ok(()), "{}", stage.display());
}

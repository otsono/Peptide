//! opening a file as an SSF2 package: one is let in, a file that isn't one is turned away with
//! what it is instead.

use ssf2_converter::classify::check_package;

fn check(name: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join(name);
    std::fs::write(&p, bytes).unwrap();
    check_package(&p)
}

#[test]
fn a_file_that_is_not_flash_is_turned_away() {
    assert_eq!(check("notes.swf", b"just some text, not a Flash file at all"), Err("it isn't a Flash file".into()));
}

#[test]
fn a_flash_file_without_ssf2_code_is_turned_away() {
    // a whole SWF of one empty frame: header, an empty stage rect, 24 fps, one frame, the end tag
    let body = [0x00u8, 0x00, 0x18, 0x01, 0x00, 0x00, 0x00];
    let mut swf = b"FWS\x0a".to_vec();
    swf.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
    swf.extend_from_slice(&body);
    assert_eq!(check("game.swf", &swf), Err("it's a Flash file, but not one made for SSF2".into()));
}

#[test]
fn a_character_and_a_stage_are_ssf2_packages() {
    for (name, package) in [("hero.ssf", test_content::Fighter::rival().package()), ("meadow.ssf", test_content::Stage::plain().package())] {
        assert_eq!(check(name, &package), Ok(()), "{name}");
        // the same movie as it is without the container
        assert_eq!(check("bare.swf", &ssf2_converter::ssf::decompress(&package).unwrap()), Ok(()), "{name}, bare");
    }
}

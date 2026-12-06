//! what a save back to SSF2 rests on: a package's SWF read into tags and written out again holds
//! the same tags. needs the corpus (`$SSF2_SSFS_DIR`, default `../ssf2-ssfs`), so it is ignored
//! by default: `cargo test -p ssf2_converter --test swf_round_trip -- --ignored --nocapture`.

use std::path::PathBuf;

fn corpus() -> PathBuf {
    std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ssf2-ssfs"))
}

fn tags_of(bytes: &[u8]) -> (swf::HeaderExt, Vec<String>, Vec<u8>) {
    let buf = swf::decompress_swf(bytes).expect("a swf");
    let parsed = swf::parse_swf(&buf).expect("its tags");
    let names = parsed.tags.iter().map(|t| format!("{t:?}")).collect();
    let mut out = Vec::new();
    swf::write_swf(parsed.header.swf_header(), &parsed.tags, &mut out).expect("written again");
    (parsed.header.clone(), names, out)
}

#[test]
#[ignore]
fn a_package_read_and_written_again_holds_the_same_tags() {
    let dir = corpus();
    let mut seen = 0;
    for name in ["zelda.ssf", "mario.ssf", "sandbag.ssf"] {
        let path = dir.join(name);
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let swf_bytes = ssf2_converter::ssf::decompress(&bytes).expect("the package's swf");
        let (_, first, written) = tags_of(&swf_bytes);
        let (_, second, _) = tags_of(&written);
        let differ = first.iter().zip(second.iter()).filter(|(a, b)| a != b).count();
        println!("{name}: {} tags, {} differ after a round trip, {} -> {} bytes", first.len(), differ + first.len().abs_diff(second.len()), swf_bytes.len(), written.len());
        assert_eq!(first.len(), second.len(), "{name}: the tag count changed");
        assert_eq!(differ, 0, "{name}: tags changed in a round trip");
        seen += 1;
    }
    assert!(seen > 0, "no package of the corpus was found in {}", dir.display());
}

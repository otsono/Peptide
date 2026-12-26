//! Tests for the lowest-level format primitives:
//!   - `ssf::decompress` (the SSF wrapper unwrapper)
//!   - `swf_parser::parse` (what the rest of the converter knows of a movie)

use ssf2_converter::ssf;
use ssf2_converter::swf_parser;
use test_content::{blocks, package, rect, timeline, Clip, Parts};

#[test]
fn ssf_decompress_rejects_too_short_input() {
    let r = ssf::decompress(&[]);
    assert!(r.is_err(), "empty input must fail");
    let r2 = ssf::decompress(&[0x46, 0x57, 0x53]); // FWS but only 3 bytes
    // 3 bytes is exactly enough to match the FWS magic, so passthrough succeeds.
    // (Anything <3 bytes is rejected above; that's the contract.)
    assert!(r2.is_ok(), "raw 3-byte FWS magic should pass through");
}

#[test]
fn ssf_decompress_passes_through_raw_fws() {
    // A "raw SWF" starting with FWS magic is supposed to be returned as-is.
    let raw = vec![0x46, 0x57, 0x53, 0x06, 0xab, 0xcd]; // FWS + garbage tail
    let r = ssf::decompress(&raw).expect("FWS passthrough should not error");
    assert_eq!(r, raw, "FWS-prefixed input should round-trip unchanged");
}

#[test]
fn ssf_decompress_passes_through_raw_cws() {
    // CWS = zlib-compressed SWF. The SSF unwrapper recognises the magic and
    // hands it back; the swf crate then handles the actual decompression.
    let raw = vec![0x43, 0x57, 0x53, 0x06, 0xff];
    let r = ssf::decompress(&raw).expect("CWS passthrough should not error");
    assert_eq!(r, raw);
}

#[test]
fn ssf_decompress_passes_through_raw_zws() {
    // ZWS = LZMA-compressed SWF.
    let raw = vec![0x5a, 0x57, 0x53, 0x06, 0xff];
    let r = ssf::decompress(&raw).expect("ZWS passthrough should not error");
    assert_eq!(r, raw);
}

#[test]
fn ssf_decompress_rejects_malformed_wrapper() {
    // Eight bytes with a garbage_header_size that overflows the buffer.
    let bad = vec![0x10, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff];
    let r = ssf::decompress(&bad);
    assert!(r.is_err(), "header_size beyond end of file must error");
}

/// a movie in the game's container reads as what it states: its version, frames and rate, what each
/// id is linked to, and every block of code byte for byte in its order, whichever tag it is in
#[test]
fn a_package_reads_as_its_blocks_and_symbols() {
    let code = [blocks::every_kind(), blocks::nothing(), test_content::api().block.clone()];
    let movie = blocks::every_tag(&code);
    let package = test_content::container(&movie);
    assert_ne!(package[..3], movie[..3]);
    let inside = ssf::decompress(&package).expect("unwrap SSF");
    assert_eq!(inside, movie);
    let parsed = swf_parser::parse(&inside).expect("parse SWF");
    assert_eq!((parsed.version, parsed.frame_count, parsed.frame_rate), (10, 2, 24.5));
    assert_eq!(parsed.symbols.into_iter().collect::<Vec<_>>(), [(40, "kit_fla.Widget_7".to_string()), (41, "kit.Data".to_string())]);
    assert!(parsed.abc_blocks == code);
}

/// a package as the converter writes them: its clips linked to their classes, on the layer's block and its own
#[test]
fn a_built_package_reads_as_its_blocks_and_symbols() {
    let clip = |class: &str| Clip { class: Some(class.into()), frames: vec![vec![rect(1, [0.0, 0.0, 10.0, 10.0], [1, 2, 3])]], labels: Default::default() };
    let parts = Parts { clips: vec![clip("kit_one"), clip("kit_two")], ..Default::default() };
    let bytes = package(parts, &[timeline("kit_one", "", &[]), timeline("kit_two", "", &[])]);
    let parsed = swf_parser::parse(&ssf::decompress(&bytes).expect("unwrap SSF")).expect("parse SWF");
    assert_eq!((parsed.version, parsed.frame_rate), (10, 30.0));
    assert_eq!(parsed.symbols.values().filter(|s| s.starts_with("kit_")).collect::<Vec<_>>(), ["kit_one", "kit_two"]);
    assert!(parsed.abc_blocks.len() == 2 && parsed.abc_blocks[0] == test_content::api().block);
    let own = ssf2_converter::abc_parser::parse(&parsed.abc_blocks[1]).unwrap();
    assert_eq!(own.classes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["kit_one", "kit_two"]);
}

//! the stage reader given movies that are no stage: empty, cut short, not a movie at all. A file comes
//! from a person's folder, so each is answered, never a panic.

use std::io::Write;

/// A minimal, valid, uncompressed SWF with `n` empty frames and nothing else.
fn empty_swf(frames: u16) -> Vec<u8> {
    let header = swf::Header {
        compression: swf::Compression::None,
        version: 10,
        stage_size: swf::Rectangle {
            x_min: swf::Twips::from_pixels(0.0),
            x_max: swf::Twips::from_pixels(800.0),
            y_min: swf::Twips::from_pixels(0.0),
            y_max: swf::Twips::from_pixels(600.0),
        },
        frame_rate: swf::Fixed8::from_f32(30.0),
        num_frames: frames,
    };
    let tags: Vec<swf::Tag> = (0..frames).map(|_| swf::Tag::ShowFrame).collect();
    let mut out = Vec::new();
    swf::write_swf(&header, &tags, &mut out).expect("write_swf");
    out
}

fn write_temp(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(name);
    let mut f = std::fs::File::create(&path).expect("create");
    f.write_all(bytes).expect("write");
    (dir, path)
}

/// a movie with nothing in it, however many frames long, is refused by what it lacks: never a stage
/// with nothing to stand on
#[test]
fn an_empty_movie_is_refused_for_what_it_lacks() {
    for frames in [1, 12] {
        let (_dir, path) = write_temp("empty.ssf", &empty_swf(frames));
        let e = ssf2_converter::parse_stage_opts(&path, false).expect_err("no stage").to_string();
        assert_eq!(e, format!("no collision geometry found in {} (not a recognised SSF2 stage?)", path.display()), "{frames} frames");
    }
}

/// Truncated input must be an error, never a panic (`.ssf` files come from users).
#[test]
fn truncated_swf_errors_without_panicking() {
    let full = empty_swf(1);
    for cut in [0usize, 2, 3, 8, full.len() / 2] {
        let (_dir, path) = write_temp("cut.ssf", &full[..cut.min(full.len())]);
        assert!(ssf2_converter::parse_stage_opts(&path, false).is_err(),
            "a {cut}-byte input must error, not succeed");
    }
}

/// Garbage that isn't a SWF at all must error cleanly.
#[test]
fn non_swf_input_errors_cleanly() {
    let (_dir, path) = write_temp("junk.ssf", b"this is definitely not a swf file at all");
    assert!(ssf2_converter::parse_stage_opts(&path, false).is_err(),
        "non-SWF input must be rejected");
}

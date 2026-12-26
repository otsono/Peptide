//! a picture comes across the same whichever of the format's ways its package keeps it: indexed,
//! 15, 24 or 32 bits, a jpeg whole, with an opacity beside it, or with tables all of them share

use crate::common::Project;
use image::RgbaImage;
use test_content::media::{each_way as all, pictures_as, Kept};
use test_content::{fighters_with, Fighter, Stage};

fn check(got: &RgbaImage, want: &RgbaImage, how: Kept, whose: &str) {
    assert_eq!(got.dimensions(), want.dimensions(), "{whose}, {how:?}");
    for (x, y, p) in got.enumerate_pixels() {
        let w = how.shown(want.get_pixel(x, y));
        assert!(p[3] == w[3] && (0..3).all(|c| p[c].abs_diff(w[c]) <= how.near()), "{whose}, {how:?} at {x}, {y}: {p:?}, not {w:?}");
    }
}

#[test]
fn a_fighters_pictures_come_across_however_they_are_kept() {
    let hero = Fighter::rival().edit(|f| f.moves.truncate(Kept::ALL.len()));
    let labels: Vec<String> = hero.moves.iter().map(|m| m.label.clone()).collect();
    let package = fighters_with(&[hero], |parts, _| for (label, (img, _)) in labels.iter().zip(all()) { parts.pictures.insert(format!("rival_{label}"), img); });
    let p = Project::convert(&[("rival", &pictures_as(&package, &all()))], |_| {});
    let sprites: Vec<RgbaImage> = p.files.iter().filter(|(f, _)| f.ends_with(".png")).map(|(_, b)| image::load_from_memory(b).unwrap().to_rgba8()).collect();
    for (want, how) in all() {
        let got = sprites.iter().find(|s| s.dimensions() == want.dimensions()).unwrap_or_else(|| panic!("no picture for {how:?}"));
        check(got, &want, how, "a fighter's");
    }
}

#[test]
fn a_stages_pictures_come_across_however_they_are_kept() {
    // (side by side, a hundred apart, all drawn as one)
    let stage = Stage::plain().edit(|s| s.background = all().iter().enumerate().map(|(n, (i, _))| (i.width(), i.height(), [0; 3], n as f64 * 100.0 - 500.0, 0.0)).collect());
    let dir = tempfile::tempdir().unwrap();
    let m = ssf2_converter::parse_stage_opts(&test_content::write(dir.path(), "meadow", &pictures_as(&stage.package(), &all())), true).unwrap();
    let [layer] = &m.art.background[..] else { panic!("one layer, got {}", m.art.background.len()) };
    let whole = image::load_from_memory(&layer.frames[0].png).unwrap().to_rgba8();
    for (n, (want, how)) in all().iter().enumerate() {
        check(&image::imageops::crop_imm(&whole, n as u32 * 100, 0, want.width(), want.height()).to_image(), want, *how, "a stage's");
    }
}

/// and each can be given a new picture, found by its size, in a package saved back
#[test]
fn a_new_picture_takes_the_place_of_one_however_it_is_kept() {
    let stage = Stage::plain().edit(|s| s.background = all().iter().map(|(i, _)| (i.width(), i.height(), [0; 3], 0.0, 0.0)).collect());
    let movie = ssf2_converter::ssf::decompress(&pictures_as(&stage.package(), &all())).unwrap();
    let sizes = |movie: &[u8]| {
        let buf = swf::decompress_swf(movie).unwrap();
        ssf2_converter::image_extractor::picture_sizes(&swf::parse_swf(&buf).unwrap()).into_iter().collect::<std::collections::BTreeMap<_, _>>()
    };
    let was = sizes(&movie);
    assert_eq!(was.values().copied().collect::<Vec<_>>(), all().iter().map(|(i, _)| i.dimensions()).collect::<Vec<_>>());
    let new = |id: u16| RgbaImage::new(7, id as u32);
    let media = ssf2_converter::media_write::Media { pictures: was.keys().map(|id| (*id, new(*id))).collect(), ..Default::default() };
    let (saved, _) = ssf2_converter::media_write::write(&movie, &media).unwrap();
    assert_eq!(sizes(&saved), was.keys().map(|id| (*id, new(*id).dimensions())).collect());
}

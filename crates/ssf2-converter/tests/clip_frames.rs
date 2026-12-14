//! a package's exported clips drawn frame by frame, the way the editor brings one in.

mod common;

use ssf2_converter::clip_frames::{clips, render};

#[test]
fn every_exported_clip_of_a_fighter_draws_its_frames_on_one_canvas() {
    let path = common::ssf("mario");
    if !common::present(&path) { return; }
    let bytes = ssf2_converter::ssf::decompress(&std::fs::read(&path).unwrap()).unwrap();
    let buf = swf::decompress_swf(&bytes[..]).unwrap();
    let swf = swf::parse_swf(&buf).unwrap();
    let all = clips(&swf);
    let abcs = ssf2_converter::clip_frames::abcs_of(&bytes);
    assert!(!all.is_empty(), "mario exports clips");
    let out = std::env::var("PEPTIDE_CLIP_DUMP").ok();
    let (mut drawn, mut empty) = (0, Vec::new());
    for c in &all {
        match render(&swf, &abcs, &c.name) {
            Ok(f) => {
                assert_eq!(f.pictures.len(), c.frames as usize, "{}", c.name);
                let (w, h) = f.pictures[0].dimensions();
                assert!(f.pictures.iter().all(|p| p.dimensions() == (w, h)), "{} frames share a canvas", c.name);
                if let Some(dir) = &out {
                    let d = std::path::Path::new(dir).join(c.name.replace('.', "_"));
                    std::fs::create_dir_all(&d).unwrap();
                    for (i, p) in f.pictures.iter().enumerate() { p.save(d.join(format!("{i:03}.png"))).unwrap() }
                }
                drawn += 1;
            }
            Err(e) => empty.push(format!("{}: {e}", c.name)),
        }
    }
    eprintln!("{drawn} of {} clips drawn; not drawn: {empty:?}", all.len());
    assert!(drawn * 10 >= all.len() * 9, "most clips draw: {empty:?}");
}

#[test]
fn a_nested_clip_plays_as_it_is_set_to_and_a_clip_draws_the_frames_asked_for() {
    use ssf2_converter::clip_frames::{nested, render_def, ClipDef, Mode, Play};
    let path = common::ssf("mario");
    if !common::present(&path) { return; }
    let bytes = ssf2_converter::ssf::decompress(&std::fs::read(&path).unwrap()).unwrap();
    let buf = swf::decompress_swf(&bytes[..]).unwrap();
    let swf = swf::parse_swf(&buf).unwrap();
    let abcs = ssf2_converter::clip_frames::abcs_of(&bytes);
    let def = ClipDef::of("mario_fla.FSmash_24");
    let (frames, kids) = nested(&swf, &def, &[]).unwrap();
    assert!(frames > 1 && !kids.is_empty(), "fsmash nests clips");
    let scripted = render_def(&swf, &abcs, &def).unwrap();
    // every nested clip held on its last frame draws something else
    let mut held = def.clone();
    for k in &kids { held.nested.insert(k.key.clone(), Play { mode: Mode::Single, first: k.frames.saturating_sub(1), blend: None }); }
    let single = render_def(&swf, &abcs, &held).unwrap();
    assert_eq!(single.pictures.len(), scripted.pictures.len());
    assert!(single.pictures.iter().zip(&scripted.pictures).any(|(a, b)| a != b), "holding the nested clips changes the pictures");
    // a range draws just those frames
    let some = render_def(&swf, &abcs, &ClipDef { first: Some(2), last: Some(5), ..def.clone() }).unwrap();
    assert_eq!(some.pictures.len(), 4);
    // a clip nested in it can be drawn on its own, by the placement it is reached by
    let k = kids.iter().find(|k| k.frames > 1).unwrap_or(&kids[0]);
    let inner = render_def(&swf, &abcs, &ClipDef { path: vec![(k.depth, k.clip)], ..def.clone() }).unwrap();
    assert_eq!(inner.pictures.len(), k.frames);
}

#[test]
fn a_package_with_its_clips_set_to_play_draws_as_the_editor_drew_them() {
    use ssf2_converter::clip_frames::{nested, render_def, ClipDef, Mode, Play};
    let path = common::ssf("mario");
    if !common::present(&path) { return; }
    let bytes = ssf2_converter::ssf::decompress(&std::fs::read(&path).unwrap()).unwrap();
    let buf = swf::decompress_swf(&bytes[..]).unwrap();
    let swf = swf::parse_swf(&buf).unwrap();
    let abcs = ssf2_converter::clip_frames::abcs_of(&bytes);
    let def = ClipDef::of("mario_fla.FSmash_24");
    let (_, kids) = nested(&swf, &def, &[]).unwrap();
    // nothing set: the package as it came
    let (same, said) = ssf2_converter::clip_write::write_plays(&bytes, std::slice::from_ref(&def)).unwrap();
    assert!(said.is_empty() && same == bytes);
    // each way of playing, and a blend on a clip left to play itself
    for (mode, blend) in [(Mode::Single, None), (Mode::Once, None), (Mode::Loop, Some(swf::BlendMode::Screen)), (Mode::Scripted, Some(swf::BlendMode::Multiply))] {
        let mut set = def.clone();
        let first = |k: &ssf2_converter::clip_frames::Nested| if mode == Mode::Scripted { 0 } else { k.frames.min(3) - 1 };
        for k in &kids { set.nested.insert(k.key.clone(), Play { mode, first: first(k), blend }); }
        let want = render_def(&swf, &abcs, &set).unwrap();
        let (written, said) = ssf2_converter::clip_write::write_plays(&bytes, &[set.clone()]).unwrap();
        assert_eq!(said.len(), kids.len(), "{mode:?}");
        // the written package, drawn with nothing set, is what the editor drew with it set
        let wbuf = swf::decompress_swf(&written[..]).unwrap();
        let wswf = swf::parse_swf(&wbuf).unwrap();
        let wabcs = ssf2_converter::clip_frames::abcs_of(&written);
        let got = render_def(&wswf, &wabcs, &def).unwrap();
        assert_eq!(got.pictures.len(), want.pictures.len(), "{mode:?}");
        let off = got.pictures.iter().zip(&want.pictures).filter(|(a, b)| a != b).count();
        assert_eq!(off, 0, "{mode:?}: {off} of {} frames differ", want.pictures.len());
        // and every other clip of it is as it was
        assert_eq!(clips(&wswf).len(), clips(&swf).len());
    }
}

//! shapes a package draws rather than keeps as pictures: gradients along a line, out from a middle
//! and turned back at their ends, and a shape part of the way into another

use crate::common::{files_in, Project};
use image::RgbaImage;
use swf::*;
use test_content::media::{drawn_as, edited, morphs, pictures_as, Kept, RATIOS};
use test_content::{fighters_with, flat, Fighter, Stage};

fn at(x: f64, y: f64) -> Point<Twips> { Point::new(Twips::from_pixels(x), Twips::from_pixels(y)) }

/// the way round some corners, from the first, at the origin
fn around(fill: Option<u32>, corners: &[(f64, f64)]) -> Vec<ShapeRecord> {
    let start = ShapeRecord::StyleChange(Box::new(StyleChangeData { move_to: Some(at(0.0, 0.0)), fill_style_0: None, fill_style_1: fill, line_style: None, new_styles: None }));
    let edge = |i: usize| { let (p, q) = (corners[i], corners[(i + 1) % corners.len()]); ShapeRecord::StraightEdge { delta: PointDelta::new(Twips::from_pixels(q.0 - p.0), Twips::from_pixels(q.1 - p.1)) } };
    std::iter::once(start).chain((0..corners.len()).map(edge)).collect()
}

fn bounds(w: f64, h: f64) -> Rectangle<Twips> { Rectangle { x_min: Twips::ZERO, x_max: Twips::from_pixels(w), y_min: Twips::ZERO, y_max: Twips::from_pixels(h) } }

/// the three shapes, 64 across: how tall each is, and its fill. a gradient is 32768 units across around
/// its own middle, sized and placed by its matrix
fn fills() -> [(u32, FillStyle); 3] {
    let gradient = |[a, b, c, d]: [f64; 4], y: f64, spread, stops: &[(u8, [u8; 3])]| Gradient {
        matrix: Matrix { a: Fixed16::from_f64(a * 20.0 / 32768.0), b: Fixed16::from_f64(b * 20.0 / 32768.0), c: Fixed16::from_f64(c * 20.0 / 32768.0), d: Fixed16::from_f64(d * 20.0 / 32768.0), tx: Twips::from_pixels(32.0), ty: Twips::from_pixels(y) },
        spread, interpolation: GradientInterpolation::Rgb,
        records: stops.iter().map(|(ratio, [r, g, b])| GradientRecord { ratio: *ratio, color: Color { r: *r, g: *g, b: *b, a: 255 } }).collect(),
    };
    let (red, green, blue) = ([255, 0, 0], [0, 255, 0], [0, 0, 255]);
    [
        // red on the left, green a quarter of the way, blue on the right
        (32, FillStyle::LinearGradient(gradient([64.0, 0.0, 0.0, 64.0], 16.0, GradientSpread::Pad, &[(0, red), (64, green), (255, blue)]))),
        // red in the middle, blue 32 to the side of it and 16 above or below
        (33, FillStyle::RadialGradient(gradient([64.0, 0.0, 0.0, 32.0], 16.0, GradientSpread::Pad, &[(0, red), (255, blue)]))),
        // a quarter turn: red at 12 down, blue at 22, and back and forth past both
        (34, FillStyle::LinearGradient(gradient([0.0, 10.0, -10.0, 0.0], 17.0, GradientSpread::Reflect, &[(0, red), (255, blue)]))),
    ]
}

fn filled(id: u16, h: u32, fill: FillStyle) -> Tag<'static> {
    let (w, h) = (64.0, h as f64);
    Tag::DefineShape(Box::new(Shape { version: 3, id, shape_bounds: bounds(w, h), edge_bounds: bounds(w, h), flags: ShapeFlag::empty(),
        styles: ShapeStyles { fill_styles: vec![fill], line_styles: vec![] }, shape: around(Some(1), &[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]) }))
}

fn near(img: &RgbaImage, (x, y): (u32, u32), want: [u8; 4], what: &str) {
    let got = img.get_pixel(x, y);
    assert!((0..4).all(|c| got[c].abs_diff(want[c]) <= 6), "{what} at {x}, {y}: {got:?}, not {want:?}");
}

fn check(img: &RgbaImage, which: usize, whose: &str) {
    // (a pixel is the colour at its middle)
    let points: &[((u32, u32), [u8; 3])] = match which {
        0 => &[((0, 3), [247, 8, 0]), ((8, 30), [120, 135, 0]), ((16, 16), [0, 252, 3]), ((40, 0), [0, 130, 125]), ((63, 31), [0, 3, 252])],
        1 => &[((32, 16), [250, 0, 5]), ((48, 16), [123, 0, 132]), ((16, 16), [131, 0, 124]), ((32, 24), [119, 0, 136]), ((0, 0), [0, 0, 255]), ((63, 16), [4, 0, 251])],
        _ => &[((5, 12), [242, 0, 13]), ((60, 17), [115, 0, 140]), ((5, 21), [13, 0, 242]), ((5, 24), [64, 0, 191]), ((5, 4), [64, 0, 191]), ((5, 32), [242, 0, 13])],
    };
    for (at, [r, g, b]) in points { near(img, *at, [*r, *g, *b, 255], &format!("{whose} {which}")); }
}

fn pictures(p: &Project) -> Vec<RgbaImage> { p.files.iter().filter(|(f, _)| f.ends_with(".png")).map(|(_, b)| image::load_from_memory(b).unwrap().to_rgba8()).collect() }

fn sized(all: &[RgbaImage], w: u32, h: u32) -> &RgbaImage { all.iter().find(|i| i.dimensions() == (w, h)).unwrap_or_else(|| panic!("no picture {w} by {h} among {:?}", all.iter().map(|i| i.dimensions()).collect::<Vec<_>>())) }

#[test]
fn a_fighters_gradients_and_morphs_are_drawn_as_they_are_stated() {
    let hero = Fighter::rival().edit(|f| f.moves.truncate(4));
    let labels: Vec<String> = hero.moves.iter().map(|m| m.label.clone()).collect();
    let mut package = fighters_with(&[hero], |parts, _| for (n, label) in labels.iter().enumerate() { parts.pictures.insert(format!("rival_{label}"), flat(64, 32 + n as u32, [9, 9, 9])); });
    for (h, fill) in fills() { package = drawn_as(&package, (64, h), |id| filled(id, h, fill)); }
    // a red square becoming a wider blue one with its right side at a slant, placed half way there
    // (which fill it has is said by the first of the two alone)
    let side = |w, h, fill, [r, g, b]: [u8; 3], corners: &[(f64, f64)]| MorphShape { shape_bounds: bounds(w, h), edge_bounds: bounds(w, h), fill_styles: vec![FillStyle::Color(Color { r, g, b, a: 255 })], line_styles: vec![], shape: around(fill, corners) };
    package = drawn_as(&package, (64, 35), |id| Tag::DefineMorphShape(Box::new(DefineMorphShape { version: 1, id, flags: DefineMorphShapeFlag::empty(),
        start: side(20.0, 20.0, Some(1), [255, 0, 0], &[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]),
        end: side(60.0, 40.0, None, [0, 0, 255], &[(0.0, 0.0), (20.0, 0.0), (60.0, 40.0), (0.0, 40.0)]) })));
    package = edited(&package, |tags| {
        let morph = tags.iter().find_map(|t| if let Tag::DefineMorphShape(m) = t { Some(m.id) } else { None }).unwrap();
        for t in tags {
            let Tag::DefineSprite(s) = t else { continue };
            for t in &mut s.tags { if let Tag::PlaceObject(p) = t { if p.action == PlaceObjectAction::Place(morph) { p.ratio = Some(0x8000); } } }
        }
    });
    let all = pictures(&Project::convert(&[("rival", &package)], |_| {}));
    for (which, (h, _)) in fills().iter().enumerate() { check(sized(&all, 64, *h), which, "a fighter's"); }
    // (its corners now at 20, 0 and 40, 30: past 27 it is clear ten down, and past 33 twenty down)
    let morph = sized(&all, 40, 30);
    let (there, clear) = ([128, 0, 128, 255], [0; 4]);
    for (at, want) in [((2, 2), there), ((24, 10), there), ((30, 10), clear), ((30, 20), there), ((37, 20), clear), ((36, 28), there)] { near(morph, at, want, "half way"); }
}

#[test]
fn a_stages_gradients_are_drawn_as_they_are_stated() {
    let stage = Stage::plain().edit(|s| s.background = fills().iter().enumerate().map(|(n, (h, _))| (64, *h, [9; 3], n as f64 * 100.0, 0.0)).collect());
    let mut package = stage.package();
    for (h, fill) in fills() { package = drawn_as(&package, (64, h), |id| filled(id, h, fill)); }
    let dir = tempfile::tempdir().unwrap();
    let m = ssf2_converter::parse_stage_opts(&test_content::write(dir.path(), "meadow", &package), true).unwrap();
    let [layer] = &m.art.background[..] else { panic!("one layer, got {}", m.art.background.len()) };
    let whole = image::load_from_memory(&layer.frames[0].png).unwrap().to_rgba8();
    for (which, (h, _)) in fills().iter().enumerate() { check(&image::imageops::crop_imm(&whole, which as u32 * 100, 0, 64, *h).to_image(), which, "a stage's"); }
}

/// the shape of this size a morph of that name, shown a little further along on each of its clip's frames
fn morphing(package: &[u8], (w, h): (u32, u32), name: &str) -> Vec<u8> {
    let (_, morph) = morphs(0).into_iter().find(|m| m.0 == name).unwrap();
    let mut id = 0;
    let package = drawn_as(package, (w, h), |i| { id = i; Tag::DefineMorphShape(Box::new(DefineMorphShape { id, ..morph })) });
    edited(&package, |tags| {
        let clip = tags.iter_mut().find_map(|t| match t {
            Tag::DefineSprite(s) if s.tags.iter().any(|t| matches!(t, Tag::PlaceObject(p) if p.action == PlaceObjectAction::Place(id))) => Some(s),
            _ => None,
        }).expect("a clip it is in");
        let depth = clip.tags.iter_mut().find_map(|t| match t {
            Tag::PlaceObject(p) if p.action == PlaceObjectAction::Place(id) => { p.ratio = Some(RATIOS[0]); Some(p.depth) }
            _ => None,
        }).unwrap();
        // (as many frames as there are states: any the clip has are used, any it lacks are added)
        let had = std::mem::take(&mut clip.tags);
        let (mut shown, mut on) = (0, 1);
        let next = |ratio| Tag::PlaceObject(Box::new(PlaceObject { version: 2, action: PlaceObjectAction::Modify, depth, matrix: None, color_transform: None, ratio: Some(ratio), name: None, clip_depth: None, class_name: None, filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None }));
        for t in had {
            let end = matches!(t, Tag::ShowFrame);
            clip.tags.push(t);
            if end { shown += 1; if on < RATIOS.len() { clip.tags.push(next(RATIOS[on])); on += 1; } }
        }
        while shown < RATIOS.len() { clip.tags.push(Tag::ShowFrame); shown += 1; if on < RATIOS.len() { clip.tags.push(next(RATIOS[on])); on += 1; } }
        clip.num_frames = shown as u16;
    })
}

/// the solid morph at each of them: its left, top, right and bottom to a pixel, and its colour
const STATES: [([u32; 4], [u8; 3]); 4] = [([4, 4, 24, 24], [230, 30, 20]), ([8, 6, 33, 33], [180, 33, 70]), ([14, 9, 47, 47], [105, 36, 145]), ([20, 12, 60, 60], [30, 40, 220])];

#[test]
fn a_fighters_morph_changes_as_its_move_plays() {
    let hero = Fighter::rival().edit(|f| { f.moves.truncate(4); f.moves[1].frames = 4; f.moves[1].boxes.clear(); });
    let label = hero.moves[1].label.clone();
    let package = fighters_with(&[hero], |parts, _| { parts.pictures.insert(format!("rival_{label}"), flat(64, 63, [9; 3])); });
    let p = Project::convert(&[("rival", &morphing(&package, (64, 63), "solid"))], |_| {});
    let all: Vec<RgbaImage> = pictures(&p).into_iter().filter(|i| i.dimensions() == (64, 64)).collect();
    for ([left, top, right, bottom], [r, g, b]) in STATES {
        let img = all.iter().find(|i| (0..3).all(|c| i.get_pixel(22, 22)[c].abs_diff([r, g, b][c]) <= 2)).unwrap_or_else(|| panic!("none of {} is {:?}", all.len(), [r, g, b]));
        for (x, y, inside) in [(left + 1, top + 1, true), (right - 2, bottom - 2, true), (left - 2, 22, false), (right + 2, 22, false), (22, bottom + 2, false)] {
            assert_eq!(img.get_pixel(x, y)[3], if inside { 255 } else { 0 }, "{:?} at {x}, {y}", [r, g, b]);
        }
    }
}

#[test]
fn a_stages_morph_changes_as_its_scenery_plays() {
    let stage = Stage::plain().edit(|s| s.background = vec![(64, 63, [9; 3], 0.0, 0.0)]);
    let dir = tempfile::tempdir().unwrap();
    for (name, _) in morphs(0).iter().filter(|m| m.0 != "picture") {
        let m = ssf2_converter::parse_stage_opts(&test_content::write(dir.path(), "meadow", &morphing(&stage.package(), (64, 63), name)), true).unwrap();
        let mut seen: Vec<RgbaImage> = m.art.background.iter().flat_map(|l| &l.frames).map(|f| image::load_from_memory(&f.png).unwrap().to_rgba8()).collect();
        seen.dedup();
        assert_eq!(seen.len(), RATIOS.len(), "{name}: a picture for each state");
        if *name != "solid" { continue }
        for (got, (_, [r, g, b])) in seen.iter().zip(STATES) {
            assert!(got.pixels().any(|p| (0..3).all(|c| p[c].abs_diff([r, g, b][c]) <= 2)), "no {:?}", [r, g, b]);
        }
    }
}

/// where a shape lies over itself is a hole, as it is in the player
#[test]
fn a_shape_over_itself_is_a_hole() {
    let (_, m) = morphs(0).into_iter().find(|m| m.0 == "parted").unwrap();
    let s = ssf2_converter::morph::shape(&m, 0);
    let img = ssf2_converter::vector_raster::rasterize_shape(&s.shape_bounds, &s.styles.fill_styles, &s.styles.line_styles, &s.shape).unwrap();
    let opacity = |x: u32, y: u32| img.rgba[((y * img.width + x) * 4 + 3) as usize];
    // (one box from 4 to 28, the other from 16 to 40)
    assert_eq!([(10, 10), (22, 22), (34, 34), (34, 10)].map(|(x, y)| opacity(x, y)), [255, 0, 255, 0]);
}

/// a picture of one colour over the whole stage is kept small and shown as big as it was; one with a
/// single pixel of another is kept as it is
#[test]
fn a_big_picture_of_one_colour_is_kept_small() {
    let big = |marked: bool| {
        let stage = Stage::plain().edit(|s| s.background = vec![(801, 503, [90, 60, 30], 0.0, 0.0)]);
        let mut img = flat(801, 503, [90, 60, 30]);
        // (its outermost pixels are only partly covered)
        for x in 0..801 { img.get_pixel_mut(x, 0)[3] = 40; }
        if marked { img.put_pixel(300, 200, image::Rgba([0, 0, 0, 255])); }
        let package = pictures_as(&stage.package(), &[(img, Kept::FullAlpha)]);
        let dir = tempfile::tempdir().unwrap();
        let m = ssf2_converter::parse_stage_opts(&test_content::write(dir.path(), "meadow", &package), true).unwrap();
        let (out, _) = ssf2_converter::emit_stage(&m, &dir.path().join("out")).unwrap();
        let files = files_in(&out);
        // each picture's size by its id, then how big each is shown
        let sizes: std::collections::HashMap<String, (u32, u32)> = files.iter().filter(|(f, _)| f.ends_with(".png")).map(|(f, b)| {
            let meta: serde_json::Value = serde_json::from_slice(&files[&format!("{f}.meta")]).unwrap();
            (meta["guid"].as_str().unwrap().to_string(), image::load_from_memory(b).unwrap().to_rgba8().dimensions())
        }).collect();
        let shown: Vec<((u32, u32), (f64, f64))> = files.iter().filter(|(f, _)| f.ends_with(".entity")).flat_map(|(_, b)| {
            let e: serde_json::Value = serde_json::from_slice(b).unwrap();
            e["symbols"].as_array().unwrap().iter().filter(|s| s["type"] == "IMAGE").filter_map(|s| {
                let (w, h) = *sizes.get(s["imageAsset"].as_str()?)?;
                Some(((w, h), (w as f64 * s["scaleX"].as_f64()?, h as f64 * s["scaleY"].as_f64()?)))
            }).collect::<Vec<_>>()
        }).collect();
        *shown.iter().max_by(|a, b| a.1.0.total_cmp(&b.1.0)).unwrap()
    };
    let ((small, at_small), (whole, at_whole)) = (big(false), big(true));
    assert_eq!((small, whole), ((8, 8), (801, 503)));
    assert!((at_small.0 - at_whole.0).abs() < 0.01 && (at_small.1 - at_whole.1).abs() < 0.01, "{at_small:?}, not {at_whole:?}");
}

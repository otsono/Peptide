//! pictures and sounds kept in the ways the package writer does not write them, their bytes made here

use image::{Rgba, RgbaImage};
use std::io::Write;
use swf::{DefineMorphShape, Tag, Twips};

/// a package with its tags changed
pub fn edited(package: &[u8], change: impl for<'a> FnOnce(&mut Vec<Tag<'a>>)) -> Vec<u8> {
    let movie = ssf2_converter::ssf::decompress(package).expect("a package");
    let buf = swf::decompress_swf(&movie[..]).expect("a movie");
    let mut read = swf::parse_swf(&buf).expect("its tags");
    change(&mut read.tags);
    let mut out = Vec::new();
    swf::write_swf(read.header.swf_header(), &read.tags, &mut out).expect("the movie is written");
    ssf2_converter::package_build::container(&out)
}

/// bytes for a tag, which only borrows them (kept until the program ends)
pub fn kept(bytes: Vec<u8>) -> &'static [u8] { bytes.leak() }

fn zlib(bytes: &[u8]) -> &'static [u8] {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(bytes).unwrap();
    kept(z.finish().unwrap())
}

/// the ways a package keeps a picture
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kept {
    /// a byte a pixel, each one of up to 256 colours, whole or with an opacity
    Indexed, IndexedAlpha,
    /// five bits a channel
    Short,
    /// eight a channel, whole or with an opacity
    Full, FullAlpha,
    Jpeg,
    /// a jpeg with a marker pair before it that belongs to none, as older packages have
    JpegStray,
    /// a jpeg whose tables and picture are two, one after the other
    JpegTwo,
    /// a jpeg and its opacity beside it
    JpegAlpha,
    /// a jpeg whose tables the package keeps once for all of them
    JpegShared,
}

impl Kept {
    pub const ALL: [Kept; 10] = [Kept::Indexed, Kept::IndexedAlpha, Kept::Short, Kept::Full, Kept::FullAlpha, Kept::Jpeg, Kept::JpegStray, Kept::JpegTwo, Kept::JpegAlpha, Kept::JpegShared];
    pub fn has_alpha(self) -> bool { matches!(self, Kept::IndexedAlpha | Kept::FullAlpha | Kept::JpegAlpha) }

    /// how far a channel may be from what was drawn (five bits lose up to 7 of 255 and a jpeg a few; taken
    /// back out of an opacity of 128 that doubles)
    pub fn near(self) -> u8 { match self { Kept::Short => 7, Kept::Jpeg | Kept::JpegStray | Kept::JpegTwo | Kept::JpegShared => 5, Kept::JpegAlpha => 10, _ => 2 } }
    /// a pixel drawn so, as it is shown
    pub fn shown(self, p: &Rgba<u8>) -> Rgba<u8> { let mut p = *p; if !self.has_alpha() { p[3] = 255; } p }

    /// a picture kept this way, as its tag
    pub fn tag(self, id: u16, img: &RgbaImage) -> Tag<'static> {
        use swf::BitmapFormat::*;
        let (width, height) = (img.width() as u16, img.height() as u16);
        // (a colour is kept already multiplied by its opacity)
        let pixels: Vec<[u8; 4]> = img.pixels().map(|p| {
            let by = |c: u8| (c as u32 * p[3] as u32 / 255) as u8;
            if self.has_alpha() { [by(p[0]), by(p[1]), by(p[2]), p[3]] } else { [p[0], p[1], p[2], 255] }
        }).collect();
        let lossless = |format, data: Vec<u8>| Tag::DefineBitsLossless(swf::DefineBitsLossless { version: 1 + self.has_alpha() as u8, id, format, width, height, data: zlib(&data) });
        // (rows end on a whole four bytes)
        let rows = |each: &dyn Fn(&[u8; 4]) -> Vec<u8>| -> Vec<u8> {
            pixels.chunks(width as usize).flat_map(|row| {
                let mut r: Vec<u8> = row.iter().flat_map(each).collect();
                r.resize(r.len().next_multiple_of(4), 0xEE);
                r
            }).collect()
        };
        match self {
            Kept::Indexed | Kept::IndexedAlpha => {
                let mut colors = pixels.clone();
                colors.sort();
                colors.dedup();
                let mut data: Vec<u8> = colors.iter().flat_map(|c| c[..3 + self.has_alpha() as usize].to_vec()).collect();
                data.extend(rows(&|p| vec![colors.binary_search(p).unwrap() as u8]));
                lossless(ColorMap8 { num_colors: u8::try_from(colors.len() - 1).expect("at most 256 colours") }, data)
            }
            Kept::Short => lossless(Rgb15, rows(&|p| p[..3].iter().fold(0u16, |all, c| all << 5 | (*c >> 3) as u16).to_be_bytes().to_vec())),
            Kept::Full | Kept::FullAlpha => lossless(Rgb32, rows(&|p| vec![if self.has_alpha() { p[3] } else { 0 }, p[0], p[1], p[2]])),
            Kept::Jpeg => Tag::DefineBitsJpeg2 { id, jpeg_data: kept(jpeg(&pixels, width)) },
            Kept::JpegStray => Tag::DefineBitsJpeg2 { id, jpeg_data: kept([&[0xFF, 0xD9, 0xFF, 0xD8][..], &jpeg(&pixels, width)].concat()) },
            Kept::JpegTwo => { let (tables, rest) = parted(&jpeg(&pixels, width)); Tag::DefineBitsJpeg2 { id, jpeg_data: kept([tables, rest].concat()) } }
            Kept::JpegAlpha => Tag::DefineBitsJpeg3(swf::DefineBitsJpeg3 { id, version: 3, deblocking: swf::Fixed8::ZERO, data: kept(jpeg(&pixels, width)), alpha_data: zlib(&pixels.iter().map(|p| p[3]).collect::<Vec<_>>()) }),
            Kept::JpegShared => Tag::DefineBits { id, jpeg_data: kept(parted(&jpeg(&pixels, width)).1) },
        }
    }
}

/// a picture for each way of keeping one: four colours, no two alike, two of them see-through. each is a
/// size no other is, and an odd number across, so a row does not end where the bytes kept for it do
pub fn each_way() -> Vec<(RgbaImage, Kept)> {
    Kept::ALL.into_iter().enumerate().map(|(n, how)| (RgbaImage::from_fn(33 + 4 * n as u32, 40, |x, y| Rgba(match (x < 16, y < 16) {
        (true, true) => [200, 40, 30, 255],
        (false, true) => [30, 160, 60, 128],
        (true, false) => [90, 60, 220, 200],
        (false, false) => [240, 230, 40, 255],
    })), how)).collect()
}

/// their tags alone, numbered from 1
pub fn tags_of(all: &[(RgbaImage, Kept)]) -> Vec<Tag<'static>> {
    all.iter().find(|(_, how)| *how == Kept::JpegShared).map(|(img, _)| shared_tables(img)).into_iter()
        .chain(all.iter().enumerate().map(|(n, (img, how))| how.tag(n as u16 + 1, img))).collect()
}

fn shared_tables(img: &RgbaImage) -> Tag<'static> {
    let pixels: Vec<[u8; 4]> = img.pixels().map(|p| p.0).collect();
    Tag::JpegTables(kept(parted(&jpeg(&pixels, img.width() as u16)).0))
}

fn jpeg(pixels: &[[u8; 4]], width: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let height = pixels.len() / width as usize;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode(&rgb, width as u32, height as u32, image::ExtendedColorType::Rgb8).unwrap();
    out
}

/// a jpeg's tables as a jpeg of nothing else, and the rest of it as one with none
fn parted(jpeg: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (mut tables, mut rest, mut at) = (vec![0xFF, 0xD8], vec![0xFF, 0xD8], 2);
    loop {
        let len = 2 + u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]) as usize;
        match jpeg[at + 1] {
            0xDB | 0xC4 => tables.extend_from_slice(&jpeg[at..at + len]),
            0xDA => { rest.extend_from_slice(&jpeg[at..]); break }
            _ => rest.extend_from_slice(&jpeg[at..at + len]),
        }
        at += len;
    }
    tables.extend([0xFF, 0xD9]);
    (tables, rest)
}

/// each of the package's pictures of a size given here, kept that way
pub fn pictures_as(package: &[u8], all: &[(RgbaImage, Kept)]) -> Vec<u8> {
    edited(package, |tags| {
        for (img, how) in all {
            let there = tags.iter_mut().find_map(|t| match t {
                Tag::DefineBitsLossless(b) if (b.width as u32, b.height as u32) == img.dimensions() => { let id = b.id; Some((t, id)) }
                _ => None,
            });
            let (tag, id) = there.expect("a picture of that size");
            *tag = how.tag(id, img);
        }
        if let Some((img, _)) = all.iter().find(|(_, how)| *how == Kept::JpegShared) {
            tags.insert(1, shared_tables(img));
        }
    })
}

/// the shape a picture of this size is drawn on, taken for something else: `make` is given its id
pub fn drawn_as(package: &[u8], (w, h): (u32, u32), make: impl FnOnce(u16) -> Tag<'static>) -> Vec<u8> {
    let size = (Twips::from_pixels(w as f64), Twips::from_pixels(h as f64));
    edited(package, |tags| {
        let (tag, id) = tags.iter_mut().find_map(|t| match t {
            Tag::DefineShape(s) if (s.shape_bounds.width(), s.shape_bounds.height()) == size => { let id = s.id; Some((t, id)) }
            _ => None,
        }).expect("a shape of that size");
        *tag = make(id);
    })
}

/// where each of [`morphs`] is shown, of 65535
pub const RATIOS: [u16; 4] = [0, 0x4000, 0xA000, 0xFFFF];

/// a shape on its way to another in each way the format has, within 64 by 64: its fill, the turn of its
/// edges, a line round it, a pen lifted on one side alone. the picture one is painted with is `picture`
pub fn morphs(picture: u16) -> Vec<(&'static str, DefineMorphShape)> {
    use swf::{FillStyle::*, *};
    let px = Twips::from_pixels;
    let rgb = |[r, g, b]: [u8; 3]| swf::Color { r, g, b, a: 255 };
    let (red, green, blue, gold) = ([230, 30, 20], [20, 200, 60], [30, 40, 220], [240, 200, 40]);
    // (filled on side 0, as the drawing tools do: the player quits on a morph filled on side 1)
    let pen = |x: f64, y: f64, fill: Option<u32>, line: Option<u32>| ShapeRecord::StyleChange(Box::new(StyleChangeData { move_to: Some(Point::new(px(x), px(y))), fill_style_0: fill, fill_style_1: None, line_style: line, new_styles: None }));
    let line = |x: f64, y: f64| ShapeRecord::StraightEdge { delta: PointDelta::new(px(x), px(y)) };
    let curve = |a: f64, b: f64, x: f64, y: f64| ShapeRecord::CurvedEdge { control_delta: PointDelta::new(px(a), px(b)), anchor_delta: PointDelta::new(px(x), px(y)) };
    let boxed = |x: f64, y: f64, w: f64, h: f64, fill: Option<u32>, stroke: Option<u32>| vec![pen(x, y, fill, stroke), line(w, 0.0), line(0.0, h), line(-w, 0.0), line(0.0, -h)];
    let side = |fill: FillStyle, lines: Vec<LineStyle>, shape: Vec<ShapeRecord>| {
        let all = Rectangle { x_min: px(0.0), x_max: px(64.0), y_min: px(0.0), y_max: px(64.0) };
        MorphShape { shape_bounds: all, edge_bounds: all, fill_styles: vec![fill], line_styles: lines, shape }
    };
    // (a gradient is 32768 units across: `size` pixels here, round `x`, `y`)
    let across = |size: f64, x: f64, y: f64| { let k = Fixed16::from_f64(size * 20.0 / 32768.0); Matrix { a: k, b: Fixed16::ZERO, c: Fixed16::ZERO, d: k, tx: px(x), ty: px(y) } };
    let gradient = |matrix: Matrix, stops: [(u8, [u8; 3]); 3]| Gradient { matrix, spread: GradientSpread::Pad, interpolation: GradientInterpolation::Rgb, records: stops.map(|(ratio, c)| GradientRecord { ratio, color: rgb(c) }).to_vec() };
    let plain = |c| Color(rgb(c));
    let of = |start, end| DefineMorphShape { version: 2, id: 0, flags: DefineMorphShapeFlag::HAS_SCALING_STROKES, start, end };
    let stroke = |w: f64, c| LineStyle::new().with_width(px(w)).with_color(rgb(c));
    let painted = |x: f64, k: f64| Bitmap { id: picture, matrix: Matrix { a: Fixed16::from_f64(20.0 * k), b: Fixed16::ZERO, c: Fixed16::ZERO, d: Fixed16::from_f64(20.0 * k), tx: px(x), ty: px(4.0) }, is_smoothed: false, is_repeating: false };
    vec![
        ("solid", of(side(plain(red), vec![], boxed(4.0, 4.0, 20.0, 20.0, Some(1), None)), side(plain(blue), vec![], boxed(20.0, 12.0, 40.0, 48.0, None, None)))),
        ("linear", of(side(LinearGradient(gradient(across(40.0, 20.0, 20.0), [(0, red), (60, gold), (255, blue)])), vec![], boxed(4.0, 4.0, 40.0, 40.0, Some(1), None)),
                      side(LinearGradient(gradient(across(64.0, 40.0, 20.0), [(20, green), (200, blue), (255, red)])), vec![], boxed(12.0, 12.0, 48.0, 48.0, None, None)))),
        ("radial", of(side(RadialGradient(gradient(across(40.0, 20.0, 20.0), [(0, gold), (120, red), (255, blue)])), vec![], boxed(4.0, 4.0, 48.0, 48.0, Some(1), None)),
                      side(RadialGradient(gradient(across(80.0, 40.0, 44.0), [(0, blue), (60, green), (255, gold)])), vec![], boxed(8.0, 8.0, 52.0, 52.0, None, None)))),
        // (a straight side bowing out)
        ("curved", of(side(plain(green), vec![], boxed(8.0, 24.0, 40.0, 24.0, Some(1), None)),
                      side(plain(gold), vec![], vec![pen(8.0, 24.0, None, None), curve(20.0, -36.0, 20.0, 36.0), line(0.0, 24.0), curve(-20.0, -20.0, -20.0, 20.0), line(0.0, -24.0)]))),
        // (two boxes lying partly over each other, which is a hole, that come apart)
        ("parted", of(side(plain(blue), vec![], [boxed(4.0, 4.0, 24.0, 24.0, Some(1), None), boxed(16.0, 16.0, 24.0, 24.0, None, None)].concat()),
                      side(plain(red), vec![], [boxed(4.0, 4.0, 20.0, 20.0, None, None), boxed(36.0, 36.0, 24.0, 24.0, None, None)].concat()))),
        // (the pen lifted at the end alone: at the start the second box goes on from where the first stopped, over part of it)
        ("lifted", of(side(plain(gold), vec![], [boxed(4.0, 4.0, 24.0, 24.0, Some(1), None), vec![line(20.0, 0.0), line(0.0, 20.0), line(-20.0, 0.0), line(0.0, -20.0)]].concat()),
                      side(plain(red), vec![], [boxed(4.0, 4.0, 20.0, 20.0, None, None), boxed(32.0, 32.0, 28.0, 28.0, None, None)].concat()))),
        ("lined", of(side(plain(gold), vec![stroke(4.0, red)], boxed(8.0, 8.0, 24.0, 24.0, Some(1), Some(1))), side(plain(green), vec![stroke(10.0, blue)], boxed(12.0, 12.0, 40.0, 40.0, None, None)))),
        ("picture", of(side(painted(4.0, 1.0), vec![], boxed(4.0, 4.0, 33.0, 40.0, Some(1), None)), side(painted(12.0, 1.4), vec![], boxed(12.0, 4.0, 46.0, 56.0, None, None)))),
    ]
}

/// a sound as a package keeps it: how, how many samples a second it says, whether for two sides, how
/// many samples it holds a side, its bytes
pub struct Coded { pub how: swf::AudioCompression, pub rate: u16, pub stereo: bool, pub samples: u32, pub data: Vec<u8> }

/// the package's sounds, each under its name (the class it is linked to), kept as they are given here
pub fn sounds_as(package: &[u8], sounds: Vec<(&str, Coded)>) -> Vec<u8> {
    edited(package, |tags| {
        for (name, s) in sounds {
            let id = tags.iter().find_map(|t| if let Tag::SymbolClass(all) = t { all.iter().find(|l| l.class_name.to_string_lossy(swf::UTF_8) == name).map(|l| l.id) } else { None }).expect("a sound of that name");
            let tag = tags.iter_mut().find(|t| matches!(t, Tag::DefineSound(s) if s.id == id)).expect("a sound");
            *tag = Tag::DefineSound(swf::Sound { id, num_samples: s.samples, data: kept(s.data),
                format: swf::SoundFormat { compression: s.how, sample_rate: s.rate, is_stereo: s.stereo, is_16_bit: true } });
        }
    })
}

/// bits packed into bytes, from either end of each
struct Bits { bytes: Vec<u8>, at: usize, low_first: bool }

impl Bits {
    fn new(low_first: bool) -> Bits { Bits { bytes: vec![], at: 0, low_first } }
    fn put(&mut self, value: u32, bits: usize) {
        for i in 0..bits {
            if self.at.is_multiple_of(8) { self.bytes.push(0); }
            let bit = value >> (if self.low_first { i } else { bits - 1 - i }) & 1;
            *self.bytes.last_mut().unwrap() |= (bit as u8) << (if self.low_first { self.at % 8 } else { 7 - self.at % 8 });
            self.at += 1;
        }
    }
}

/// `blocks` of Nellymoser, 256 samples each, of a tone at five 256ths of the rate
pub fn nellymoser(blocks: usize) -> Coded {
    let mut b = Bits::new(true);
    for _ in 0..blocks {
        // (how loud each band is: the first from a table, each after it by how much more or less. all
        // are as quiet as can be but the third, which is lines four and five of the 128)
        b.put(0, 6);
        for step in [31, 31, 0, 0] { b.put(step, 5); }
        for _ in 0..18 { b.put(17, 5); }
        // (then two halves of 128 samples, every line at its lowest in one and at its highest in the other)
        for bit in [0, 1] { for _ in 0..198 { b.put(bit, 1); } }
    }
    assert_eq!(b.bytes.len(), blocks * 64);
    Coded { how: swf::AudioCompression::Nellymoser, rate: 22050, stereo: false, samples: blocks as u32 * 256, data: b.bytes }
}

/// what an MP3's two sides are made of
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sides {
    /// one side only
    One,
    /// each on its own: the tone on the left
    Apart,
    /// their middle and their difference: the tone on the right
    Middle,
    /// one, and how much of it each side has: `LEAN` of the tone on the left
    Lean,
    /// both of those said at once, where the second counts
    MiddleLean,
}

/// a kind of MP3: samples a second (44100, 22050 or 11025, each a version of the format of its own),
/// its sides, a checksum on each frame, every other frame at a higher bitrate
#[derive(Clone, Copy, Debug)]
pub struct Mp3 { pub rate: u16, pub sides: Sides, pub checked: bool, pub varies: bool }

impl Mp3 {
    pub const PLAIN: Mp3 = Mp3 { rate: 44100, sides: Sides::One, checked: false, varies: false };
    /// how many samples a frame has a side
    pub fn frame(self) -> usize { if self.rate == 44100 { 1152 } else { 576 } }
    /// the left side's strength for the right's, for one that leans
    pub fn lean(self) -> f64 { if self.rate == 44100 { (std::f64::consts::PI / 6.0).tan() } else { 0.5f64.powf(1.5) } }
}

/// MP3 as a package keeps it: `quiet` frames of nothing, then `loud` of a tone (line 11 of 576 between
/// nothing and half the rate), of which the first `skipped` samples are to be left out
pub fn mp3(kind: Mp3, quiet: usize, loud: usize, skipped: u16) -> Coded {
    let two = kind.sides != Sides::One;
    let first = kind.rate == 44100;
    // (the version, and the bitrates it is written at: their number in the header, and how much they are)
    let (version, rates) = match kind.rate { 44100 => (3, [(9, 128), (11, 192)]), 22050 => (2, [(8, 64), (11, 112)]), _ => (0, [(4, 32), (8, 64)]) };
    let mut data = skipped.to_le_bytes().to_vec();
    for f in 0..quiet + loud {
        let (index, kbits) = rates[(kind.varies && f % 2 == 1) as usize];
        let len = if first { 144_000 } else { 72_000 } * kbits / kind.rate as usize;
        let mut head = Bits::new(false);
        for (value, bits) in [(0x7FF, 11), (version, 2), (1, 2), (!kind.checked as u32, 1), (index, 4), (0, 2 + 1 + 1), (if !two { 3 } else if kind.sides == Sides::Apart { 0 } else { 1 }, 2),
            (match kind.sides { Sides::Middle => 2, Sides::Lean => 1, Sides::MiddleLean => 3, _ => 0 }, 2), (0, 4)] { head.put(value, bits); }
        // (a granule of a side: nothing, the tone, or how far it leans in each band; the bits it takes)
        let (mut side, mut main) = (Bits::new(false), Bits::new(false));
        side.put(0, match (first, two) { (true, false) => 9 + 5 + 4, (true, true) => 9 + 3 + 8, (false, false) => 8 + 1, (false, true) => 8 + 2 });
        for _ in 0..if first { 2 } else { 1 } {
            for right in [false, true].into_iter().take(1 + two as usize) {
                let leans = right && matches!(kind.sides, Sides::Lean | Sides::MiddleLean);
                let tone = f >= quiet && !leans && !(right && kind.sides == Sides::Apart);
                // (its bands' numbers three bits each: eleven of them in the first version, 7 in the others)
                let (bands, compress) = if !leans { (0, 0) } else if first { (11, 4) } else { (7, 3 * 36 * 2 + 1) };
                side.put(if tone { 9 } else { 3 * bands }, 12);
                side.put(if tone { 6 } else { 0 }, 9);
                side.put(200, 8);
                side.put(compress, if first { 4 } else { 9 });
                side.put(0, 1);
                for _ in 0..3 { side.put(1, 5); }
                side.put(0, 4 + 3 + if first { 3 } else { 2 });
                for _ in 0..bands { main.put(if first { 2 } else { 5 }, 3); }
                // (ten lines of nothing in five pairs, then a nothing and a one, with its sign: turned over
                // in the difference, so it is the left that has none)
                if tone { main.put(0b11111, 5); main.put(0b001, 3); main.put((right && kind.sides == Sides::Middle) as u32, 1); }
            }
        }
        let mut frame = head.bytes;
        if kind.checked {
            let sum = frame[2..].iter().chain(&side.bytes).fold(0xFFFFu16, |sum, b| (0..8).rev().fold(sum, |s, i| (s << 1) ^ if (s >> 15) as u8 ^ (b >> i & 1) == 1 { 0x8005 } else { 0 }));
            frame.extend(sum.to_be_bytes());
        }
        frame.extend(side.bytes);
        frame.extend(main.bytes);
        assert!(frame.len() <= len);
        frame.resize(len, 0);
        data.extend(frame);
    }
    Coded { how: swf::AudioCompression::Mp3, rate: kind.rate, stereo: two, samples: ((quiet + loud) * kind.frame()) as u32 - skipped as u32, data }
}

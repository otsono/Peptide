//! A package's movie clips as pictures, frame by frame.
//!
//! Any clip the package exports by name can be drawn the way the player shows it: every frame of
//! its timeline, nested clips playing their own timelines, masks, colour transforms, filters and
//! blends, each placement through its whole matrix (turns and skews included). All of a clip's
//! frames share one canvas, so they play back in register like the frames of a GIF.
//!
//! Boxes the format names (hit boxes, item boxes and the like) are left out: the game reads them
//! and never shows them.
//!
//! A nested clip plays from where it was placed, through its own frame scripts: a frame that stops
//! it holds it there, one that sends it to a label or a frame sends it there, one that hides it
//! (a guide the game only measures) hides it. A script that decides
//! by what happens in a match (a hit, a button) can't be known from the package; a jump left to
//! chance is taken when it is the likelier way.

use std::collections::{BTreeMap, HashMap};

use anyhow::{anyhow, Result};
use image::RgbaImage;
use tiny_skia::{FilterQuality, IntSize, Mask, MaskType, Pixmap, PixmapPaint, Transform};

use crate::swf_timeline::{self, Placed, Tint};

/// A clip the package exports by name.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub id: u16,
    pub frames: u16,
}

/// A rendered clip: one picture per frame (all the same size), and where the canvas's top-left
/// sits in the clip's own coordinates.
pub struct Frames {
    pub pictures: Vec<RgbaImage>,
    pub origin: (f64, f64),
    /// the package's frame rate, frames a second
    pub rate: f64,
}

/// Every clip the package exports by name, in the order it names them.
pub fn clips(swf: &swf::Swf<'_>) -> Vec<Clip> {
    let sprites: HashMap<u16, u16> = swf.tags.iter().filter_map(|t| match t {
        swf::Tag::DefineSprite(s) => Some((s.id, s.num_frames)),
        _ => None,
    }).collect();
    let mut out = Vec::new();
    for tag in &swf.tags {
        if let swf::Tag::SymbolClass(links) = tag {
            for l in links {
                let Some(frames) = sprites.get(&l.id) else { continue };
                let name = l.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                if name.is_empty() || out.iter().any(|c: &Clip| c.name == name) { continue }
                out.push(Clip { name, id: l.id, frames: (*frames).max(1) });
            }
        }
    }
    out
}

/// How a nested clip plays, as Flash lets a placed symbol be set to play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// through its own frame scripts, the way the game plays it
    #[default]
    Scripted,
    /// round and round from `first`
    Loop,
    /// from `first` to its end, then held there
    Once,
    /// `first` only
    Single,
}

/// A nested clip's playback: its mode, the frame it starts on (0-based), and how it blends with
/// what is under it (a blend mode as Flash names it, lowercase: "multiply", "screen", "add", ...;
/// none for as the package has it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Play {
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub first: usize,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "blend_name")]
    pub blend: Option<swf::BlendMode>,
}

impl Play {
    /// whether it plays and draws as the package has it
    pub fn as_is(&self) -> bool { self.mode == Mode::Scripted && self.first == 0 && self.blend.is_none() }
}

/// a blend mode by the name Flash gives it
mod blend_name {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(b: &Option<swf::BlendMode>, s: S) -> Result<S::Ok, S::Error> {
        match b { Some(b) => s.serialize_str(&b.to_string()), None => s.serialize_none() }
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Option<swf::BlendMode>, D::Error> {
        let s: Option<String> = Option::deserialize(d)?;
        Ok(s.and_then(|s| s.parse().ok()))
    }
}

/// What to draw: a clip the package exports (`root`), or a clip nested in it, reached by the
/// placements leading to it (each a depth and the clip placed there); which of its frames
/// (`first` to `last`, 0-based, all when unset); and how each clip nested in it plays, by the
/// placements leading to that one from here (`"depth:clip/depth:clip"`). Nested clips are a
/// package's own: a Fraymakers project has none (`publish_features.jsonc`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClipDef {
    pub root: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<(u16, u16)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<usize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub nested: BTreeMap<String, Play>,
}

impl ClipDef {
    pub fn of(root: &str) -> ClipDef { ClipDef { root: root.to_string(), ..Default::default() } }
}

/// A clip nested in another: the placement it is reached by, what it is called, and how it plays
/// there now.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Nested {
    /// the placements leading to it from the clip being drawn, as `ClipDef::nested` keys them
    pub key: String,
    pub depth: u16,
    pub clip: u16,
    /// its instance name, else the class it is bound to
    pub name: Option<String>,
    pub class: Option<String>,
    pub frames: usize,
    /// whether it nests clips of its own
    pub nests: bool,
    pub play: Play,
}

/// The clips nested in the one `def` draws, one level down from the placements `sub` leads to, and
/// how many frames the clip `sub` leads to has.
pub fn nested(swf: &swf::Swf<'_>, def: &ClipDef, sub: &[(u16, u16)]) -> Result<(usize, Vec<Nested>)> {
    let lib = Library::new(swf, &[]);
    let mut id = target(swf, def)?;
    if let Some(&(_, c)) = sub.last() { id = c }
    let Some(timeline) = lib.frames_of(id) else { return Ok((1, Vec::new())) };
    let base: Vec<String> = sub.iter().map(|(d, c)| format!("{d}:{c}")).collect();
    let mut out: Vec<Nested> = Vec::new();
    for list in timeline.iter() {
        for p in list {
            if !lib.sprites.contains_key(&p.char_id) || p.clip_depth.is_some() { continue }
            if p.name.as_deref().is_some_and(|n| crate::sprite_parser::BoxType::from_instance_name(n).is_some()) { continue }
            if out.iter().any(|n| n.depth == p.depth && n.clip == p.char_id) { continue }
            let key = base.iter().cloned().chain([format!("{}:{}", p.depth, p.char_id)]).collect::<Vec<_>>().join("/");
            let frames = lib.frames_of(p.char_id).map(|t| t.len()).unwrap_or(1);
            let nests = lib.frames_of(p.char_id).is_some_and(|t| t.iter().flatten().any(|q| lib.sprites.contains_key(&q.char_id)));
            out.push(Nested {
                play: def.nested.get(&key).copied().unwrap_or_default(), key,
                depth: p.depth, clip: p.char_id, name: p.name.clone(), class: lib.classes.get(&p.char_id).cloned(),
                frames, nests,
            });
        }
    }
    out.sort_by_key(|n| n.depth);
    Ok((timeline.len(), out))
}

/// the clip a def draws
fn target(swf: &swf::Swf<'_>, def: &ClipDef) -> Result<u16> {
    let root = clips(swf).into_iter().find(|c| c.name == def.root)
        .ok_or_else(|| anyhow!("the package exports no clip named {}", def.root))?;
    Ok(def.path.last().map(|(_, c)| *c).unwrap_or(root.id))
}

/// Draw the clip the package exports as `name`, every frame of it.
pub fn render(swf: &swf::Swf<'_>, abcs: &[crate::abc_parser::AbcFile], name: &str) -> Result<Frames> {
    render_def(swf, abcs, &ClipDef::of(name))
}

/// Draw what `def` says: a clip, the frames it asks for, its nested clips played as it sets them.
pub fn render_def(swf: &swf::Swf<'_>, abcs: &[crate::abc_parser::AbcFile], def: &ClipDef) -> Result<Frames> {
    let id = target(swf, def)?;
    let name = &def.root;
    let mut lib = Library::new(swf, abcs);
    lib.plays = def.nested.clone();
    let len = lib.frames_of(id).map(|f| f.len()).unwrap_or(1);
    let first = def.first.unwrap_or(0).min(len - 1);
    let last = def.last.unwrap_or(len - 1).clamp(first, len - 1);
    let run: Vec<usize> = (first..=last).collect();
    let count = run.len();

    // where everything lands over the whole run, so every frame shares one canvas
    let mut bounds = Bounds::default();
    for &f in &run {
        lib.walk(id, f, "", &Affine::ID, &Tint::ID, 0, &mut Sink::Bounds(&mut bounds));
    }
    let Some((x0, y0, x1, y1)) = bounds.rect() else { return Err(anyhow!("{name} draws nothing")) };
    // room for what a filter grows around the art; trimmed off again below
    let pad = if bounds.filtered { 48.0 } else { 1.0 };
    let (x0, y0) = ((x0 - pad).floor(), (y0 - pad).floor());
    let (w, h) = (((x1 + pad) - x0).ceil(), ((y1 + pad) - y0).ceil());
    if !(1.0..=4096.0).contains(&w) || !(1.0..=4096.0).contains(&h) {
        return Err(anyhow!("{name} is {w}x{h}, past the largest picture this draws"));
    }
    let place = Affine([1.0, 0.0, 0.0, 1.0, -x0, -y0]);

    let mut drawn = Vec::with_capacity(count);
    for &f in &run {
        let mut canvas = Pixmap::new(w as u32, h as u32).ok_or_else(|| anyhow!("no canvas"))?;
        lib.walk(id, f, "", &place, &Tint::ID, 0, &mut Sink::Draw(&mut canvas, None));
        drawn.push(canvas);
    }

    // trim to what any frame painted, the same rectangle for all of them
    let (mut tx0, mut ty0, mut tx1, mut ty1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for c in &drawn {
        for (i, px) in c.data().as_chunks::<4>().0.iter().enumerate() {
            if px[3] == 0 { continue }
            let (x, y) = (i as u32 % c.width(), i as u32 / c.width());
            tx0 = tx0.min(x); ty0 = ty0.min(y); tx1 = tx1.max(x + 1); ty1 = ty1.max(y + 1);
        }
    }
    if tx0 >= tx1 { return Err(anyhow!("{name} draws nothing")) }
    let pictures = drawn.iter().map(|c| {
        let mut img = RgbaImage::new(tx1 - tx0, ty1 - ty0);
        for y in ty0..ty1 {
            for x in tx0..tx1 {
                let p = c.pixel(x, y).unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT).demultiply();
                img.put_pixel(x - tx0, y - ty0, image::Rgba([p.red(), p.green(), p.blue(), p.alpha()]));
            }
        }
        img
    }).collect();
    Ok(Frames { pictures, origin: (x0 + tx0 as f64, y0 + ty0 as f64), rate: swf.header.frame_rate().to_f64() })
}

/// The clips a package (its SWF bytes, unwrapped) exports by name.
pub fn clips_in(swf_bytes: &[u8]) -> Result<Vec<Clip>> {
    let buf = swf::decompress_swf(swf_bytes)?;
    Ok(clips(&swf::parse_swf(&buf)?))
}

/// A clip as the game shows it: each picture that differs from the one before, and how many of
/// the game's frames (60 a second) it stays up for. A run of frames that draw the same picture is
/// one picture held, the way a GIF holds one.
pub fn shown_in(swf_bytes: &[u8], def: &ClipDef) -> Result<Vec<(RgbaImage, u32)>> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let f = render_def(&swf::parse_swf(&buf)?, &abcs_of(swf_bytes), def)?;
    Ok(held(f.pictures, f.rate))
}

/// `nested`, from the package's bytes.
pub fn nested_in(swf_bytes: &[u8], def: &ClipDef, sub: &[(u16, u16)]) -> Result<(usize, Vec<Nested>)> {
    let buf = swf::decompress_swf(swf_bytes)?;
    nested(&swf::parse_swf(&buf)?, def, sub)
}

/// Frames at `rate` a second as pictures held for whole frames at 60: each source frame starts
/// where its own time rounds to, so a rate that doesn't divide 60 still keeps its overall pace.
pub fn held(pictures: Vec<RgbaImage>, rate: f64) -> Vec<(RgbaImage, u32)> {
    let per = 60.0 / if rate > 0.0 { rate } else { 30.0 };
    let at = |i: usize| (i as f64 * per).round() as u32;
    let mut out: Vec<(RgbaImage, u32, usize)> = Vec::new();
    for (i, p) in pictures.into_iter().enumerate() {
        match out.last_mut() {
            Some(last) if last.0 == p => {}
            _ => out.push((p, 0, i)),
        }
        let n = out.len();
        out[n - 1].1 = at(i + 1) - at(out[n - 1].2);
    }
    out.into_iter().map(|(p, n, _)| (p, n.max(1))).collect()
}

/// The package's code, where its clips' frame scripts are.
pub fn abcs_of(swf_bytes: &[u8]) -> Vec<crate::abc_parser::AbcFile> {
    crate::swf_parser::parse(swf_bytes)
        .map(|sw| sw.abc_blocks.iter().filter_map(|b| crate::abc_parser::parse(b).ok()).collect())
        .unwrap_or_default()
}

/// A 2x3 matrix in the player's order: a b c d tx ty.
#[derive(Clone, Copy, Debug)]
struct Affine([f64; 6]);

impl Affine {
    const ID: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    fn of(m: &swf_timeline::Matrix) -> Affine { Affine([m.a, m.b, m.c, m.d, m.tx, m.ty]) }
    /// `inner` placed inside `self`
    fn then(&self, inner: &Affine) -> Affine {
        let (p, q) = (self.0, inner.0);
        Affine([
            p[0] * q[0] + p[2] * q[1], p[1] * q[0] + p[3] * q[1],
            p[0] * q[2] + p[2] * q[3], p[1] * q[2] + p[3] * q[3],
            p[0] * q[4] + p[2] * q[5] + p[4], p[1] * q[4] + p[3] * q[5] + p[5],
        ])
    }
    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let m = self.0;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }
    /// how many pixels one unit becomes, at the most
    fn scale(&self) -> f64 {
        let m = self.0;
        (m[0] * m[0] + m[1] * m[1]).sqrt().max((m[2] * m[2] + m[3] * m[3]).sqrt())
    }
    fn skia(&self) -> Transform {
        let m = self.0;
        Transform::from_row(m[0] as f32, m[1] as f32, m[2] as f32, m[3] as f32, m[4] as f32, m[5] as f32)
    }
}

#[derive(Default)]
struct Bounds { rect: Option<(f64, f64, f64, f64)>, filtered: bool }

impl Bounds {
    fn add(&mut self, x: f64, y: f64) {
        self.rect = Some(match self.rect {
            Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
            None => (x, y, x, y),
        });
    }
    fn rect(&self) -> Option<(f64, f64, f64, f64)> { self.rect }
}

/// Where a walk goes: into the run's bounds, or onto a canvas through an optional mask.
enum Sink<'s> {
    Bounds(&'s mut Bounds),
    Draw(&'s mut Pixmap, Option<&'s Mask>),
}

/// A clip's frame scripts, as far as they move its own playhead.
struct Scripts {
    jumps: Vec<(u32, crate::abc_parser::LabelJump)>,
    labels: HashMap<String, usize>,
    /// (1-based frame, whether that frame's script leaves its clip shown)
    shows: Vec<(u32, bool)>,
}

impl Scripts {
    /// the playhead lands on `pos`: what that frame's script does to it. a jump doesn't run the
    /// script of the frame it lands on, so two frames that send to each other can't spin
    fn land(&self, pos: &mut usize, stopped: &mut bool, shown: &mut bool, len: usize) {
        use crate::abc_parser::LabelJump;
        if let Some((_, v)) = self.shows.iter().find(|(f, _)| *f as usize == *pos + 1) { *shown = *v }
        let Some((_, j)) = self.jumps.iter().find(|(f, _)| *f as usize == *pos + 1) else { return };
        let to = |l: &str| self.labels.get(l).copied();
        match j {
            LabelJump::Stop => *stopped = true,
            LabelJump::Hold(l) => { if let Some(f) = to(l) { *pos = f } *stopped = true }
            LabelJump::Always(l) => { if let Some(f) = to(l) { *pos = f } }
            LabelJump::Chance { pct, target } => { if *pct >= 50 { if let Some(f) = to(target) { *pos = f } } }
            LabelJump::ToFrame(k) => *pos = (*k as usize).saturating_sub(1).min(len.saturating_sub(1)),
        }
    }
}

/// A drawn leaf, straight alpha, and where its pixel (0,0) sits in its own units.
struct Leaf { rgba: Vec<u8>, w: u32, h: u32, origin: (f64, f64), per_unit: f64 }

const MAX_NEST: u32 = 16;

struct Library<'a> {
    shapes: BTreeMap<u16, &'a swf::Shape>,
    morphs: BTreeMap<u16, &'a swf::DefineMorphShape>,
    sprites: BTreeMap<u16, &'a swf::Sprite<'a>>,
    bitmaps: BTreeMap<u16, (u32, u32, Vec<u8>)>,
    timelines: std::cell::RefCell<HashMap<u16, std::rc::Rc<Vec<Vec<Placed>>>>>,
    leaves: std::cell::RefCell<HashMap<(u16, u16, i32), Option<std::rc::Rc<Leaf>>>>,
    /// the class each clip is bound to, and the package's code
    classes: HashMap<u16, String>,
    abcs: &'a [crate::abc_parser::AbcFile],
    /// each clip's frame scripts (1-based frame, what it does) and labels (name, 0-based frame)
    scripts: std::cell::RefCell<HashMap<u16, std::rc::Rc<Scripts>>>,
    /// where a clip's playhead is each frame after it was placed (and whether it shows), and
    /// whether its scripts have stopped it, by clip and its length
    #[allow(clippy::type_complexity)]
    heads: std::cell::RefCell<HashMap<(u16, usize), (Vec<(usize, bool)>, bool)>>,
    /// how nested clips are set to play, by the placements leading to them
    plays: BTreeMap<String, Play>,
}

impl<'a> Library<'a> {
    fn new(swf: &'a swf::Swf<'a>, abcs: &'a [crate::abc_parser::AbcFile]) -> Self {
        let mut l = Library {
            shapes: BTreeMap::new(), morphs: BTreeMap::new(), sprites: BTreeMap::new(),
            bitmaps: BTreeMap::new(), timelines: Default::default(), leaves: Default::default(),
            classes: HashMap::new(), abcs, scripts: Default::default(), heads: Default::default(), plays: BTreeMap::new(),
        };
        for tag in &swf.tags {
            if let swf::Tag::SymbolClass(links) = tag {
                for k in links { l.classes.insert(k.id, k.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string()); }
            }
        }
        use crate::image_extractor::{decode_jpeg3, decode_jpeg_bytes, decode_lossless};
        for tag in &swf.tags {
            match tag {
                swf::Tag::DefineShape(s) => { l.shapes.insert(s.id, s); }
                swf::Tag::DefineMorphShape(m) => { l.morphs.insert(m.id, m); }
                swf::Tag::DefineSprite(s) => { l.sprites.insert(s.id, s); }
                swf::Tag::DefineBitsLossless(b) => {
                    if let Ok(rgba) = decode_lossless(b) { l.bitmaps.insert(b.id, (b.width as u32, b.height as u32, rgba)); }
                }
                swf::Tag::DefineBitsJpeg3(j) => {
                    if let Ok((w, h, rgba)) = decode_jpeg3(j) { l.bitmaps.insert(j.id, (w, h, rgba)); }
                }
                swf::Tag::DefineBitsJpeg2 { id, jpeg_data } | swf::Tag::DefineBits { id, jpeg_data } => {
                    if let Ok((w, h, rgba)) = decode_jpeg_bytes(jpeg_data) { l.bitmaps.insert(*id, (w, h, rgba)); }
                }
                _ => {}
            }
        }
        l
    }

    fn scripts_of(&self, id: u16) -> std::rc::Rc<Scripts> {
        if let Some(s) = self.scripts.borrow().get(&id) { return s.clone() }
        let jumps = self.classes.get(&id)
            .map(|c| self.abcs.iter().flat_map(|a| crate::abc_parser::extract_label_jumps(a, c)).collect())
            .unwrap_or_default();
        let mut labels = HashMap::new();
        let mut frame = 0usize;
        for tag in self.sprites.get(&id).map(|s| &s.tags[..]).unwrap_or(&[]) {
            match tag {
                swf::Tag::FrameLabel(fl) => { labels.entry(fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string()).or_insert(frame); }
                swf::Tag::ShowFrame => frame += 1,
                _ => {}
            }
        }
        // (a frame's script that shows or hides its own clip)
        let seen = crate::re!(r"(?:^|[\s;{(])(?:self\.|this\.)?visible\s*=\s*(true|false)\b");
        let shows = self.classes.get(&id)
            .map(|c| self.abcs.iter().flat_map(|a| crate::abc_parser::extract_frame_scripts(a, c))
                .filter_map(|(f, code)| seen.captures_iter(&code).last().map(|m| (f, &m[1] == "true"))).collect())
            .unwrap_or_default();
        let s = std::rc::Rc::new(Scripts { jumps, labels, shows });
        self.scripts.borrow_mut().insert(id, s.clone());
        s
    }

    /// Where a nested clip's playhead is `age` frames after it was placed: it starts on its first
    /// frame and moves on one a frame, each frame's script run as the playhead lands on it.
    /// Also whether its scripts have left it shown.
    fn playhead(&self, id: u16, len: usize, age: usize) -> (usize, bool) {
        let s = self.scripts_of(id);
        if s.jumps.is_empty() && s.shows.is_empty() { return (age % len.max(1), true) }
        let mut heads = self.heads.borrow_mut();
        // (each clip's run so far, carried on as far as asked: where it is, whether stopped, whether shown)
        let run = heads.entry((id, len)).or_insert_with(|| {
            let (mut pos, mut stopped, mut shown) = (0usize, false, true);
            s.land(&mut pos, &mut stopped, &mut shown, len);
            (vec![(pos, shown)], stopped)
        });
        while run.0.len() <= age {
            let &(mut pos, mut shown) = run.0.last().unwrap_or(&(0, true));
            if !run.1 {
                pos = (pos + 1) % len.max(1);
                s.land(&mut pos, &mut run.1, &mut shown, len);
            }
            run.0.push((pos, shown));
        }
        run.0[age]
    }

    fn frames_of(&self, id: u16) -> Option<std::rc::Rc<Vec<Vec<Placed>>>> {
        let sprite = self.sprites.get(&id)?;
        Some(self.timelines.borrow_mut().entry(id)
            .or_insert_with(|| std::rc::Rc::new(swf_timeline::frames(&sprite.tags))).clone())
    }

    /// A shape, morph or bitmap drawn at about `scale` pixels a unit (rounded to a quarter step,
    /// so a run that scales smoothly doesn't draw every frame afresh).
    fn leaf(&self, id: u16, ratio: u16, scale: f64) -> Option<std::rc::Rc<Leaf>> {
        let k = ((scale * 4.0).round() / 4.0).clamp(0.25, 8.0);
        let key = (id, ratio, (k * 4.0) as i32);
        if let Some(l) = self.leaves.borrow().get(&key) { return l.clone() }
        let made = self.draw_leaf(id, ratio, k).map(std::rc::Rc::new);
        self.leaves.borrow_mut().insert(key, made.clone());
        made
    }

    fn draw_leaf(&self, id: u16, ratio: u16, k: f64) -> Option<Leaf> {
        if let Some((w, h, rgba)) = self.bitmaps.get(&id) {
            return Some(Leaf { rgba: rgba.clone(), w: *w, h: *h, origin: (0.0, 0.0), per_unit: 1.0 });
        }
        if let Some(shape) = self.shapes.get(&id) {
            let b = &shape.shape_bounds;
            let has_bitmap = shape.styles.fill_styles.iter().any(|f| matches!(f, swf::FillStyle::Bitmap { .. }))
                || shape.shape.iter().any(|r| matches!(r, swf::ShapeRecord::StyleChange(s)
                    if s.new_styles.as_ref().is_some_and(|n| n.fill_styles.iter().any(|f| matches!(f, swf::FillStyle::Bitmap { .. })))));
            if has_bitmap {
                let (bw, bh) = ((b.x_max.to_pixels() - b.x_min.to_pixels()).ceil().max(1.0),
                                (b.y_max.to_pixels() - b.y_min.to_pixels()).ceil().max(1.0));
                if bw <= 4096.0 && bh <= 4096.0 {
                    if let Some(img) = crate::stage_parser::bitmap_fill_layers(shape, &self.bitmaps, bw as u32, bh as u32) {
                        return Some(Leaf { w: img.width(), h: img.height(), rgba: img.into_raw(),
                            origin: (b.x_min.to_pixels(), b.y_min.to_pixels()), per_unit: 1.0 });
                    }
                }
            }
            let r = crate::vector_raster::rasterize_shape_scaled(
                b, &shape.styles.fill_styles, &shape.styles.line_styles, &shape.shape, k)?;
            return Some(Leaf { rgba: r.rgba, w: r.width, h: r.height, origin: (b.x_min.to_pixels(), b.y_min.to_pixels()), per_unit: k });
        }
        if let Some(m) = self.morphs.get(&id) {
            let r = crate::vector_raster::rasterize_morph(m, ratio as f64 / 65535.0)?;
            return Some(Leaf { rgba: r.rgba, w: r.width, h: r.height, origin: r.origin_px, per_unit: 1.0 });
        }
        None
    }

    /// Draw (or measure) frame `frame` of character `id` through `m` and `tint`.
    /// `key` is the placements leading here from the clip being drawn (empty for that clip).
    #[allow(clippy::too_many_arguments)]
    fn walk(&self, id: u16, frame: usize, key: &str, m: &Affine, tint: &Tint, nest: u32, sink: &mut Sink) {
        if nest > MAX_NEST { return }
        let Some(timeline) = self.frames_of(id) else {
            // (a leaf's "frame" is its morph ratio)
            self.draw_one(id, frame.min(u16::MAX as usize) as u16, m, tint, sink);
            return;
        };
        let len = timeline.len().max(1);
        // where its playhead is `t` frames after it was placed
        let play = self.plays.get(key).copied();
        let head = |t: usize| -> (usize, bool) {
            if nest == 0 { return (t % len, true) }
            match play {
                None | Some(Play { mode: Mode::Scripted, .. }) => self.playhead(id, timeline.len(), t),
                Some(Play { mode: Mode::Loop, first, .. }) => ((first + t) % len, true),
                Some(Play { mode: Mode::Once, first, .. }) => ((first + t).min(len - 1), true),
                Some(Play { mode: Mode::Single, first, .. }) => (first.min(len - 1), true),
            }
        };
        let (at, shown) = head(frame);
        if !shown { return }
        let list = &timeline[at];
        // masks: (from depth, to depth, the mask over the canvas)
        let mut masks: Vec<(u16, u16, Mask)> = Vec::new();
        for p in list {
            // a box the format names (a hit box, an item box) is the game's to read, never drawn in play
            if !p.visible || p.name.as_deref().is_some_and(|n| crate::sprite_parser::BoxType::from_instance_name(n).is_some()) { continue }
            let pm = m.then(&Affine::of(&p.matrix));
            let pt = p.tint.unwrap_or(Tint::ID).under(tint);
            // a nested clip's playhead: how long this depth has held this clip, in time (a clip
            // held on one frame still lets the clips in it play on)
            let child = if key.is_empty() { format!("{}:{}", p.depth, p.char_id) } else { format!("{key}/{}:{}", p.depth, p.char_id) };
            let age = if self.sprites.contains_key(&p.char_id) {
                (0..frame).rev().take_while(|t| timeline[head(*t).0].iter().any(|q| q.depth == p.depth && q.char_id == p.char_id)).count()
            } else { p.ratio.unwrap_or(0) as usize };
            if let Some(to) = p.clip_depth {
                if let Sink::Draw(canvas, _) = sink {
                    let mut shape = match Pixmap::new(canvas.width(), canvas.height()) { Some(s) => s, None => continue };
                    // a mask cuts by its shape, not by how it is coloured
                    self.walk(p.char_id, age, &child, &pm, &Tint::ID, nest + 1, &mut Sink::Draw(&mut shape, None));
                    masks.push((p.depth, to, Mask::from_pixmap(shape.as_ref(), MaskType::Alpha)));
                }
                continue;
            }
            match sink {
                Sink::Bounds(b) => {
                    if !p.filters.is_empty() { b.filtered = true }
                    self.walk(p.char_id, age, &child, &pm, &pt, nest + 1, &mut Sink::Bounds(b));
                }
                Sink::Draw(canvas, outer) => {
                    // every mask over this depth, and the one this clip is drawn through
                    let over: Vec<&Mask> = masks.iter().filter(|(f, t, _)| p.depth > *f && p.depth <= *t).map(|(_, _, mk)| mk).collect();
                    let joined = if over.is_empty() { None } else {
                        let mut j = over[0].clone();
                        for mk in &over[1..] { meet(&mut j, mk) }
                        if let Some(o) = outer { meet(&mut j, o) }
                        Some(j)
                    };
                    let through: Option<&Mask> = joined.as_ref().or(*outer);
                    // (a blend the clip is set to draw with, over the package's own)
                    let blend = self.plays.get(&child).and_then(|q| q.blend).or(p.blend);
                    let plain_blend = blend.is_none_or(|b| matches!(b, swf::BlendMode::Normal | swf::BlendMode::Layer));
                    if p.filters.is_empty() && plain_blend {
                        self.walk(p.char_id, age, &child, &pm, &pt, nest + 1, &mut Sink::Draw(canvas, through));
                        continue;
                    }
                    // a filter or a blend works on the placement as one picture: draw it apart first
                    let Some(mut apart) = Pixmap::new(canvas.width(), canvas.height()) else { continue };
                    self.walk(p.char_id, age, &child, &pm, &pt, nest + 1, &mut Sink::Draw(&mut apart, None));
                    let (mut apart, mut dx, mut dy) = (apart, 0i64, 0i64);
                    if !p.filters.is_empty() {
                        let s = m.scale();
                        let (img, fx, fy) = crate::swf_filter::apply(&to_image(&apart), &p.filters, s, s);
                        (dx, dy) = (fx, fy);
                        if let Some(px) = from_image(&img) { apart = px }
                    }
                    let paint = PixmapPaint { opacity: 1.0, blend_mode: blend_of(blend), quality: FilterQuality::Nearest };
                    canvas.draw_pixmap(dx as i32, dy as i32, apart.as_ref(), &paint, Transform::identity(), through);
                }
            }
        }
    }

    /// A single shape, morph or bitmap.
    fn draw_one(&self, id: u16, ratio: u16, m: &Affine, tint: &Tint, sink: &mut Sink) {
        let Some(leaf) = self.leaf(id, ratio, m.scale()) else { return };
        let (w, h) = (leaf.w as f64 / leaf.per_unit, leaf.h as f64 / leaf.per_unit);
        let (ox, oy) = leaf.origin;
        match sink {
            Sink::Bounds(b) => {
                for (u, v) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
                    let (x, y) = m.apply(ox + u, oy + v);
                    b.add(x, y);
                }
            }
            Sink::Draw(canvas, mask) => {
                let mut data = leaf.rgba.clone();
                for px in data.as_chunks_mut::<4>().0 {
                    if !tint.is_id() {
                        // the player's rule: scale, then offset, then clamp
                        for c in 0..4 { px[c] = (px[c] as f64 * tint.mul[c] + tint.add[c]).round().clamp(0.0, 255.0) as u8 }
                    }
                    let a = px[3] as u32;
                    for c in &mut px[..3] { *c = ((*c as u32 * a + 127) / 255) as u8 }
                }
                let Some(pix) = IntSize::from_wh(leaf.w, leaf.h).and_then(|s| Pixmap::from_vec(data, s)) else { return };
                let at = m.then(&Affine([1.0 / leaf.per_unit, 0.0, 0.0, 1.0 / leaf.per_unit, ox, oy]));
                let paint = PixmapPaint { opacity: 1.0, blend_mode: tiny_skia::BlendMode::SourceOver, quality: FilterQuality::Bicubic };
                canvas.draw_pixmap(0, 0, pix.as_ref(), &paint, at.skia(), *mask);
            }
        }
    }
}

/// `a` where `b` also lets through
fn meet(a: &mut Mask, b: &Mask) {
    for (x, y) in a.data_mut().iter_mut().zip(b.data()) { *x = ((*x as u32 * *y as u32 + 127) / 255) as u8 }
}

fn blend_of(b: Option<swf::BlendMode>) -> tiny_skia::BlendMode {
    use tiny_skia::BlendMode as T;
    match b {
        Some(swf::BlendMode::Multiply) => T::Multiply,
        Some(swf::BlendMode::Screen) => T::Screen,
        Some(swf::BlendMode::Lighten) => T::Lighten,
        Some(swf::BlendMode::Darken) => T::Darken,
        Some(swf::BlendMode::Difference) => T::Difference,
        Some(swf::BlendMode::Add) => T::Plus,
        Some(swf::BlendMode::Overlay) => T::Overlay,
        Some(swf::BlendMode::HardLight) => T::HardLight,
        Some(swf::BlendMode::Alpha) => T::DestinationIn,
        Some(swf::BlendMode::Erase) => T::DestinationOut,
        _ => T::SourceOver,
    }
}

fn to_image(p: &Pixmap) -> RgbaImage {
    let mut img = RgbaImage::new(p.width(), p.height());
    for (i, px) in p.pixels().iter().enumerate() {
        let c = px.demultiply();
        img.put_pixel(i as u32 % p.width(), i as u32 / p.width(), image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]));
    }
    img
}

fn from_image(img: &RgbaImage) -> Option<Pixmap> {
    let mut data = img.as_raw().clone();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        for c in &mut px[..3] { *c = ((*c as u32 * a + 127) / 255) as u8 }
    }
    Pixmap::from_vec(data, IntSize::from_wh(img.width(), img.height())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_shown_for_several_frames_is_one_picture_held() {
        let (a, b) = (RgbaImage::new(1, 1), RgbaImage::from_pixel(1, 1, image::Rgba([9, 9, 9, 255])));
        let got: Vec<u32> = held(vec![a.clone(), a.clone(), b.clone(), a], 30.0).into_iter().map(|x| x.1).collect();
        assert_eq!(got, [4, 2, 2]);
        // 24 a second: 2.5 game frames each, kept on pace
        let got: Vec<u32> = held(vec![b.clone(), RgbaImage::new(1, 1), b], 24.0).into_iter().map(|x| x.1).collect();
        assert_eq!(got.iter().sum::<u32>(), 8, "{got:?}");
    }

    #[test]
    fn a_placement_inside_a_placement_lands_where_both_put_it() {
        let outer = Affine([2.0, 0.0, 0.0, 2.0, 10.0, 0.0]);
        let inner = Affine([0.0, 1.0, -1.0, 0.0, 5.0, 0.0]); // a quarter turn, moved 5 right
        let (x, y) = outer.then(&inner).apply(1.0, 0.0);
        // (1,0) turns to (0,1), moves to (5,1), then doubles and moves 10 right
        assert!((x - 20.0).abs() < 1e-9 && (y - 2.0).abs() < 1e-9, "{x},{y}");
    }
}


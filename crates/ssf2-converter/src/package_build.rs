//! a new SSF2 package, written whole: its code (compiled already), its pictures and sounds, and its
//! clips frame by frame, in the order a package has to have them (see `docs/SSF2_PACKAGE_FORMAT.md`):
//! the ActionScript 3 attributes first, then everything the links name, the code, the links (the
//! document linked to `Main`), and two frames, all in the game's container.

use crate::box_map::Affine;
use crate::media_write::{painting, picture_body, tag};
use crate::sound_extractor::Pcm;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

const SHOW_FRAME: u16 = 1;
const REMOVE_OBJECT2: u16 = 28;
const DEFINE_SPRITE: u16 = 39;
const FRAME_LABEL: u16 = 43;
const FILE_ATTRIBUTES: u16 = 69;
const SYMBOL_CLASS: u16 = 76;
const DO_ABC2: u16 = 82;
/// the file runs ActionScript 3
const AS3: u32 = 0x08;

/// what a placement shows
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// a picture, by its key, painted at its own size with its top-left at the placement's origin
    Picture(String),
    /// a clip, by its place in the list (one before this one)
    Clip(usize),
    /// a filled rectangle: left, top, right, bottom (px), and its colour as RGBA
    Rect([f64; 4], [u8; 4]),
}

/// one thing on a frame: at a depth, what it shows, where, under what name, how opaque
#[derive(Clone, Debug, PartialEq)]
pub struct Place { pub depth: u16, pub what: What, pub matrix: Affine, pub name: Option<String>, pub alpha: f64 }

/// a clip: the class it is linked to (none for one only placed), and each of its frames as all it
/// shows there, with a label where one starts
#[derive(Clone, Debug, Default)]
pub struct Clip { pub class: Option<String>, pub frames: Vec<Vec<Place>>, pub labels: BTreeMap<usize, String> }

/// what a package holds
#[derive(Default)]
pub struct Parts {
    /// the compiled code (one ABC block), whose `Main` is the package
    pub code: Vec<u8>,
    /// code blocks the package's own is built on, defined before it
    pub base: Vec<Vec<u8>>,
    pub pictures: BTreeMap<String, image::RgbaImage>,
    /// sounds, by the class each is linked to (the code declares it)
    pub sounds: BTreeMap<String, Pcm>,
    pub clips: Vec<Clip>,
    /// what the package's own timeline shows, from its second frame
    pub root: Vec<Place>,
    /// each picture painted on a shape, as some packages keep them, where a costume does not recolour it
    pub painted: bool,
}

fn cstr(out: &mut Vec<u8>, s: &str) { out.extend_from_slice(s.as_bytes()); out.push(0); }

fn matrix(m: &Affine) -> swf::Matrix {
    swf::Matrix {
        a: swf::Fixed16::from_f64(m[0]), b: swf::Fixed16::from_f64(m[1]), c: swf::Fixed16::from_f64(m[2]), d: swf::Fixed16::from_f64(m[3]),
        tx: swf::Twips::new((m[4] * 20.0).round() as i32), ty: swf::Twips::new((m[5] * 20.0).round() as i32),
    }
}

fn alpha_of(a: f64) -> swf::ColorTransform {
    swf::ColorTransform {
        r_multiply: swf::Fixed8::ONE, g_multiply: swf::Fixed8::ONE, b_multiply: swf::Fixed8::ONE, a_multiply: swf::Fixed8::from_f32(a.clamp(0.0, 1.0) as f32),
        r_add: 0, g_add: 0, b_add: 0, a_add: 0,
    }
}

/// a clip's frames as tags: each frame says only what changed from the one before
fn frames_of(clip: &Clip, ids: &dyn Fn(&What) -> Result<u16>, painted: bool, version: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut was: BTreeMap<u16, &Place> = BTreeMap::new();
    for (i, frame) in clip.frames.iter().enumerate() {
        if let Some(label) = clip.labels.get(&i) { let mut b = Vec::new(); cstr(&mut b, label); out.extend(tag(FRAME_LABEL, &b)); }
        let now: BTreeMap<u16, &Place> = frame.iter().map(|p| (p.depth, p)).collect();
        if now.len() != frame.len() { bail!("two things at one depth on frame {}", i + 1) }
        for (depth, p) in &was {
            if now.get(depth).is_none_or(|q| q.what != p.what || q.name != p.name) { out.extend(tag(REMOVE_OBJECT2, &depth.to_le_bytes())); }
        }
        for (depth, p) in &now {
            let same = was.get(depth).is_some_and(|q| q.what == p.what && q.name == p.name);
            if same && was[depth].matrix == p.matrix && was[depth].alpha == p.alpha { continue }
            let name = p.name.as_deref().map(swf::SwfStr::from_utf8_str);
            let po = swf::PlaceObject {
                version: 3,
                action: if same { swf::PlaceObjectAction::Modify } else { swf::PlaceObjectAction::Place(ids(&p.what)?) },
                depth: *depth, matrix: Some(matrix(&p.matrix)),
                // (an opacity set, or one set before and now back to whole)
                color_transform: (p.alpha < 1.0 || (same && was[depth].alpha < 1.0)).then(|| alpha_of(p.alpha)),
                // (the frame it came in on: going back to an earlier frame, the player keeps what is at
                // a depth unless this differs, so a clip replaced there would stay on screen)
                ratio: (!same).then_some(i as u16), name: if same { None } else { name }, clip_depth: None, class_name: None, filters: None, background_color: None,
                blend_mode: None, clip_actions: None,
                has_image: !painted && !same && matches!(p.what, What::Picture(_)), is_bitmap_cached: None, is_visible: None, amf_data: None,
            };
            swf::write::write_tag(&swf::Tag::PlaceObject(Box::new(po)), version, &mut out).map_err(|e| anyhow!("writing a placement: {e}"))?;
        }
        out.extend(tag(SHOW_FRAME, &[]));
        was = now;
    }
    Ok(out)
}

/// a rectangle filled with one colour, as a shape
fn rect(id: u16, [x0, y0, x1, y1]: [f64; 4], [r, g, b, a]: [u8; 4]) -> swf::Shape {
    use swf::{PointDelta, ShapeRecord, Twips};
    let (l, t, w, h) = (Twips::from_pixels(x0), Twips::from_pixels(y0), Twips::from_pixels(x1 - x0), Twips::from_pixels(y1 - y0));
    let bounds = swf::Rectangle { x_min: l, x_max: l + w, y_min: t, y_max: t + h };
    let edge = |dx, dy| ShapeRecord::StraightEdge { delta: PointDelta::new(dx, dy) };
    swf::Shape {
        version: 3, id, shape_bounds: bounds, edge_bounds: bounds, flags: swf::ShapeFlag::empty(),
        styles: swf::ShapeStyles { fill_styles: vec![swf::FillStyle::Color(swf::Color { r, g, b, a })], line_styles: Vec::new() },
        shape: vec![
            ShapeRecord::StyleChange(Box::new(swf::StyleChangeData { move_to: Some(swf::Point::new(l, t)), fill_style_0: None, fill_style_1: Some(1), line_style: None, new_styles: None })),
            edge(w, Twips::ZERO), edge(Twips::ZERO, h), edge(-w, Twips::ZERO), edge(Twips::ZERO, -h),
        ],
    }
}

/// a sound as Flash's ADPCM (a quarter of the size of plain samples, which a track minutes long
/// needs), at the nearest rate a package keeps, in at most two channels
fn adpcm_body(id: u16, pcm: &Pcm) -> Result<Vec<u8>> {
    const RATES: [u32; 4] = [5512, 11025, 22050, 44100];
    let channels = pcm.channels.max(1) as usize;
    let kept = channels.min(2);
    let frames = pcm.samples.len() / channels;
    let (code, rate) = RATES.iter().enumerate().min_by_key(|(_, r)| (**r as i64 - pcm.sample_rate as i64).abs()).map(|(i, r)| (i as u8, *r)).unwrap_or((3, 44100));
    let out_frames = if rate == pcm.sample_rate || pcm.sample_rate == 0 { frames } else { (frames as u64 * rate as u64 / pcm.sample_rate as u64) as usize };
    let mut samples = Vec::with_capacity(out_frames * kept);
    for f in 0..out_frames {
        // (stretched to the rate kept, each sample read between its two nearest)
        let at = if out_frames == frames { f as f64 } else { f as f64 * pcm.sample_rate as f64 / rate as f64 };
        let (i, k) = (at.floor() as usize, at.fract());
        for c in 0..kept {
            let s = |n: usize| pcm.samples.get(n.min(frames.saturating_sub(1)) * channels + c).copied().unwrap_or(0) as f64;
            samples.push((s(i) * (1.0 - k) + s(i + 1) * k).round() as i16);
        }
    }
    let mut out = id.to_le_bytes().to_vec();
    out.push((1 << 4) | (code << 2) | 0b10 | (kept == 2) as u8);
    out.extend_from_slice(&u32::try_from(out_frames).map_err(|_| anyhow!("a sound too long for a package"))?.to_le_bytes());
    out.extend(crate::sound_extractor::encode_adpcm(&samples, kept));
    Ok(out)
}

/// the package's SWF (`version` the SWF version, `rate` frames a second)
pub fn swf(parts: &Parts, version: u8, rate: f32) -> Result<Vec<u8>> {
    let mut body = tag(FILE_ATTRIBUTES, &AS3.to_le_bytes());
    let mut next = 1u16;
    let mut fresh = || -> Result<u16> { let id = next; next = next.checked_add(1).ok_or_else(|| anyhow!("more than a package can number"))?; Ok(id) };
    let shape_tag = |s: &swf::Shape| -> Result<Vec<u8>> {
        let mut o = Vec::new();
        swf::write::write_tag(&swf::Tag::DefineShape(Box::new(s.clone())), version, &mut o).map_err(|e| anyhow!("writing a shape: {e}"))?;
        Ok(o)
    };
    let mut pictures: BTreeMap<&str, u16> = BTreeMap::new();
    for (key, img) in &parts.pictures {
        let id = fresh()?;
        body.extend(tag(36, &picture_body(id, img)?));
        let id = if parts.painted { let shape = fresh()?; body.extend(shape_tag(&painting(shape, id, img.width(), img.height()))?); shape } else { id };
        pictures.insert(key, id);
    }
    let mut rects: Vec<(([u64; 4], [u8; 4]), u16)> = Vec::new();
    for p in parts.clips.iter().flat_map(|c| c.frames.iter().flatten()) {
        if let What::Rect(r, c) = &p.what {
            let key = (r.map(f64::to_bits), *c);
            if rects.iter().any(|(k, _)| *k == key) { continue }
            let id = fresh()?;
            body.extend(shape_tag(&rect(id, *r, *c))?);
            rects.push((key, id));
        }
    }
    let mut links: Vec<(u16, String)> = vec![(0, "Main".into())];
    let mut clip_ids: Vec<u16> = Vec::new();
    for (i, clip) in parts.clips.iter().enumerate() {
        let id = fresh()?;
        let ids = |w: &What| -> Result<u16> {
            match w {
                What::Picture(k) => pictures.get(k.as_str()).copied().ok_or_else(|| anyhow!("no picture {k}")),
                What::Clip(c) if *c < i => Ok(clip_ids[*c]),
                What::Clip(c) => bail!("clip {i} places clip {c}, which comes after it"),
                What::Rect(r, c) => rects.iter().find(|(k, _)| *k == (r.map(f64::to_bits), *c)).map(|(_, id)| *id).ok_or_else(|| anyhow!("no rectangle")),
            }
        };
        let mut inner = id.to_le_bytes().to_vec();
        inner.extend_from_slice(&u16::try_from(clip.frames.len().max(1)).map_err(|_| anyhow!("a clip too long"))?.to_le_bytes());
        inner.extend(frames_of(clip, &ids, parts.painted, version)?);
        if clip.frames.is_empty() { inner.extend(tag(SHOW_FRAME, &[])); }
        inner.extend_from_slice(&[0, 0]);
        body.extend(tag(DEFINE_SPRITE, &inner));
        clip_ids.push(id);
        if let Some(c) = &clip.class { links.push((id, c.clone())); }
    }
    for class in parts.sounds.keys() {
        let id = fresh()?;
        body.extend(tag(14, &adpcm_body(id, &parts.sounds[class])?));
        links.push((id, class.clone()));
    }
    for block in parts.base.iter().chain(std::iter::once(&parts.code)) {
        let mut abc = 1u32.to_le_bytes().to_vec();
        cstr(&mut abc, "");
        abc.extend_from_slice(block);
        body.extend(tag(DO_ABC2, &abc));
    }
    let mut sc = u16::try_from(links.len()).map_err(|_| anyhow!("too many links"))?.to_le_bytes().to_vec();
    for (id, class) in &links { sc.extend_from_slice(&id.to_le_bytes()); cstr(&mut sc, class); }
    body.extend(tag(SYMBOL_CLASS, &sc));
    body.extend(tag(SHOW_FRAME, &[]));
    let root = Clip { class: None, frames: vec![parts.root.clone()], labels: BTreeMap::new() };
    let ids = |w: &What| -> Result<u16> {
        match w {
            What::Clip(c) => clip_ids.get(*c).copied().ok_or_else(|| anyhow!("the package places clip {c}, which it does not have")),
            What::Picture(k) => pictures.get(k.as_str()).copied().ok_or_else(|| anyhow!("no picture {k}")),
            What::Rect(..) => bail!("the package's own timeline places a rectangle"),
        }
    };
    body.extend(frames_of(&root, &ids, parts.painted, version)?);
    body.extend_from_slice(&[0, 0]);
    let header = swf::Header {
        compression: swf::Compression::None, version,
        stage_size: swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(550.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(400.0) },
        frame_rate: swf::Fixed8::from_f32(rate), num_frames: 2,
    };
    let mut out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &body, &mut out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok(out)
}

/// a SWF in the game's container: zlib around its length, an empty index, and the SWF
pub fn container(swf: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut raw = Vec::with_capacity(swf.len() + 8);
    raw.extend_from_slice(&(swf.len() as u32).to_be_bytes());
    raw.extend_from_slice(&0u32.to_be_bytes());
    raw.extend_from_slice(swf);
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(&raw);
    z.finish().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_package_reads_back_with_its_clips_frames_and_links() {
        let mut parts = Parts::default();
        parts.pictures.insert("dot".into(), image::RgbaImage::from_pixel(4, 3, image::Rgba([255, 0, 0, 255])));
        let at = |x: f64| [1.0, 0.0, 0.0, 1.0, x, 0.0];
        parts.clips.push(Clip { class: None, frames: vec![vec![Place { depth: 1, what: What::Rect([0.0, 0.0, 10.0, 10.0], [0, 0, 0, 0]), matrix: at(0.0), name: None, alpha: 1.0 }]], labels: BTreeMap::new() });
        parts.clips.push(Clip {
            class: Some("pkg.Moving".into()),
            frames: vec![
                vec![Place { depth: 1, what: What::Picture("dot".into()), matrix: at(0.0), name: None, alpha: 1.0 }, Place { depth: 2, what: What::Clip(0), matrix: at(5.0), name: Some("attackBox".into()), alpha: 1.0 }],
                vec![Place { depth: 1, what: What::Picture("dot".into()), matrix: at(3.0), name: None, alpha: 0.5 }],
            ],
            labels: BTreeMap::from([(0, "start".into())]),
        });
        let swf = swf(&parts, 10, 30.0).unwrap();
        let data = crate::ssf::decompress(&container(&swf)).unwrap();
        let buf = swf::decompress_swf(&data[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        assert!(matches!(parsed.tags.first(), Some(swf::Tag::FileAttributes(_))));
        let sprites: Vec<&swf::Sprite> = parsed.tags.iter().filter_map(|t| match t { swf::Tag::DefineSprite(s) => Some(s), _ => None }).collect();
        assert_eq!(sprites.iter().map(|s| s.num_frames).collect::<Vec<_>>(), vec![1, 2]);
        // (its picture placed itself, which is what a costume recolours)
        assert!(sprites[1].tags.iter().any(|t| matches!(t, swf::Tag::PlaceObject(p) if p.has_image)));
        let named = sprites[1].tags.iter().any(|t| matches!(t, swf::Tag::PlaceObject(p) if p.name.map(|n| n.to_str_lossy(encoding_rs::WINDOWS_1252)).as_deref() == Some("attackBox")));
        assert!(named);
        assert!(sprites[1].tags.iter().any(|t| matches!(t, swf::Tag::RemoveObject(r) if r.depth == 2)));
        let links: Vec<String> = parsed.tags.iter().filter_map(|t| match t { swf::Tag::SymbolClass(l) => Some(l.iter().map(|x| x.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).into_owned()).collect::<Vec<_>>()), _ => None }).flatten().collect();
        assert_eq!(links, vec!["Main".to_string(), "pkg.Moving".into()]);
    }

    #[test]
    fn a_clip_put_in_anothers_place_says_the_frame_it_came_in_on() {
        let mut parts = Parts::default();
        let at = |x: f64| [1.0, 0.0, 0.0, 1.0, x, 0.0];
        let boxed = || vec![vec![Place { depth: 1, what: What::Rect([0.0, 0.0, 10.0, 10.0], [0, 0, 0, 0]), matrix: at(0.0), name: None, alpha: 1.0 }]];
        let shown = |c: usize, x: f64| vec![Place { depth: 3, what: What::Clip(c), matrix: at(x), name: Some("stance".into()), alpha: 1.0 }];
        for _ in 0..2 { parts.clips.push(Clip { class: None, frames: boxed(), labels: BTreeMap::new() }); }
        // (one clip, moved, then another in its place under the same name)
        parts.clips.push(Clip { class: Some("fighter".into()), frames: vec![shown(0, 0.0), shown(0, 4.0), shown(1, 4.0), shown(0, 4.0)], labels: BTreeMap::new() });
        let swf = swf(&parts, 10, 30.0).unwrap();
        let data = crate::ssf::decompress(&container(&swf)).unwrap();
        let buf = swf::decompress_swf(&data[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let fighter = parsed.tags.iter().filter_map(|t| match t { swf::Tag::DefineSprite(s) if s.num_frames == 4 => Some(s), _ => None }).next().unwrap();
        let ratios: Vec<Option<u16>> = fighter.tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => Some(p.ratio), _ => None }).collect();
        assert_eq!(ratios, [Some(0), None, Some(2), Some(3)]);
    }
}

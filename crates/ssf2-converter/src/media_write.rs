//! A package with some of its pictures and sounds swapped for new ones.
//!
//! a picture is put in place of the one with its character id, as a lossless picture with alpha,
//! so every shape that paints with it paints with the new one. a sound is put in place of the one
//! with its id the same way, kept as plain 16-bit samples. a new sound is added under a new id and
//! linked to the class it is played by (the class itself is the caller's to add, as code). a new
//! picture is added under a new id with a shape that paints it at its own size, its top-left corner
//! at the shape's origin, for a clip to place. every other tag of the package is kept byte for byte.

use crate::clip_write::next_id;
use as3c::tags::tag_ranges;
use crate::sound_extractor::Pcm;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

const DEFINE_BITS_LOSSLESS: u16 = 20;
const DEFINE_BITS: u16 = 6;
const DEFINE_BITS_JPEG2: u16 = 21;
const DEFINE_BITS_JPEG3: u16 = 35;
const DEFINE_BITS_JPEG4: u16 = 90;
const DEFINE_BITS_LOSSLESS2: u16 = 36;
const DEFINE_SOUND: u16 = 14;
const SYMBOL_CLASS: u16 = 76;
const DEFINE_SPRITE: u16 = 39;
const DEFINE_SHAPE: u16 = 2;
const DEFINE_SHAPE2: u16 = 22;
const DEFINE_SHAPE3: u16 = 32;
const DEFINE_SHAPE4: u16 = 83;
/// a lossless picture's pixels as 32-bit ARGB
const LOSSLESS_ARGB: u8 = 5;
/// a sound kept as plain samples, little-endian
const SOUND_PCM_LE: u8 = 3;
/// the sample rates a package can keep a sound at, by their code
const RATES: [u32; 4] = [5512, 11025, 22050, 44100];

/// what to put in a package
#[derive(Default)]
pub struct Media {
    /// pictures, by the id of the one each replaces
    pub pictures: BTreeMap<u16, image::RgbaImage>,
    /// sounds, by the id of the one each replaces
    pub sounds: BTreeMap<u16, Pcm>,
    /// new sounds, by the class they are linked to
    pub new_sounds: BTreeMap<String, Pcm>,
    /// new pictures, by what the caller calls them
    pub new_pictures: BTreeMap<String, image::RgbaImage>,
    /// shapes drawn again as pictures, by the shape's id: the picture, and where in the shape its
    /// top-left corner goes, in pixels
    pub repaint: BTreeMap<u16, (image::RgbaImage, (f64, f64))>,
}

/// the package's SWF with `media` in it, and the shape that paints each new picture
pub fn write(swf_bytes: &[u8], media: &Media) -> Result<(Vec<u8>, BTreeMap<String, u16>)> {
    let mut shapes = BTreeMap::new();
    if media.pictures.is_empty() && media.sounds.is_empty() && media.new_sounds.is_empty() && media.new_pictures.is_empty() && media.repaint.is_empty() { return Ok((swf_bytes.to_vec(), shapes)) }
    let buf = swf::decompress_swf(swf_bytes)?;
    let data = &buf.data;
    let ranges = tag_ranges(data)?;
    let mut next = next_id(data, &ranges)?;
    let mut fresh = || -> Result<u16> { let id = next; next = next.checked_add(1).ok_or_else(|| anyhow!("the package has no character id left"))?; Ok(id) };
    // (new pictures go before the first clip, so every clip can place them)
    let mut drawn = Vec::new();
    for (key, img) in &media.new_pictures {
        let (bitmap, shape) = (fresh()?, fresh()?);
        drawn.extend(tag(DEFINE_BITS_LOSSLESS2, &picture_body(bitmap, img)?));
        let mut out = Vec::new();
        swf::write::write_tag(&swf::Tag::DefineShape(Box::new(painting(shape, bitmap, img.width(), img.height()))), buf.header.version(), &mut out).map_err(|e| anyhow!("writing a shape: {e}"))?;
        drawn.extend(out);
        shapes.insert(key.clone(), shape);
    }
    let mut added = Vec::new();
    let mut links = Vec::new();
    for (class, pcm) in &media.new_sounds {
        let id = fresh()?;
        added.extend(tag(DEFINE_SOUND, &sound_body(id, pcm)?));
        links.push((id, class.clone()));
    }
    let mut out = Vec::with_capacity(data.len() + added.len() + 1024);
    let mut found = 0;
    let mut linked = false;
    for &(a, b) in &ranges {
        let head = u16::from_le_bytes([data[a], data[a + 1]]);
        let code = head >> 6;
        if code == DEFINE_SPRITE && !drawn.is_empty() { out.extend(std::mem::take(&mut drawn)); }
        let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
        let id = data.get(body..body + 2).map(|i| u16::from_le_bytes([i[0], i[1]]));
        match (code, id) {
            (DEFINE_BITS_LOSSLESS | DEFINE_BITS_LOSSLESS2 | DEFINE_BITS | DEFINE_BITS_JPEG2 | DEFINE_BITS_JPEG3 | DEFINE_BITS_JPEG4, Some(id)) if media.pictures.contains_key(&id) => {
                out.extend(tag(DEFINE_BITS_LOSSLESS2, &picture_body(id, &media.pictures[&id])?));
                found += 1;
            }
            // (a shape drawn again: its picture just before it, under a new id, and the shape, under its own, painting it)
            (DEFINE_SHAPE | DEFINE_SHAPE2 | DEFINE_SHAPE3 | DEFINE_SHAPE4, Some(id)) if media.repaint.contains_key(&id) => {
                let (img, origin) = &media.repaint[&id];
                let bitmap = fresh()?;
                out.extend(tag(DEFINE_BITS_LOSSLESS2, &picture_body(bitmap, img)?));
                swf::write::write_tag(&swf::Tag::DefineShape(Box::new(painting_at(id, bitmap, img.width(), img.height(), *origin))), buf.header.version(), &mut out).map_err(|e| anyhow!("writing a shape: {e}"))?;
                found += 1;
            }
            (DEFINE_SOUND, Some(id)) if media.sounds.contains_key(&id) => {
                out.extend(tag(DEFINE_SOUND, &sound_body(id, &media.sounds[&id])?));
                found += 1;
            }
            (SYMBOL_CLASS, _) if !linked && !links.is_empty() => {
                // (the new sounds go just before the links, which then name them too)
                out.extend_from_slice(&added);
                let mut body_bytes = data[body..b].to_vec();
                let count = u16::from_le_bytes([body_bytes[0], body_bytes[1]]) as usize + links.len();
                body_bytes[..2].copy_from_slice(&u16::try_from(count).map_err(|_| anyhow!("too many linked classes"))?.to_le_bytes());
                for (id, class) in &links {
                    body_bytes.extend_from_slice(&id.to_le_bytes());
                    body_bytes.extend_from_slice(class.as_bytes());
                    body_bytes.push(0);
                }
                out.extend(tag(SYMBOL_CLASS, &body_bytes));
                linked = true;
            }
            _ => out.extend_from_slice(&data[a..b]),
        }
    }
    let wanted = media.pictures.len() + media.sounds.len() + media.repaint.len();
    if found != wanted { bail!("the package holds {found} of the {wanted} pictures, shapes and sounds to replace") }
    if !links.is_empty() && !linked { bail!("the package links no classes, so a new sound has nothing to be played by") }
    if !drawn.is_empty() { bail!("the package has no clip to place a new picture on") }
    out.extend_from_slice(&[0, 0]);         // (End)
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, shapes))
}

/// a shape painting picture `bitmap` (`w` by `h`) at its own size, its top-left at the origin
pub(crate) fn painting(id: u16, bitmap: u16, w: u32, h: u32) -> swf::Shape { painting_at(id, bitmap, w, h, (0.0, 0.0)) }

/// a shape painting picture `bitmap` (`w` by `h`) at its own size, its top-left at `at` (pixels)
fn painting_at(id: u16, bitmap: u16, w: u32, h: u32, at: (f64, f64)) -> swf::Shape {
    use swf::{PointDelta, ShapeRecord, Twips};
    let (tw, th) = (Twips::from_pixels(w as f64), Twips::from_pixels(h as f64));
    let (x0, y0) = (Twips::from_pixels(at.0), Twips::from_pixels(at.1));
    let bounds = swf::Rectangle { x_min: x0, x_max: x0 + tw, y_min: y0, y_max: y0 + th };
    let edge = |dx, dy| ShapeRecord::StraightEdge { delta: PointDelta::new(dx, dy) };
    let mut fill = swf::Matrix::scale(swf::Fixed16::from_f64(20.0), swf::Fixed16::from_f64(20.0));
    fill.tx = x0;
    fill.ty = y0;
    swf::Shape {
        version: 1, id, shape_bounds: bounds, edge_bounds: bounds, flags: swf::ShapeFlag::empty(),
        styles: swf::ShapeStyles {
            // (a picture's pixel is 20 of the shape's units)
            fill_styles: vec![swf::FillStyle::Bitmap { id: bitmap, matrix: fill, is_smoothed: false, is_repeating: false }],
            line_styles: Vec::new(),
        },
        shape: vec![
            ShapeRecord::StyleChange(Box::new(swf::StyleChangeData { move_to: Some(swf::Point::new(x0, y0)), fill_style_0: None, fill_style_1: Some(1), line_style: None, new_styles: None })),
            edge(tw, Twips::ZERO), edge(Twips::ZERO, th), edge(-tw, Twips::ZERO), edge(Twips::ZERO, -th),
        ],
    }
}

/// a tag, long-form header and all
pub(crate) fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.extend_from_slice(&((code << 6) | 0x3f).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// a lossless picture with alpha: its pixels premultiplied, as the format keeps them
pub(crate) fn picture_body(id: u16, img: &image::RgbaImage) -> Result<Vec<u8>> {
    use std::io::Write;
    let (w, h) = (u16::try_from(img.width()), u16::try_from(img.height()));
    let (Ok(w), Ok(h)) = (w, h) else { bail!("a picture of {}x{} is larger than a package holds", img.width(), img.height()) };
    let mut argb = Vec::with_capacity(img.as_raw().len());
    for p in img.pixels() {
        let [r, g, b, a] = p.0;
        let pre = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        argb.extend_from_slice(&[a, pre(r), pre(g), pre(b)]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&argb)?;
    let mut out = Vec::new();
    out.extend_from_slice(&id.to_le_bytes());
    out.push(LOSSLESS_ARGB);
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend(z.finish()?);
    Ok(out)
}

/// a sound as plain 16-bit samples, at the nearest rate a package keeps (stretched to it if it is
/// at another), mono or stereo (a sound of more channels keeps its first two)
pub(crate) fn sound_body(id: u16, pcm: &Pcm) -> Result<Vec<u8>> {
    let channels = pcm.channels.max(1) as usize;
    let kept = channels.min(2);
    let frames = pcm.samples.len() / channels;
    let (code, rate) = RATES.iter().enumerate().min_by_key(|(_, r)| (**r as i64 - pcm.sample_rate as i64).abs()).map(|(i, r)| (i as u8, *r)).unwrap_or((3, 44100));
    let out_frames = if rate == pcm.sample_rate || pcm.sample_rate == 0 { frames } else { (frames as u64 * rate as u64 / pcm.sample_rate as u64) as usize };
    let mut out = Vec::with_capacity(7 + out_frames * kept * 2);
    out.extend_from_slice(&id.to_le_bytes());
    out.push((SOUND_PCM_LE << 4) | (code << 2) | 0b10 | (kept == 2) as u8);
    out.extend_from_slice(&u32::try_from(out_frames).map_err(|_| anyhow!("a sound too long for a package"))?.to_le_bytes());
    let at = |f: usize, c: usize| pcm.samples.get(f.min(frames.saturating_sub(1)) * channels + c).copied().unwrap_or(0) as f64;
    for f in 0..out_frames {
        // (each new sample a mix of the two old ones it falls between)
        let x = if out_frames == frames { f as f64 } else { f as f64 * pcm.sample_rate as f64 / rate as f64 };
        let (i, t) = (x.floor() as usize, x.fract());
        for c in 0..kept {
            let s = at(i, c) * (1.0 - t) + at(i + 1, c) * t;
            out.extend_from_slice(&(s.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16).to_le_bytes());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package() -> Vec<u8> {
        let png = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut tags = Vec::new();
        tags.extend(tag(DEFINE_BITS_LOSSLESS2, &picture_body(1, &png).unwrap()));
        tags.extend(tag(DEFINE_SOUND, &sound_body(2, &Pcm { sample_rate: 22050, channels: 1, samples: vec![1, 2, 3] }).unwrap()));
        tags.extend(crate::clip_write::sprite_tag(3, 1, &[0x40, 0x00]));
        let mut links = vec![1, 0];
        links.extend_from_slice(&2u16.to_le_bytes());
        links.extend_from_slice(b"old_sfx\0");
        tags.extend(tag(SYMBOL_CLASS, &links));
        tags.extend_from_slice(&[0, 0]);
        let header = swf::Header { compression: swf::Compression::None, version: 10, stage_size: Default::default(), frame_rate: swf::Fixed8::ONE, num_frames: 1 };
        let mut out = Vec::new();
        swf::write::write_swf_raw_tags(&header, &tags, &mut out).unwrap();
        out
    }

    #[test]
    fn a_picture_and_a_sound_are_swapped_and_a_new_sound_is_linked() {
        let mut media = Media::default();
        media.pictures.insert(1, image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 100, 50, 128])));
        media.sounds.insert(2, Pcm { sample_rate: 44100, channels: 2, samples: vec![5, 6, 7, 8] });
        media.new_sounds.insert("new_sfx".into(), Pcm { sample_rate: 48000, channels: 1, samples: vec![0; 480] });
        media.new_pictures.insert("mine".into(), image::RgbaImage::from_pixel(3, 4, image::Rgba([1, 2, 3, 255])));
        let (out, shapes) = write(&package(), &media).unwrap();
        let buf = swf::decompress_swf(&out[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let sounds = crate::sound_extractor::parse_sounds(&parsed);
        let by_name: BTreeMap<_, _> = sounds.iter().map(|s| (s.name.as_str(), s)).collect();
        assert_eq!(by_name["old_sfx"].sample_rate, 44100);
        assert_eq!(by_name["old_sfx"].sample_count, 2);
        assert_eq!(crate::sound_extractor::decode(by_name["old_sfx"]).unwrap().samples, vec![5, 6, 7, 8]);
        // (48000 is not a rate a package keeps: 44100 is the nearest)
        assert_eq!(by_name["new_sfx"].sample_rate, 44100);
        assert_eq!(by_name["new_sfx"].sample_count, 441);
        let picture = parsed.tags.iter().find_map(|t| match t { swf::Tag::DefineBitsLossless(b) => Some(b), _ => None }).unwrap();
        assert_eq!((picture.id, picture.width, picture.height), (1, 2, 2));
        // (the new picture, and a shape painting it at its own size)
        let shape = parsed.tags.iter().find_map(|t| match t { swf::Tag::DefineShape(s) => Some(s), _ => None }).unwrap();
        assert_eq!(Some(&shape.id), shapes.get("mine"));
        assert_eq!(shape.shape_bounds.x_max.to_pixels(), 3.0);
    }

    #[test]
    fn a_shape_is_drawn_again_as_its_edited_picture_under_its_own_id() {
        // (a package with one vector shape, id 7, placed by a clip)
        let vector = swf::Shape { version: 1, id: 7, shape_bounds: swf::Rectangle { x_min: swf::Twips::from_pixels(-5.0), x_max: swf::Twips::from_pixels(5.0), y_min: swf::Twips::from_pixels(-2.0), y_max: swf::Twips::from_pixels(2.0) },
            edge_bounds: Default::default(), flags: swf::ShapeFlag::empty(), styles: swf::ShapeStyles { fill_styles: Vec::new(), line_styles: Vec::new() }, shape: Vec::new() };
        let mut tags = Vec::new();
        swf::write::write_tag(&swf::Tag::DefineShape(Box::new(vector)), 10, &mut tags).unwrap();
        tags.extend(crate::clip_write::sprite_tag(8, 1, &[0x40, 0x00]));
        tags.extend_from_slice(&[0, 0]);
        let header = swf::Header { compression: swf::Compression::None, version: 10, stage_size: Default::default(), frame_rate: swf::Fixed8::ONE, num_frames: 1 };
        let mut package = Vec::new();
        swf::write::write_swf_raw_tags(&header, &tags, &mut package).unwrap();
        let mut media = Media::default();
        media.repaint.insert(7, (image::RgbaImage::from_pixel(10, 4, image::Rgba([0, 255, 0, 255])), (-5.0, -2.0)));
        let (out, _) = write(&package, &media).unwrap();
        let buf = swf::decompress_swf(&out[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let picture = parsed.tags.iter().find_map(|t| match t { swf::Tag::DefineBitsLossless(b) => Some(b), _ => None }).unwrap();
        assert_eq!((picture.width, picture.height), (10, 4));
        let shapes: Vec<_> = parsed.tags.iter().filter_map(|t| match t { swf::Tag::DefineShape(s) => Some(s), _ => None }).collect();
        assert_eq!(shapes.len(), 1, "the shape is replaced, not added to");
        let shape = shapes[0];
        assert_eq!(shape.id, 7);
        assert_eq!((shape.shape_bounds.x_min.to_pixels(), shape.shape_bounds.y_min.to_pixels(), shape.shape_bounds.x_max.to_pixels()), (-5.0, -2.0, 5.0));
        let swf::FillStyle::Bitmap { id, matrix, .. } = &shape.styles.fill_styles[0] else { panic!("painted with its picture") };
        assert_eq!((*id, matrix.tx.to_pixels(), matrix.ty.to_pixels()), (picture.id, -5.0, -2.0));
        // (the picture is defined before the shape that paints it)
        let at = |want: u16| parsed.tags.iter().position(|t| matches!(t, swf::Tag::DefineBitsLossless(b) if b.id == want) || matches!(t, swf::Tag::DefineShape(s) if s.id == want)).unwrap();
        assert!(at(picture.id) < at(7));
    }
}

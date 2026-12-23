//! A frame's display list, flattened.
//!
//! A source frame places any number of pieces at their depths, and the image pass gives each its
//! own picture and placement. A move drawn with many effect pieces (zelda's neutral special) then
//! comes out as dozens of layers whose pieces change places from frame to frame. Here the pieces
//! are sorted by what they are in the source's library:
//!
//! - a piece of the fighter's own drawing (a picture the library links to a class) keeps its own
//!   picture and placement, on a layer of its own.
//! - every run of the other pieces (effect art) between two pieces of the fighter is drawn into one
//!   picture, in depth order, through each piece's own placement. a run of one keeps its own
//!   picture and placement, so it can still hold and tween. a run that covers more than a picture
//!   can hold is drawn as several, each its own layer, its pieces still in their order.
//!
//! The layers are then the runs and the fighter's pieces in depth order: the effects behind the
//! fighter, the fighter, and the effects in front of it.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::image_extractor::{AnimFrameImages, ExtractedImage, FrameImageEntry, ImageLocalMatrix, ImageSrc, Masking, ShapeToBitmapMap};

/// How finely a flattened picture is drawn, in its pixels per the source's: the source's own
/// (drawn finer, the pictures came out a third bigger for no gain at the size the game shows them).
const RES: f64 = 1.0;

/// The same where pixel art placed at several sizes, or turned, is in the picture: its pixels keep
/// their edges at this, and are uneven at the source's own.
const FINE: f64 = 2.0;

/// The widest and the tallest (in the world) a picture is drawn that finely: past it the picture
/// costs more than it shows.
const FINE_TO: f64 = 320.0;

/// The widest and the tallest a flattened picture is, in its pixels.
const LIMIT: f64 = 4096.0;

/// A box of the world: its left, top, right and bottom.
type Reach = [f64; 4];

/// A source picture decoded, and the box of its own pixels it covers (all of it when it covers none).
type Decoded = (image::RgbaImage, [u32; 4]);

/// One layer's worth of a unit: its pieces, and the picture they are drawn into (the run's key and
/// the whole pixel it is keyed from). with no picture, its first piece stays as it is placed.
struct Part { run: Vec<usize>, picture: Option<(String, f64, f64)> }

/// A picture to draw: its key, the pieces drawn into it, the box of the world it is drawn over,
/// how many of its pixels a pixel of the world takes, and the whole pixel it is keyed from.
/// `grid`: the run's pixel art is all placed at one size, which the picture is drawn at, a pixel of
/// the art to one of its own.
struct Run { key: String, pieces: Vec<FrameImageEntry>, at: Reach, res: f64, grid: bool, ox: f64, oy: f64 }

/// What a piece's picture is and how it sits in the piece's own coordinates.
pub struct Art<'a> {
    pub shape_to_bitmap: &'a ShapeToBitmapMap,
    pub shape_pivot: &'a BTreeMap<u16, (f64, f64)>,
    pub shape_fill_scale: &'a BTreeMap<u16, crate::image_extractor::FillLinear>,
    /// every clip the source defines (a picture made later goes by its clip's id)
    pub clips: &'a std::collections::BTreeSet<u16>,
}

impl Art<'_> {
    fn bitmap_of(&self, e: &FrameImageEntry) -> u16 {
        self.shape_to_bitmap.get(&e.shape_id).copied().unwrap_or(e.shape_id)
    }

    /// the piece's picture pixel (u, v) in the world: `world = A·(u, v) + o`
    fn transform(&self, e: &FrameImageEntry) -> [f64; 6] {
        crate::image_extractor::compose_fill(
            [e.world_a, e.world_b, e.world_c, e.world_d, e.world_tx, e.world_ty],
            self.shape_pivot.get(&e.shape_id).copied(), self.shape_fill_scale.get(&e.shape_id).copied())
    }
}

/// An IMAGE symbol's placement: x, y, scale x and y, turn, opacity, and its pivot x and y.
pub type Pose = [f64; 8];

/// where a tween puts a picture's corner part of the way (`t`) from one pose to the next: it turns
/// about its pivot by the eased turn, and the pivot moves in a straight line between where it is
/// on the two poses. the packer expands a tween by the same steps (`fra_pack::tweened_position`),
/// as the editor previews it; worked in y-up space, angles counter-clockwise
pub fn tweened_corner(a: &Pose, b: &Pose, t: f64) -> (f64, f64) {
    let lerp = |p: f64, q: f64| p + (q - p) * t;
    let pivot_at = |o: (f64, f64), p: (f64, f64), deg: f64| -> (f64, f64) {
        if deg % 360.0 == 0.0 { return (o.0 + p.0, o.1 + p.1) }
        let len = (p.0 * p.0 + p.1 * p.1).sqrt();
        let ang = p.1.atan2(p.0) + deg.to_radians();
        (o.0 + len * ang.cos(), o.1 + len * ang.sin())
    };
    let (sx, sy, rot) = (lerp(a[2], b[2]), lerp(a[3], b[3]), lerp(a[4], b[4]));
    let pivot = (lerp(a[6] * sx, b[6] * sx), -lerp(a[7] * sy, b[7] * sy));
    let origin = (a[0], -a[1]);
    let moved = if a[4] == rot { origin } else {
        let abs = pivot_at(origin, pivot, -a[4]);
        let len = (pivot.0 * pivot.0 + pivot.1 * pivot.1).sqrt();
        let back = pivot.1.atan2(pivot.0) - std::f64::consts::PI - rot.to_radians();
        (abs.0 + len * back.cos(), abs.1 + len * back.sin())
    };
    let own = |p: &Pose| { let q = pivot_at((p[0], -p[1]), (p[6] * p[2], -p[7] * p[3]), -p[4]); (q.0, -q.1) };
    let (p1, p2) = (own(a), own(b));
    (moved.0 + lerp(p1.0, p2.0) - p1.0, -moved.1 + lerp(p1.1, p2.1) - p1.1)
}

/// whether `mid` is where a linear tween from `a` to `b` puts it at `t` (to the placements' own
/// rounding)
pub fn on_line(a: &Pose, b: &Pose, mid: &Pose, t: f64) -> bool {
    const TOL: [f64; 8] = [0.06, 0.06, 0.006, 0.006, 0.2, 0.02, 0.01, 0.01];
    if !(2..8).all(|i| (a[i] + (b[i] - a[i]) * t - mid[i]).abs() <= TOL[i]) { return false }
    let (x, y) = tweened_corner(a, b, t);
    (x - mid[0]).abs() <= TOL[0] && (y - mid[1]).abs() <= TOL[1]
}

/// the same poses with the pivot at the picture's corner: a tween then moves the corner in a
/// straight line (a scale about the registration point fits this way, a turn about it the other)
pub fn at_corner(p: &[Pose]) -> Vec<Pose> { p.iter().map(|q| { let mut q = *q; q[6] = 0.0; q[7] = 0.0; q }).collect() }

/// how many keyframes the poses take as they are (their own pivots)
pub fn keyframes_at(p: &[Pose]) -> usize {
    let n = p.len();
    let (mut i, mut k) = (0usize, 0usize);
    while i < n {
        k += 1;
        if i == n - 1 { break }
        // a hold: the same placement on and on
        let mut j = i;
        while j + 1 < n && on_line(&p[i], &p[i], &p[j + 1], 0.0) { j += 1; }
        if j > i { i = j + 1; continue }
        // a tween: the furthest keyframe every frame on the way lies on the line to
        let mut best = i + 1;
        for end in (i + 2)..n {
            let span = (end - i) as f64;
            if ((i + 1)..end).all(|m| on_line(&p[i], &p[end], &p[m], (m - i) as f64 / span)) { best = end } else { break }
        }
        i = best;
    }
    k
}

fn blank(depth: u16) -> FrameImageEntry {
    FrameImageEntry {
        depth, shape_id: u16::MAX, symbol_name: String::new(), alpha: 1.0,
        local_matrix: ImageLocalMatrix::from_abcd(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        world_tx: 0.0, world_ty: 0.0, world_sx: 1.0, world_sy: 1.0, world_rotation: 0.0,
        world_a: 1.0, world_b: 0.0, world_c: 0.0, world_d: 1.0, anim_origin_x: 0.0, anim_origin_y: 0.0,
        look: Default::default(),
        clips: None,
        at: depth,
        under: Vec::new(),
        parts: None, baked: None,
        nest: Vec::new(),
        src: None,
        drawn: crate::image_extractor::Drawn::Placed,
    }
}

fn is_blank(e: &FrameImageEntry) -> bool { e.shape_id == u16::MAX && e.symbol_name.is_empty() }

/// a stable hash: a flattened picture's name (the same run, the same name, every build), and its pixels
fn fnv(s: &[u8]) -> u64 {
    s.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

/// The ids a picture made by the converter can take, in the order they are handed out: the ones
/// nothing of the source's has. first the ids above every picture's, upwards (from 60000 at the
/// lowest, well clear of the source's own), then the ones below that, downwards. never the last
/// id, which marks an empty place
pub fn free_ids(anim_images: &BTreeMap<String, AnimFrameImages>, images: &BTreeMap<u16, ExtractedImage>, art: &Art) -> impl Iterator<Item = u16> {
    let in_use: std::collections::BTreeSet<u16> = images.keys().copied()
        .chain(art.shape_to_bitmap.iter().flat_map(|(s, b)| [*s, *b]))
        .chain(art.shape_pivot.keys().copied())
        .chain(art.shape_fill_scale.keys().copied())
        .chain(art.clips.iter().copied())
        .chain(anim_images.values().flat_map(|a| a.frames.values().flatten()).flat_map(|e| std::iter::once(e).chain(e.under.iter().flatten()))
            .flat_map(|e| [e.shape_id, e.shape()].into_iter().chain(e.src.iter().flat_map(|s| [s.clip, s.shape])).chain(e.nest.iter().map(|l| l.clip))))
        .collect();
    let above = images.keys().copied().filter(|k| *k != u16::MAX).max().unwrap_or(0).max(59_999) + 1;
    (above..u16::MAX).chain((0..above).rev()).filter(move |id| !in_use.contains(id))
}

/// Flattens every animation's frames; returns how many pictures it drew.
pub fn flatten(
    anim_images: &mut BTreeMap<String, AnimFrameImages>,
    images: &mut BTreeMap<u16, ExtractedImage>,
    art: &Art,
    char_dir: &Path,
    char_name: &str,
) -> anyhow::Result<usize> {
    let sprites = char_dir.join("library/sprites");
    std::fs::create_dir_all(&sprites)?;
    let mut free_ids = free_ids(anim_images, images, art);
    // (a picture's name is a hash of what its run is. a run whose name is taken already, by a
    // picture of the source's or by another run, is hashed again, so no two pictures are one file)
    let mut names: std::collections::HashSet<String> = images.values().map(|i| i.symbol_name.clone()).collect();
    let mut count = 0usize;
    let styled = anim_images.values().flat_map(|a| a.frames.values().flatten()).filter(|e| !e.look.is_plain()).count();
    if styled > 0 { log::info!("{styled} placement(s) drawn with their colour, blend or filters"); }

    // each animation's frames as their units (runs of pieces drawn together, and pieces kept as they are)
    let mut plans: Vec<BTreeMap<u16, Vec<(Masking, Vec<usize>)>>> = Vec::new();
    for anim in anim_images.values_mut() {
        if anim.frames.is_empty() { plans.push(BTreeMap::new()); continue }
        // the fighter's own drawing (a picture the source links to a class) is never drawn together
        // with anything: it is its own unit on every frame, and splits the art in front of it from
        // the art behind
        // (a piece drawn through a mask is drawn into a picture with it, as Fraymakers has no masks)
        let own = |e: &FrameImageEntry| e.under.is_empty() && images.get(&art.bitmap_of(e)).is_some_and(|i| i.linked);
        // masks. in a project kept in SSF2 a mask stays a layer of its own, over the layers it
        // masks, as the package draws it: one of the animation's own clip masks the depths after
        // it there, one inside a clip the animation places masks the depths after it in that clip,
        // in the same placement. in any other project a mask is drawn into each piece it covers
        let live = crate::kept::on();
        let masked_by = |m: &FrameImageEntry, e: &FrameImageEntry| match m.masks_at() {
            Some((0, to)) => m.at < e.at && e.at <= to,
            Some((k, to)) => e.at == m.at && e.nest.len() >= k && e.nest[..k - 1] == m.nest[..k - 1]
                && e.nest[k - 1].clip == m.nest[k - 1].clip && m.nest[k - 1].depth < e.nest[k - 1].depth && e.nest[k - 1].depth <= to,
            None => false,
        };
        let mut through: BTreeMap<u16, Vec<bool>> = BTreeMap::new();
        for (f, entries) in anim.frames.iter_mut() {
            let masks: Vec<FrameImageEntry> = entries.iter().filter(|e| e.masks_at().is_some()).cloned().collect();
            let mut by = vec![false; entries.len()];
            for (i, e) in entries.iter_mut().enumerate() {
                if e.masks_at().is_some() { continue }
                // (every mask over it cuts it, a mask placed inside another's depths as well; the
                // pieces of one mask are the ones placed at its depth)
                let mut over: Vec<Vec<FrameImageEntry>> = Vec::new();
                for m in masks.iter().filter(|m| masked_by(m, e)) {
                    match over.iter_mut().find(|mask| mask[0].at == m.at) { Some(mask) => mask.push(m.clone()), None => over.push(vec![m.clone()]) }
                }
                if over.is_empty() { continue }
                // (the animation's own mask is over any mask inside a clip it places)
                if live { by[i] = true } else { e.under.splice(0..0, over); }
            }
            if !live { entries.retain(|e| e.clips.is_none()); by.truncate(entries.len()); }
            through.insert(*f, by);
        }
        // a frame whose every piece of the fighter is placed under one colour transform, and nothing
        // else a picture cannot say, shows it on the whole fighter: the transform comes off the
        // pieces and is kept as the frame's, so the fighter's own pictures keep the colours a
        // costume maps (baked in, they are colours no costume knows). an effect over it is under it too
        for (f, entries) in anim.frames.iter_mut() {
            let shown: Vec<&FrameImageEntry> = entries.iter().filter(|e| !is_blank(e) && e.masks_at().is_none()).collect();
            let Some(t) = shown.iter().find(|e| own(e)).and_then(|e| e.look.tint) else { continue };
            if !shown.iter().filter(|e| own(e)).all(|e| e.look.tint == Some(t) && e.look.blend.is_none() && e.look.filters.is_empty()) { continue }
            for e in entries.iter_mut().filter(|e| e.look.tint == Some(t)) { e.look.tint = None; }
            anim.tints.insert(*f, t);
        }
        // each frame as its units, bottom to top: a run of effect art, a piece of the fighter, the
        // next run and so on (an empty run where two pieces of the fighter meet). the layers are the
        // units' places, so the art behind the fighter, the fighter and the art in front of it each
        // keep a layer of their own
        // a mask is a unit of its own too, and what it masks a run apart from what it does not
        let mut list: BTreeMap<u16, Vec<(Masking, Vec<usize>)>> = BTreeMap::new();
        for (f, entries) in &anim.frames {
            let by = &through[f];
            let mut units: Vec<(Masking, Vec<usize>)> = vec![(Masking::None, Vec::new())];
            for (i, e) in entries.iter().enumerate() {
                if is_blank(e) { continue }
                let role = if e.masks_at().is_some() { Masking::Mask } else if by[i] { Masking::Masked } else { Masking::None };
                if own(e) || role == Masking::Mask {
                    units.push((role, vec![i]));
                    units.push((Masking::None, Vec::new()));
                } else {
                    let last = units.last_mut().unwrap();
                    if last.1.is_empty() { *last = (role, vec![i]) }
                    else if last.0 == role { last.1.push(i) }
                    else { units.push((role, vec![i])) }
                }
            }
            list.insert(*f, units);
        }
        plans.push(list);
    }

    // the pictures the runs are drawn from, each decoded once and measured
    let to_draw = |entries: &[FrameImageEntry], run: &[usize]| !run.is_empty()
        && !(run.len() == 1 && entries[run[0]].look.is_plain() && entries[run[0]].under.is_empty());
    let wanted: std::collections::BTreeSet<u16> = anim_images.values().zip(&plans)
        .flat_map(|(anim, list)| list.iter().flat_map(|(f, units)| {
            let entries = &anim.frames[f];
            units.iter().filter(|(_, run)| to_draw(entries, run)).flat_map(|(_, run)| run.iter().map(|i| &entries[*i]))
        }))
        .filter(|e| !unseen(e)).flat_map(|e| std::iter::once(e).chain(e.under.iter().flatten())).map(|e| art.bitmap_of(e)).collect();
    // the box of a picture's own pixels it covers (all of it when it covers none)
    let cover_of = |p: &image::RgbaImage| -> [u32; 4] {
        let (w, h) = p.dimensions();
        let c = p.enumerate_pixels().filter(|(.., px)| px[3] != 0)
            .fold([w, h, 0, 0], |c, (x, y, _)| [c[0].min(x), c[1].min(y), c[2].max(x + 1), c[3].max(y + 1)]);
        if c[2] == 0 { [0, 0, w, h] } else { c }
    };
    let decoded: HashMap<u16, Option<Decoded>> = {
        use rayon::prelude::*;
        wanted.into_par_iter().map(|b| {
            let rgba = images.get(&b).and_then(|img| image::open(char_dir.join(&img.png_path)).ok()).map(|i| i.to_rgba8());
            (b, rgba.map(|p| { let c = cover_of(&p); (p, c) }))
        }).collect()
    };

    let join = |a: (Reach, Reach), b: (Reach, Reach)| -> (Reach, Reach) {
        let j = |a: Reach, b: Reach| -> Reach { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] };
        (j(a.0, b.0), j(a.1, b.1))
    };
    // whether a picture drawn over a box, `res` of its pixels to the world's, is within what a
    // picture can hold
    let fits_at = |b: &Reach, res: f64| ((b[2] - b[0].floor()) * res).ceil() <= LIMIT && ((b[3] - b[1].floor()) * res).ceil() <= LIMIT;
    let fits = |b: &Reach| fits_at(b, RES);
    // where a picture's box (in its own pixels) lands in the world, placed by `m`
    let lands = |m: &[f64; 6], b: [f64; 4]| -> Reach {
        [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])].iter()
            .map(|(u, v)| (m[0] * u + m[2] * v + m[4], m[1] * u + m[3] * v + m[5]))
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, (x, y)| [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)])
    };
    // the part of a picture that can leave a pixel: what it covers and two pixels around that (as
    // far as the drawing's smoothing carries a pixel), no further than the picture
    let reach_of = |c: [u32; 4], w: u32, h: u32| -> [f64; 4] {
        [c[0].saturating_sub(2) as f64, c[1].saturating_sub(2) as f64, (c[2] + 2).min(w) as f64, (c[3] + 2).min(h) as f64]
    };
    let shows = |e: &FrameImageEntry| -> Option<[f64; 4]> {
        let bmp = art.bitmap_of(e);
        images.get(&bmp)?;
        let (pic, c) = decoded.get(&bmp)?.as_ref()?;
        Some(reach_of(*c, pic.width(), pic.height()))
    };
    // how far a filter chain grows a picture at a scale (the same whatever is in the picture, so
    // it is read off a picture of one pixel)
    let mut grown: HashMap<String, (f64, f64)> = HashMap::new();
    // a filtered picture measured: how far its corner moved, and the part of it that can leave a
    // pixel. filtering a picture to measure it costs as much as drawing it, so it is done only
    // for a run that is too big by the quick measure (`tight`)
    let mut lit: HashMap<String, (f64, f64, [f64; 4])> = HashMap::new();
    // the boxes of the world a piece is drawn in (none: it draws nothing): the one its whole
    // picture reaches, and inside that the one it can leave a pixel in, since a picture that is
    // mostly empty reaches far and covers little
    let mut spot = |e: &FrameImageEntry, tight: bool| -> Option<(Reach, Reach)> {
        if unseen(e) { return None }
        let own = shows(e)?;
        let pic = &decoded[&art.bitmap_of(e)].as_ref()?.0;
        let (w, h) = pic.dimensions();
        let mut m = art.transform(e);
        let (mut whole, mut covered) = if e.look.filters.is_empty() { (lands(&m, [0.0, 0.0, w as f64, h as f64]), lands(&m, own)) } else {
            let (sx, sy) = ((m[0] * m[0] + m[1] * m[1]).sqrt(), (m[2] * m[2] + m[3] * m[3]).sqrt());
            let chain = format!("{:?}|{:x}|{:x}", e.look.filters, sx.to_bits(), sy.to_bits());
            // (by the quick measure a filter spreads and shifts what is there anywhere in the
            // grown picture)
            let (dx, dy, own) = if tight {
                *lit.entry(format!("{}|{chain}", art.bitmap_of(e))).or_insert_with(|| {
                    let (out, dx, dy) = crate::swf_filter::apply(pic, &e.look.filters, 1.0 / sx, 1.0 / sy);
                    (dx as f64, dy as f64, reach_of(cover_of(&out), out.width(), out.height()))
                })
            } else {
                let (dx, dy) = *grown.entry(chain).or_insert_with(|| {
                    let (_, dx, dy) = crate::swf_filter::apply(&image::RgbaImage::new(1, 1), &e.look.filters, 1.0 / sx, 1.0 / sy);
                    (dx as f64, dy as f64)
                });
                (dx, dy, [0.0, 0.0, w as f64 - 2.0 * dx, h as f64 - 2.0 * dy])
            };
            m[4] += m[0] * dx + m[2] * dy;
            m[5] += m[1] * dx + m[3] * dy;
            (lands(&m, [0.0, 0.0, w as f64 - 2.0 * dx, h as f64 - 2.0 * dy]), lands(&m, own))
        };
        // (only what the mask lets through is drawn, so the piece reaches no further than it)
        // (a mask of several pieces lets through what any of them covers; under several masks
        // only what every one of them lets through is drawn)
        for under in &e.under {
            let masks: Vec<(Reach, Reach)> = under.iter().filter_map(|u| {
                let (w, h) = decoded.get(&art.bitmap_of(u))?.as_ref()?.0.dimensions();
                let mu = art.transform(u);
                Some((lands(&mu, [0.0, 0.0, w as f64, h as f64]), lands(&mu, shows(u)?)))
            }).collect();
            let cover = masks.iter().copied().reduce(join)?;
            let within = |a: Reach, b: Reach| -> Reach { [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])] };
            (whole, covered) = (within(whole, cover.0), within(covered, cover.1));
            // (a piece its mask lets nothing of through draws nothing)
            if whole[0] >= whole[2] || whole[1] >= whole[3] { return None }
            if covered[0] >= covered[2] || covered[1] >= covered[3] { covered = [whole[0], whole[1], whole[0], whole[1]] }
        }
        Some((whole, covered))
    };

    // each unit as the parts that take a layer each: a run to draw is one part, drawn into one
    // picture, unless what it covers is more than a picture can hold. that run is cut where it
    // outgrows the picture, into parts of pieces next to each other, in their order. a piece that
    // takes away from what is under it (the alpha blend, and the erase blend where it reaches) is
    // drawn into every part under it as well as its own, so it still takes away from all of the
    // run; any other blend
    // mixes with what is under it in its own part, as a picture cannot mix with another layer.
    // a piece bigger than a picture on its own stays as it is placed, or where its look has to be
    // drawn is drawn coarser, by halves until it fits, and placed scaled back up. a run nothing
    // of which can be drawn keeps its first piece that is not drawn through a mask (one whose
    // masks let nothing of it through shows nothing)
    // a part is drawn over its pieces' whole pictures where that fits a picture, else over what
    // they cover
    // every picture to draw is listed once, in the order first met (so the pictures' ids are the
    // same every build), with only the pieces that draw something
    // (pictures of pixels, not drawn from the source's shapes: they are never smoothed)
    let pixels: std::collections::HashSet<u16> = images.iter().filter(|(_, i)| !i.is_vector).map(|(b, _)| *b).collect();
    let mut runs: Vec<Run> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut laid: Vec<BTreeMap<u16, Vec<(Masking, Vec<Part>)>>> = Vec::new();
    let mut split = 0usize;
    for (anim, list) in anim_images.values().zip(plans) {
        let mut out = BTreeMap::new();
        for (f, units) in list {
            let entries = &anim.frames[&f];
            let units: Vec<(Masking, Vec<Part>)> = units.into_iter().map(|(role, run)| {
                if run.is_empty() { return (role, Vec::new()) }
                if !to_draw(entries, &run) { return (role, vec![Part { run, picture: None }]) }
                let mut boxes: BTreeMap<usize, (Reach, Reach)> = run.iter().filter_map(|i| Some((*i, spot(&entries[*i], false)?))).collect();
                if boxes.values().copied().reduce(join).is_some_and(|all| !fits(&all.1)) {
                    boxes = run.iter().filter_map(|i| Some((*i, spot(&entries[*i], true)?))).collect();
                }
                let mut cut: Vec<(Vec<usize>, Option<(Reach, Reach)>)> = Vec::new();
                for i in &run {
                    let b = boxes.get(i).copied();
                    let held = cut.last().and_then(|(_, held)| *held);
                    let with = match (held, b) { (Some(a), Some(b)) => Some(join(a, b)), (a, b) => a.or(b) };
                    match cut.last_mut() {
                        Some((part, at)) if b.is_none() || held.is_none() || with.is_some_and(|w| fits(&w.1)) => { part.push(*i); *at = with }
                        _ => cut.push((vec![*i], b)),
                    }
                }
                if cut.len() > 1 { split += 1; }
                let parts = cut.iter().enumerate().map(|(n, (part, at))| {
                    let Some((whole, covered)) = *at else { return Part { run: part.clone(), picture: None } };
                    let shown: Vec<usize> = part.iter().copied().filter(|i| boxes.contains_key(i)).collect();
                    let over: Vec<usize> = cut[n + 1..].iter().flat_map(|(later, _)| later).copied()
                        .filter(|i| boxes.get(i).is_some_and(|b| match entries[*i].look.blend {
                            Some(swf::BlendMode::Alpha) => true,
                            Some(swf::BlendMode::Erase) => b.0[0] < whole[2] && whole[0] < b.0[2] && b.0[1] < whole[3] && whole[1] < b.0[3],
                            _ => false,
                        })).collect();
                    let run = if fits(&covered) { part.clone() } else { shown.clone() };
                    let pieces: Vec<&FrameImageEntry> = run.iter().chain(&over).map(|i| &entries[*i]).collect();
                    // the size its pixel art is placed at, where it all is at one, upright
                    let sizes: Vec<Option<f64>> = pieces.iter().filter(|e| !unseen(e) && pixels.contains(&art.bitmap_of(e))).map(|e| {
                        let m = art.transform(e);
                        (m[1].abs() < 1e-3 && m[2].abs() < 1e-3 && (m[0].abs() - m[3].abs()).abs() < 1e-3 && m[0].abs() > 0.05).then_some(m[0].abs())
                    }).collect();
                    let size = sizes.first().copied().flatten().filter(|s| sizes.iter().all(|x| x.is_some_and(|x| (x - s).abs() < 1e-3)));
                    let small = covered[2] - covered[0] <= FINE_TO && covered[3] - covered[1] <= FINE_TO;
                    let own = match size { Some(s) => 1.0 / s, None if !sizes.is_empty() && small => FINE, None => RES };
                    let res = std::iter::once(own).chain((0..=16).map(|halves| RES / (1u32 << halves) as f64)).find(|res| fits_at(&covered, *res));
                    let Some(res) = res.filter(|_| to_draw(entries, &run) || !over.is_empty()) else { return Part { run, picture: None } };
                    let (key, ox, oy) = run_key(&pieces, art);
                    if seen.insert(key.clone()) {
                        let pieces = shown.iter().chain(&over).map(|i| entries[*i].clone()).collect();
                        runs.push(Run { key: key.clone(), pieces, at: if fits_at(&whole, res) { whole } else { covered }, res, grid: size.is_some() && res == own, ox, oy });
                    }
                    Part { run, picture: Some((key, ox, oy)) }
                }).collect();
                (role, parts)
            }).collect();
            out.insert(f, units);
        }
        laid.push(out);
    }
    if split > 0 { log::info!("{split} run(s) bigger than a picture drawn as several"); }
    let pictures: Vec<Option<Drawing>> = {
        use rayon::prelude::*;
        runs.par_iter().map(|r| draw_run(r, art, &decoded, &pixels)).collect()
    };
    // a picture drawn the same as one before it is that one, placed where this run puts it
    let mut drawn: HashMap<String, (u16, String, f64, f64, f64)> = HashMap::new();
    let mut alike: HashMap<(u32, u32, u64), Vec<(u16, String, usize)>> = HashMap::new();
    for (i, (Run { key, pieces, res, ox, oy, .. }, pic)) in runs.iter().zip(&pictures).enumerate() {
        let pic = pic.as_ref().ok_or_else(|| anyhow::anyhow!("{char_name}: a run of {} piece(s) could not be drawn into a picture", pieces.len()))?;
        let same = alike.entry((pic.w, pic.h, fnv(&pic.data))).or_default();
        let (id, sym) = match same.iter().find(|(.., j)| pictures[*j].as_ref().is_some_and(|q| q.data == pic.data)) {
            Some((id, sym, _)) => (*id, sym.clone()),
            None => {
                let named = |hash: u64| format!("{}_flat_{hash:016x}", crate::image_extractor::sanitize_name(char_name));
                let mut sym = named(fnv(key.as_bytes()));
                for again in 1u32.. {
                    if names.insert(sym.clone()) { break }
                    sym = named(fnv(format!("{key}#{again}").as_bytes()));
                }
                let next_id = free_ids.next().ok_or_else(|| anyhow::anyhow!(
                    "{char_name}: more flattened pictures than free picture ids ({count} drawn, and every id from 0 to {} is taken)", u16::MAX - 1))?;
                image::save_buffer(sprites.join(format!("{sym}.png")), &pic.data, pic.w, pic.h, image::ExtendedColorType::Rgba8)?;
                images.insert(next_id, ExtractedImage {
                    bitmap_id: next_id, symbol_name: sym.clone(), width: pic.w, height: pic.h,
                    png_path: format!("library/sprites/{sym}.png"), is_vector: true, linked: false,
                });
                same.push((next_id, sym.clone(), i));
                count += 1;
                (next_id, sym)
            }
        };
        drawn.insert(key.clone(), (id, sym, pic.x - ox, pic.y - oy, 1.0 / res));
    }

    for (anim, list) in anim_images.values_mut().zip(laid) {
        if list.is_empty() { continue }
        // a unit's place takes as many layers as the most parts it has on any frame, so the units
        // after it are on the same layers on every frame
        let places = list.values().map(Vec::len).max().unwrap_or(1);
        let wide: Vec<usize> = (0..places).map(|s| list.values().filter_map(|u| u.get(s)).map(|(_, parts)| parts.len()).max().unwrap_or(1).max(1)).collect();
        let lanes: usize = wide.iter().sum();
        let mut frames: BTreeMap<u16, Vec<FrameImageEntry>> = BTreeMap::new();
        let mut roles: BTreeMap<u16, Vec<Masking>> = BTreeMap::new();
        for (f, units) in &list {
            let entries = &anim.frames[f];
            let base = entries.first().map(|e| e.depth).unwrap_or(0);
            let mut row: Vec<FrameImageEntry> = (0..lanes).map(|_| blank(base)).collect();
            let mut role = vec![Masking::None; lanes];
            for (place, (r, parts)) in units.iter().enumerate() {
                let from: usize = wide[..place].iter().sum();
                role[from..from + wide[place]].fill(*r);
                for (slot, Part { run, picture }) in parts.iter().enumerate().map(|(n, p)| (from + n, p)) {
                    // a run of pieces: one picture, drawn once for every frame that places them alike
                    let Some((key, ox, oy)) = picture else {
                        // (a piece drawn through a mask is not kept as placed: it would show whole)
                        if let Some(i) = run.iter().find(|i| entries[**i].under.is_empty()) { row[slot] = entries[*i].clone(); }
                        continue
                    };
                    let pieces: Vec<&FrameImageEntry> = run.iter().map(|i| &entries[*i]).collect();
                    let (id, sym, x, y, k) = drawn[key].clone();
                    let (x, y) = (x + ox, y + oy);
                    let mut e = pieces[0].clone();
                    e.shape_id = id;
                    e.symbol_name = sym;
                    // its opacity, colour, blend and filters are in the picture now
                    e.alpha = 1.0;
                    e.look = Default::default();
                    e.drawn = crate::image_extractor::Drawn::Merged;
                    e.under = Vec::new();
                    // (each piece moves a placement nothing else on the frame shows: the animation's own where
                    // it can, so the edit stays on this frame, else its own inside a clip the animation places.
                    // that placement's clip's space is the world's carried back through every placement from
                    // there down to the piece)
                    type Pick = fn(&FrameImageEntry) -> Option<(ImageSrc, [f64; 6])>;
                    let own: Pick = |p| {
                        let s = p.src.filter(|s| !p.nest.is_empty() || s.shape == p.shape())?;
                        Some((s, p.nest.iter().fold(s.matrix, |m, l| crate::box_map::then(&m, &l.matrix))))
                    };
                    let inner: Pick = |p| p.placement().map(|s| (s, s.matrix));
                    let same = |a: &ImageSrc, b: &ImageSrc| (a.clip, a.frame, a.depth) == (b.clip, b.frame, b.depth);
                    let taken = |s: &ImageSrc| entries.iter().enumerate().any(|(j, o)| !run.contains(&j) && [own, inner].iter().any(|how| how(o).is_some_and(|(os, _)| same(&os, s))));
                    let picture = [k, 0.0, 0.0, k, x, y];
                    e.parts = pieces.iter().try_fold(Vec::<(ImageSrc, [f64; 6])>::new(), |mut got, p| {
                        let (s, chain) = [own, inner].iter().find_map(|how| how(p).filter(|(s, _)| !taken(s)))?;
                        if !got.iter().any(|(g, _)| same(g, &s)) {
                            let to_clip = crate::box_map::then(&chain, &crate::box_map::inverse(&p.shape_world())?);
                            got.push((s, crate::box_map::then(&to_clip, &picture)));
                        }
                        Some(got)
                    });
                    e.at = pieces.iter().map(|p| p.at).max().unwrap_or(e.at);
                    e.world_tx = x; e.world_ty = y;
                    e.world_a = k; e.world_b = 0.0; e.world_c = 0.0; e.world_d = k;
                    e.world_sx = k; e.world_sy = k; e.world_rotation = 0.0;
                    e.local_matrix = ImageLocalMatrix::from_abcd(k, 0.0, 0.0, k, x, y);
                    row[slot] = e;
                }
            }
            frames.insert(*f, row);
            roles.insert(*f, role);
        }
        // a place empty on every frame (a run between two kept pieces that never has anything in
        // it) takes no layer, and one that is a mask on some frames and art on others is two
        let mut used: Vec<(usize, Masking)> = Vec::new();
        for l in 0..lanes {
            let kinds: std::collections::BTreeSet<Masking> = frames.iter().filter(|(_, r)| !is_blank(&r[l])).map(|(f, _)| roles[f][l]).collect();
            used.extend(kinds.into_iter().map(|k| (l, k)));
        }
        for (f, r) in frames.iter_mut() {
            let keep: Vec<FrameImageEntry> = used.iter().map(|(l, k)| if roles[f][*l] == *k { r[*l].clone() } else { blank(r[*l].depth) }).collect();
            *r = keep;
        }
        anim.max_depth_slots = used.len().max(1);
        anim.masking = if used.iter().any(|(_, k)| *k != Masking::None) { used.iter().map(|(_, k)| *k).collect() } else { Vec::new() };
        anim.frames = frames;
    }
    Ok(count)
}

/// A run's key, and the whole pixel its first piece's corner is at: keyed by where its pieces are
/// from that pixel, a run that only slides by whole pixels is the same picture, placed that much
/// further on. (a piece that draws nothing is no part of it)
fn run_key(pieces: &[&FrameImageEntry], art: &Art) -> (String, f64, f64) {
    let first = art.transform(pieces[0]);
    let (ox, oy) = (first[4].floor(), first[5].floor());
    let key = pieces.iter().filter(|e| !unseen(e)).map(|e| {
        let mut m = art.transform(e);
        m[4] -= ox; m[5] -= oy;
        let under: String = e.under.iter().map(|mask| mask.iter().map(|u| {
            let mut m = art.transform(u);
            m[4] -= ox; m[5] -= oy;
            format!("<{}:{}", art.bitmap_of(u), m.iter().map(|v| format!("{:x}", v.to_bits())).collect::<Vec<_>>().join(","))
        }).collect::<String>()).collect::<Vec<_>>().join("&");
        format!("{}:{}:{}:{:?}{under}|", art.bitmap_of(e), m.iter().map(|v| format!("{:x}", v.to_bits())).collect::<Vec<_>>().join(","), e.alpha.to_bits(), e.look)
    }).collect();
    (key, ox, oy)
}

/// a piece too faint to leave a pixel, whose blend leaves what is under it as it was where it
/// leaves nothing (the alpha blend keeps only what it covers, so it erases even unseen)
fn unseen(e: &FrameImageEntry) -> bool {
    e.alpha * 255.0 < 0.5 && !matches!(e.look.blend, Some(swf::BlendMode::Alpha))
}

/// A run drawn: its pixels (straight alpha), size, and where its corner is in the world.
struct Drawing { data: Vec<u8>, w: u32, h: u32, x: f64, y: f64 }

/// Draws a run into its picture, cut to the pixels it covers. None when there is no drawing over
/// its box.
fn draw_run(
    run: &Run,
    art: &Art,
    decoded: &HashMap<u16, Option<Decoded>>,
    pixels: &std::collections::HashSet<u16>,
) -> Option<Drawing> {
    let (canvas, x0, y0) = compose(run, art, decoded, pixels)?;
    let res = run.res;
    let (w, h) = (canvas.width(), canvas.height());
    let data = canvas.data();
    // the box of the pixels it covers (none covered: one clear pixel at its corner)
    let (mut l, mut t, mut r, mut b) = (w, h, 0u32, 0u32);
    for (i, px) in data.as_chunks::<4>().0.iter().enumerate() {
        if px[3] == 0 { continue }
        let (x, y) = (i as u32 % w, i as u32 / w);
        l = l.min(x); t = t.min(y); r = r.max(x + 1); b = b.max(y + 1);
    }
    if r == 0 { (l, t, r, b) = (0, 0, 1, 1) }
    let (cw, ch) = (r - l, b - t);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in t..b { out.extend_from_slice(&data[((y * w + l) * 4) as usize..((y * w + r) * 4) as usize]); }
    // back to straight alpha for the picture on disk
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 { for c in &mut px[..3] { *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8; } }
    }
    Some(Drawing { data: out, w: cw, h: ch, x: x0 + l as f64 / res, y: y0 + t as f64 / res })
}

/// A run's pieces drawn together over its box of the world, in order, each through its own
/// placement (premultiplied), and where the picture's corner is in the world. None when there is
/// no drawing over that box.
fn compose(
    run: &Run,
    art: &Art,
    decoded: &HashMap<u16, Option<Decoded>>,
    pixels: &std::collections::HashSet<u16>,
) -> Option<(tiny_skia::Pixmap, f64, f64)> {
    let Run { pieces, at, res, grid, .. } = run;
    let res = *res;
    // each piece's picture as it looks placed: coloured, filtered, where its corner went, whether it
    // is pixel art, and the masks it is drawn through (each one's pictures and where they went)
    type Placed = ([f64; 6], bool, tiny_skia::Pixmap, f32, tiny_skia::BlendMode, Option<Vec<Vec<([f64; 6], tiny_skia::Pixmap)>>>);
    let mut placed: Vec<Placed> = Vec::new();
    let premultiplied = |rgba: image::RgbaImage| -> Option<tiny_skia::Pixmap> {
        let (w, h) = rgba.dimensions();
        let mut data = rgba.into_raw();
        for px in data.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            for c in &mut px[..3] { *c = ((*c as u32 * a + 127) / 255) as u8; }
        }
        tiny_skia::IntSize::from_wh(w, h).and_then(|s| tiny_skia::Pixmap::from_vec(data, s))
    };
    for e in pieces.iter().filter(|e| !unseen(e)) {
        let Some(Some((rgba, _))) = decoded.get(&art.bitmap_of(e)) else { continue };
        let mut m = art.transform(e);
        let mut rgba = rgba.clone();
        if let Some(t) = e.look.tint {
            // the source's rule: scale, then offset, then clamp
            for px in rgba.pixels_mut() {
                for c in 0..3 { px[c] = (px[c] as f64 * t[c] + t[3 + c]).clamp(0.0, 255.0) as u8; }
            }
        }
        if !e.look.filters.is_empty() {
            let (sx, sy) = ((m[0] * m[0] + m[1] * m[1]).sqrt(), (m[2] * m[2] + m[3] * m[3]).sqrt());
            // (a filter's reach is stated in placed pixels, and the picture is not placed yet: one of
            // its pixels is sx by sy of them)
            let (out, dx, dy) = crate::swf_filter::apply(&rgba, &e.look.filters, 1.0 / sx, 1.0 / sy);
            // the filter grew the picture: its corner moved by (dx, dy) of its own pixels
            m[4] += m[0] * dx as f64 + m[2] * dy as f64;
            m[5] += m[1] * dx as f64 + m[3] * dy as f64;
            rgba = out;
        }
        let Some(pix) = premultiplied(rgba) else { continue };
        let mask: Option<Vec<Vec<([f64; 6], tiny_skia::Pixmap)>>> = if e.under.is_empty() { None } else {
            let masks: Vec<Vec<([f64; 6], tiny_skia::Pixmap)>> = e.under.iter().map(|under| under.iter().filter_map(|u| {
                let (rgba, _) = decoded.get(&art.bitmap_of(u))?.clone()?;
                Some((art.transform(u), premultiplied(rgba)?))
            }).collect()).collect();
            masks.iter().all(|parts: &Vec<_>| !parts.is_empty()).then_some(masks)
        };
        // (a piece whose mask cannot be drawn draws nothing)
        if !e.under.is_empty() && mask.is_none() { continue }
        placed.push((m, pixels.contains(&art.bitmap_of(e)), pix, e.alpha as f32, blend_of(e.look.blend), mask));
    }
    // (on the art's own grid, the picture's corner is a whole number of the art's pixels from the art's)
    let on_grid = |least: f64, o: usize| match placed.iter().find(|p| *grid && p.1) {
        Some((m, ..)) => m[o] - ((m[o] - least) * res).ceil() / res,
        None => least.floor(),
    };
    let (x0, y0) = (on_grid(at[0], 4), on_grid(at[1], 5));
    let (w, h) = (((at[2] - x0) * res).ceil().max(1.0), ((at[3] - y0) * res).ceil().max(1.0));
    let mut canvas = tiny_skia::Pixmap::new(w as u32, h as u32)?;
    let on_canvas = |m: &[f64; 6]| {
        let r = res as f32;
        tiny_skia::Transform::from_row(
            m[0] as f32 * r, m[1] as f32 * r, m[2] as f32 * r, m[3] as f32 * r,
            ((m[4] - x0) * res) as f32, ((m[5] - y0) * res) as f32)
    };
    for (m, art, pix, alpha, blend, mask) in &placed {
        let quality = if *art && res >= RES || *art && *grid { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bicubic };
        let paint = tiny_skia::PixmapPaint { opacity: alpha.clamp(0.0, 1.0), blend_mode: *blend, quality };
        // (to a whole pixel of the picture, so none of the art's is dropped or drawn twice)
        let mut put = on_canvas(m);
        if *art && *grid { put = tiny_skia::Transform::from_row(put.sx.round(), 0.0, 0.0, put.sy.round(), put.tx.round(), put.ty.round()); }
        match mask {
            None => canvas.draw_pixmap(0, 0, pix.as_ref(), &paint, put, None),
            // drawn alone, then onto the rest through the mask's shape (a mask cuts by its shape,
            // not by how it is coloured)
            Some(masks) => {
                let Some(mut alone) = tiny_skia::Pixmap::new(w as u32, h as u32) else { continue };
                let plain = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
                alone.draw_pixmap(0, 0, pix.as_ref(), &tiny_skia::PixmapPaint { quality, ..Default::default() }, put, None);
                let mut cut: Option<tiny_skia::Mask> = None;
                for parts in masks {
                    let Some(mut shape) = tiny_skia::Pixmap::new(w as u32, h as u32) else { continue };
                    for (mu, mpix) in parts { shape.draw_pixmap(0, 0, mpix.as_ref(), &plain, on_canvas(mu), None); }
                    let one = tiny_skia::Mask::from_pixmap(shape.as_ref(), tiny_skia::MaskType::Alpha);
                    cut = Some(match cut {
                        None => one,
                        Some(mut all) => {
                            for (a, b) in all.data_mut().iter_mut().zip(one.data()) { *a = ((*a as u16 * *b as u16 + 127) / 255) as u8; }
                            all
                        }
                    });
                }
                let Some(cut) = cut else { continue };
                canvas.draw_pixmap(0, 0, alone.as_ref(), &paint, tiny_skia::Transform::identity(), Some(&cut));
            }
        }
    }
    Some((canvas, x0, y0))
}

/// a placement's blend mode as the drawing's: what it mixes with is what is under it in its run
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

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64, r: f64) -> Pose { [x, y, 1.0, 1.0, r, 1.0, 0.0, 0.0] }

    #[test]
    fn a_hold_and_a_straight_move_take_a_keyframe_each() {
        let mut t = vec![p(0.0, 0.0, 0.0); 4];
        t.extend((0..=6).map(|i| p(i as f64 * 3.0, 0.0, i as f64 * 10.0)));
        assert_eq!(keyframes_at(&t), 3);
    }

    #[test]
    fn a_turn_about_its_registration_point_is_one_tween() {
        // a 20x10 picture whose registration point is its centre, turned 90 degrees about it in
        // four steps: its corner swings round the centre
        let pose = |deg: f64| -> Pose {
            let r = deg.to_radians();
            let (cx, cy) = (100.0, 50.0);
            // corner = centre + R(deg)·(-10, -5), y-down, clockwise-positive
            let (dx, dy) = (-10.0, -5.0);
            [cx + r.cos() * dx - r.sin() * dy, cy + r.sin() * dx + r.cos() * dy, 1.0, 1.0, deg, 1.0, 10.0, 5.0]
        };
        let t: Vec<Pose> = (0..=4).map(|i| pose(i as f64 * 22.5)).collect();
        assert_eq!(keyframes_at(&t), 2, "one tween and the keyframe it reaches");
    }

    #[test]
    fn the_tween_turns_about_the_pivot_as_the_packer_does() {
        // the packer's own case (fra_pack: a_turning_image_keeps_its_pivot_where_it_is)
        let a: Pose = [0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 10.0, 0.0];
        let b: Pose = [10.0, -10.0, 1.0, 1.0, 90.0, 1.0, 10.0, 0.0];
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let (x, y) = tweened_corner(&a, &b, t);
            assert!((((x - 10.0).powi(2) + y.powi(2)).sqrt() - 10.0).abs() < 1e-9, "at {t}: ({x}, {y})");
        }
        assert_eq!(tweened_corner(&a, &b, 1.0), (10.0, -10.0));
    }

    /// a frame of a 10x10 red square (shape 2, depth 3) under a 4x10 mask (shape 1, depth 2,
    /// masking through depth 5) at x 3: the animation's images, as the image pass reads them
    fn masked_frame(dir: &Path) -> (BTreeMap<String, AnimFrameImages>, BTreeMap<u16, ExtractedImage>) {
        std::fs::create_dir_all(dir.join("library/sprites")).unwrap();
        let mut images = BTreeMap::new();
        for (id, w, rgba) in [(1u16, 4u32, [0u8, 0, 255, 255]), (2, 10, [255, 0, 0, 255])] {
            let path = format!("library/sprites/p{id}.png");
            image::RgbaImage::from_pixel(w, 10, image::Rgba(rgba)).save(dir.join(&path)).unwrap();
            images.insert(id, ExtractedImage { bitmap_id: id, symbol_name: format!("p{id}"), width: w, height: 10, png_path: path, is_vector: true, linked: false });
        }
        let at = |id: u16, depth: u16, x: f64, clips: Option<u16>| FrameImageEntry { shape_id: id, symbol_name: format!("p{id}"), world_tx: x, clips, ..blank(depth) };
        let frame = vec![at(1, 2, 3.0, Some(5)), at(2, 3, 0.0, None)];
        let anim = AnimFrameImages { frames: BTreeMap::from([(0u16, frame)]), total_frames: 1, max_depth_slots: 2, tints: BTreeMap::new(), masking: Vec::new() };
        (BTreeMap::from([("a".to_string(), anim)]), images)
    }

    #[test]
    fn a_mask_is_drawn_into_what_it_covers_and_kept_a_layer_in_a_project_kept_in_ssf2() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-mask-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // Fraymakers: one picture, the square cut to the mask, where the mask is
        let (mut anims, mut images) = masked_frame(&dir);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let a = &anims["a"];
        assert!(a.masking.is_empty());
        let shown: Vec<&FrameImageEntry> = a.frames[&0].iter().filter(|e| !is_blank(e)).collect();
        assert_eq!(shown.len(), 1);
        let img = &images[&shown[0].shape_id];
        assert_eq!((img.width, img.height, shown[0].world_tx), (4, 10, 3.0));
        let px = image::open(dir.join(&img.png_path)).unwrap().to_rgba8();
        assert!(px.pixels().all(|p| p.0 == [255, 0, 0, 255]), "the square's red, all of it shown");
        // kept in SSF2: the mask is a layer, and the square a layer masked by it, each as placed
        let (mut anims, mut images) = masked_frame(&dir);
        let _kept = crate::kept::keep();
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 0);
        let a = &anims["a"];
        assert_eq!(a.masking, vec![Masking::Mask, Masking::Masked]);
        assert_eq!(a.frames[&0].iter().map(|e| e.shape_id).collect::<Vec<_>>(), vec![1, 2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_under_several_masks_shows_only_where_every_one_lets_it() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-masks-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let at = |id: u16, depth: u16, x: f64, clips: Option<u16>| FrameImageEntry { shape_id: id, symbol_name: format!("p{id}"), world_tx: x, clips, ..blank(depth) };
        // the 10x10 square under two 4x10 masks inside its clip, at x 3 and at x 5; and under one
        // of them inside its clip with the other the animation's own
        let both = vec![FrameImageEntry { under: vec![vec![at(1, 2, 3.0, None)], vec![at(1, 2, 5.0, None)]], ..at(2, 3, 0.0, None) }];
        let over = vec![at(1, 2, 3.0, Some(5)), FrameImageEntry { under: vec![vec![at(1, 2, 5.0, None)]], ..at(2, 3, 0.0, None) }];
        for frame in [both, over] {
            let (_, mut images) = masked_frame(&dir);
            let mut anims = BTreeMap::from([("a".to_string(), AnimFrameImages { frames: BTreeMap::from([(0u16, frame)]), total_frames: 1, max_depth_slots: 2, tints: BTreeMap::new(), masking: Vec::new() })]);
            assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
            let shown: Vec<&FrameImageEntry> = anims["a"].frames[&0].iter().filter(|e| !is_blank(e)).collect();
            assert_eq!(shown.len(), 1);
            let img = &images[&shown[0].shape_id];
            assert_eq!((img.width, img.height, shown[0].world_tx), (2, 10, 5.0), "the two columns both masks cover");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_its_masks_let_nothing_of_through_alone_in_its_run_shows_nothing() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-masked-out-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // the square at x 100, where its mask at x 3 is not; the square under two masks that do
        // not meet; and the square under a mask whose picture is not there to read
        let far = vec![FrameImageEntry { clips: Some(5), ..piece(1, 2, 3.0) }, piece(2, 3, 100.0)];
        let apart = vec![FrameImageEntry { under: vec![vec![piece(1, 2, 0.0)], vec![piece(1, 2, 6.0)]], ..piece(2, 3, 0.0) }];
        let unread = vec![FrameImageEntry { clips: Some(5), ..piece(1, 2, 3.0) }, piece(2, 3, 0.0)];
        for (frame, lost) in [(far, false), (apart, false), (unread, true)] {
            let (mut anims, mut images) = staged(&dir, &[], vec![frame]);
            if lost { images.get_mut(&1).unwrap().png_path = "library/sprites/none.png".into(); }
            assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 0);
            assert!(anims["a"].frames[&0].iter().all(is_blank), "nothing of the square is shown");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_under_two_of_the_animation_s_own_masks_shows_only_where_both_let_it() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-own-masks-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // a mask at x 3 over depths 3 to 9 and inside it a mask at x 5 over depths 4 to 6: the
        // square under both (depth 5) on the first frame, past the second (depth 8) on the next
        let mask = |depth: u16, x: f64, to: u16| FrameImageEntry { clips: Some(to), ..piece(1, depth, x) };
        let (mut anims, mut images) = staged(&dir, &[], [5, 8].iter().map(|d| vec![mask(2, 3.0, 9), mask(3, 5.0, 6), piece(2, *d, 0.0)]).collect());
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 2);
        for (f, cut) in [(0u16, (2, 10, 5.0)), (1, (4, 10, 3.0))] {
            let shown: Vec<&FrameImageEntry> = anims["a"].frames[&f].iter().filter(|e| !is_blank(e)).collect();
            assert_eq!(shown.len(), 1);
            let img = &images[&shown[0].shape_id];
            assert_eq!((img.width, img.height, shown[0].world_tx), cut, "frame {f}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mask_inside_a_placed_clip_masks_only_that_clip_in_that_placement_in_a_project_kept_in_ssf2() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-nested-mask-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let (_, mut images) = masked_frame(&dir);
        // clip 9 placed at depth 4: its depth 1 masks its depth 2; its depth 3 is past the mask, and
        // clip 9's depth 2 placed again at depth 5 is another placement
        let level = |depth: u16, clips: Option<u16>| crate::image_extractor::Level { clip: 9, frame: 0, depth, matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], clips };
        let at = |id: u16, depth: u16, x: f64, nest: Vec<crate::image_extractor::Level>| FrameImageEntry { shape_id: id, symbol_name: format!("p{id}"), world_tx: x, nest, ..blank(depth) };
        let frame = vec![at(1, 4, 3.0, vec![level(1, Some(2))]), at(2, 4, 0.0, vec![level(2, None)]), at(2, 4, 20.0, vec![level(3, None)]), at(2, 5, 40.0, vec![level(2, None)])];
        let mut anims = BTreeMap::from([("a".to_string(), AnimFrameImages { frames: BTreeMap::from([(0u16, frame)]), total_frames: 1, max_depth_slots: 4, tints: BTreeMap::new(), masking: Vec::new() })]);
        let _kept = crate::kept::keep();
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let a = &anims["a"];
        assert_eq!(a.masking, vec![Masking::Mask, Masking::Masked, Masking::None]);
        let shown: Vec<(u16, f64)> = a.frames[&0].iter().filter(|e| !is_blank(e)).map(|e| (e.shape_id, e.world_tx)).collect();
        assert_eq!(&shown[..2], &[(1, 3.0), (2, 0.0)], "the mask and what it masks, each as placed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_drawn_from_pieces_moves_the_animation_s_own_placement_or_else_the_ones_inside_the_clip() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-parts-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let level = |depth: u16| crate::image_extractor::Level { clip: 9, frame: 0, depth, matrix: [1.0, 0.0, 0.0, 1.0, 2.0, 0.0], clips: None };
        let placed = |depth: u16| ImageSrc { clip: 7, frame: 0, depth, shape: 30, matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 0.0] };
        let at = |id: u16, depth: u16, x: f64, inner: u16| FrameImageEntry { shape_id: id, symbol_name: format!("p{id}"), world_tx: x, src: Some(placed(depth)), nest: vec![level(inner)], ..blank(depth) };
        let parts = |frame: Vec<FrameImageEntry>| {
            let (_, mut images) = masked_frame(&dir);
            let mut anims = BTreeMap::from([("a".to_string(), AnimFrameImages { frames: BTreeMap::from([(0u16, frame)]), total_frames: 1, max_depth_slots: 4, tints: BTreeMap::new(), masking: Vec::new() })]);
            flatten(&mut anims, &mut images, &art, &dir, "t").unwrap();
            let merged = anims["a"].frames[&0].iter().find(|e| e.drawn == crate::image_extractor::Drawn::Merged).cloned().unwrap();
            let p = merged.parts.clone().unwrap();
            (p[0].1[4] - merged.world_tx, p.iter().map(|(s, _)| (s.clip, s.depth)).collect::<Vec<_>>())
        };
        // both of the clip's pieces in the picture: the animation's placement of the clip moves, in
        // the animation's space
        assert_eq!(parts(vec![at(1, 4, 12.0, 1), at(2, 4, 12.0, 2)]), (0.0, vec![(7, 4)]));
        // a piece of the clip on another layer (the fighter's own, after them): the pieces inside it
        // move, in the clip's space (the world less where the clip is placed)
        let fighter = at(2, 4, 12.0, 3);
        let (_, mut images) = masked_frame(&dir);
        images.get_mut(&2).unwrap().linked = true;
        let mut anims = BTreeMap::from([("a".to_string(), AnimFrameImages { frames: BTreeMap::from([(0u16, vec![at(1, 4, 12.0, 1), at(1, 4, 12.0, 2), fighter])]), total_frames: 1, max_depth_slots: 4, tints: BTreeMap::new(), masking: Vec::new() })]);
        flatten(&mut anims, &mut images, &art, &dir, "t").unwrap();
        let merged = anims["a"].frames[&0].iter().find(|e| e.drawn == crate::image_extractor::Drawn::Merged).unwrap();
        let p = merged.parts.clone().unwrap();
        assert_eq!(p.iter().map(|(s, _)| (s.clip, s.depth)).collect::<Vec<_>>(), vec![(9, 1), (9, 2)]);
        assert!((p[0].1[4] - (merged.world_tx - 10.0)).abs() < 1e-9, "{p:?} {}", merged.world_tx);
        // a piece of the animation's own beside them: each moves its own placement, in its own clip's space
        let own = FrameImageEntry { shape_id: 1, symbol_name: "p1".into(), world_tx: 12.0, src: Some(ImageSrc { clip: 7, frame: 0, depth: 3, shape: 1, matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 0.0] }), ..blank(3) };
        let (_, mut images) = masked_frame(&dir);
        images.get_mut(&2).unwrap().linked = true;
        let mut anims = BTreeMap::from([("a".to_string(), AnimFrameImages { frames: BTreeMap::from([(0u16, vec![own, at(1, 4, 12.0, 1), at(1, 4, 12.0, 2), at(2, 4, 12.0, 3)])]), total_frames: 1, max_depth_slots: 4, tints: BTreeMap::new(), masking: Vec::new() })]);
        flatten(&mut anims, &mut images, &art, &dir, "t").unwrap();
        let merged = anims["a"].frames[&0].iter().find(|e| e.drawn == crate::image_extractor::Drawn::Merged).unwrap();
        let p = merged.parts.clone().unwrap();
        assert_eq!(p.iter().map(|(s, _)| (s.clip, s.depth)).collect::<Vec<_>>(), vec![(7, 3), (9, 1), (9, 2)]);
        assert!((p[0].1[4] - (merged.world_tx - 2.0)).abs() < 1e-9 && (p[1].1[4] - (merged.world_tx - 10.0)).abs() < 1e-9, "{p:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// one animation of these frames, and pictures 1 (4x10) and 2 (10x10) with any more given
    /// (id, width, whether it covers only its first ten columns, whether it is the fighter's own)
    fn staged(dir: &Path, more: &[(u16, u32, bool, bool)], frames: Vec<Vec<FrameImageEntry>>) -> (BTreeMap<String, AnimFrameImages>, BTreeMap<u16, ExtractedImage>) {
        let (_, mut images) = masked_frame(dir);
        for (id, w, sparse, linked) in more {
            let path = format!("library/sprites/p{id}.png");
            image::RgbaImage::from_fn(*w, 10, |x, _| image::Rgba(if *sparse && x >= 10 { [0, 0, 0, 0] } else { [0, 255, 0, 255] })).save(dir.join(&path)).unwrap();
            images.insert(*id, ExtractedImage { bitmap_id: *id, symbol_name: format!("p{id}"), width: *w, height: 10, png_path: path, is_vector: true, linked: *linked });
        }
        let total = frames.len() as u16;
        let anim = AnimFrameImages { frames: frames.into_iter().enumerate().map(|(f, e)| (f as u16, e)).collect(), total_frames: total, max_depth_slots: 4, tints: BTreeMap::new(), masking: Vec::new() };
        (BTreeMap::from([("a".to_string(), anim)]), images)
    }

    fn piece(id: u16, depth: u16, x: f64) -> FrameImageEntry { FrameImageEntry { shape_id: id, symbol_name: format!("p{id}"), world_tx: x, ..blank(depth) } }

    /// pixel art drawn together with other art keeps its own pixels: every colour as drawn, on its
    /// own grid where it is all at one size, and unsmoothed where it is not
    #[test]
    fn pixel_art_in_a_run_is_never_smoothed() {
        let dir = std::env::temp_dir().join(format!("peptide-pixels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/sprites")).unwrap();
        let sized = |id: u16, depth: u16, x: f64, s: f64| FrameImageEntry { world_a: s, world_d: s, world_sx: s, world_sy: s, ..piece(id, depth, x) };
        let frames = vec![vec![sized(70, 1, 3.4, 1.15), sized(71, 2, 9.0, 1.0)], vec![sized(70, 1, 3.4, 1.15), sized(70, 2, 6.0, 0.8)]];
        let (mut anims, mut images) = staged(&dir, &[(70, 12, false, false), (71, 4, false, false)], frames);
        let art = |x: u32, y: u32| [(x * 20) as u8, (y * 25) as u8, 200, 255];
        image::RgbaImage::from_fn(12, 10, |x, y| image::Rgba(art(x, y))).save(dir.join("library/sprites/p70.png")).unwrap();
        images.get_mut(&70).unwrap().is_vector = false;
        let (s2b, pivots, fills, clips) = (Default::default(), BTreeMap::new(), BTreeMap::new(), Default::default());
        flatten(&mut anims, &mut images, &Art { shape_to_bitmap: &s2b, shape_pivot: &pivots, shape_fill_scale: &fills, clips: &clips }, &dir, "hero").unwrap();
        for (f, k) in [(0u16, 1.15), (1, 0.5)] {
            let e = anims["a"].frames[&f].iter().find(|e| !is_blank(e)).unwrap();
            assert!((e.world_a - k).abs() < 1e-6, "{f}: {}", e.world_a);
            let pic = image::open(dir.join(&images[&e.shape_id].png_path)).unwrap().to_rgba8();
            let known = |p: &image::Rgba<u8>| (0..12).any(|x| (0..10).any(|y| p.0 == art(x, y)));
            let odd = pic.pixels().filter(|p| p[3] == 255 && !known(p) && p[1] != 255).count();
            assert_eq!(odd, 0, "{f}: colours the art does not have");
            if f == 0 { for y in 0..10 { for x in 0..5 { assert_eq!(pic.get_pixel(x, y).0, art(x, y)); } } }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_wider_than_a_picture_is_drawn_as_several_and_keeps_every_piece() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-wide-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // three pieces 3000 apart behind the fighter (picture 3) on the first frame, two close
        // together on the second
        let (mut anims, mut images) = staged(&dir, &[(3, 10, false, true)], vec![
            vec![piece(2, 1, 0.0), piece(1, 2, 3000.0), piece(2, 3, 6000.0), piece(3, 4, 50.0)],
            vec![piece(2, 1, 0.0), piece(1, 2, 20.0), piece(3, 4, 50.0)],
        ]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 2);
        let a = &anims["a"];
        // the first two in one picture, the third as it is placed, then the fighter
        let wide = &a.frames[&0];
        assert_eq!(wide.len(), 3, "{:?}", wide.iter().map(|e| e.shape_id).collect::<Vec<_>>());
        assert_eq!(wide[0].drawn, crate::image_extractor::Drawn::Merged);
        assert_eq!((images[&wide[0].shape_id].width, images[&wide[0].shape_id].height, wide[0].world_tx), (3004, 10, 0.0));
        let px = image::open(dir.join(&images[&wide[0].shape_id].png_path)).unwrap().to_rgba8();
        assert_eq!((px.get_pixel(0, 0).0, px.get_pixel(3001, 0).0, px.get_pixel(1500, 0).0), ([255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 0, 0]));
        assert_eq!((wide[1].shape_id, wide[1].world_tx), (2, 6000.0));
        assert_eq!(wide[2].shape_id, 3);
        // the fighter is on the same layer on the frame whose run is one picture
        let close = &a.frames[&1];
        assert_eq!(close[0].drawn, crate::image_extractor::Drawn::Merged);
        assert!(is_blank(&close[1]));
        assert_eq!(close[2].shape_id, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_is_measured_by_what_its_pieces_cover_and_a_piece_too_big_alone_stays_as_placed() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-cover-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // picture 4 is 5000 wide and covers its first ten columns; picture 5 covers all 5000
        let more = [(4, 5000, true, false), (5, 5000, false, false)];
        let (mut anims, mut images) = staged(&dir, &more, vec![
            vec![piece(4, 1, 0.0), piece(1, 2, 30.0)],
            vec![piece(2, 1, 0.0), piece(5, 2, 0.0), piece(1, 3, 30.0)],
        ]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let a = &anims["a"];
        // the mostly empty picture and the piece beside it: one picture of what they cover
        let shown: Vec<&FrameImageEntry> = a.frames[&0].iter().filter(|e| !is_blank(e)).collect();
        assert_eq!(shown.len(), 1);
        assert_eq!((images[&shown[0].shape_id].width, shown[0].world_tx), (34, 0.0));
        let px = image::open(dir.join(&images[&shown[0].shape_id].png_path)).unwrap().to_rgba8();
        assert_eq!((px.get_pixel(0, 0).0, px.get_pixel(20, 0).0, px.get_pixel(33, 0).0), ([0, 255, 0, 255], [0, 0, 0, 0], [0, 0, 255, 255]));
        // a piece wider than a picture, between two others: each of the three as it is placed
        assert_eq!(a.frames[&1].iter().map(|e| (e.shape_id, e.world_tx)).collect::<Vec<_>>(), vec![(2, 0.0), (5, 0.0), (1, 30.0)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_filter_reaches_as_far_on_a_piece_placed_bigger() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-glow-scaled-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let glow = swf::Filter::GlowFilter(Box::new(swf::GlowFilter {
            color: swf::Color { r: 0, g: 255, b: 0, a: 255 },
            blur_x: swf::Fixed16::from_f64(8.0), blur_y: swf::Fixed16::from_f64(8.0),
            strength: swf::Fixed8::from_f64(1.0),
            flags: swf::GlowFilterFlags::COMPOSITE_SOURCE | swf::GlowFilterFlags::from_passes(1),
        }));
        // the 10x10 square placed four times its size under a glow of 8: 40 across and a glow of
        // 4 placed pixels a side, one of its own pixels (and the two pixels smoothing carries)
        let mut lit = FrameImageEntry { world_a: 4.0, world_d: 4.0, world_sx: 4.0, world_sy: 4.0, ..piece(2, 1, 100.0) };
        lit.look.filters = vec![glow];
        let (mut anims, mut images) = staged(&dir, &[], vec![vec![lit]]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let e = &anims["a"].frames[&0][0];
        assert_eq!((images[&e.shape_id].width, e.world_tx), (52, 94.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_filtered_piece_is_drawn_with_all_its_filter_spreads() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-glow-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let glow = swf::Filter::GlowFilter(Box::new(swf::GlowFilter {
            color: swf::Color { r: 0, g: 255, b: 0, a: 255 },
            blur_x: swf::Fixed16::from_f64(8.0), blur_y: swf::Fixed16::from_f64(8.0),
            strength: swf::Fixed8::from_f64(1.0),
            flags: swf::GlowFilterFlags::COMPOSITE_SOURCE | swf::GlowFilterFlags::from_passes(2),
        }));
        let mut lit = piece(2, 1, 100.0);
        lit.look.filters = vec![glow.clone()];
        let (mut anims, mut images) = staged(&dir, &[], vec![vec![lit]]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        // the filter's own picture of the square, cut to what it covers
        let (out, dx, _) = crate::swf_filter::apply(&image::RgbaImage::from_pixel(10, 10, image::Rgba([255, 0, 0, 255])), &[glow], 1.0, 1.0);
        let cols: Vec<u32> = (0..out.width()).filter(|x| (0..out.height()).any(|y| out.get_pixel(*x, y)[3] != 0)).collect();
        let (first, last) = (cols[0], cols[cols.len() - 1]);
        assert!(last - first + 1 > 10, "the glow spreads");
        let e = &anims["a"].frames[&0][0];
        assert_eq!((images[&e.shape_id].width, e.world_tx), (last - first + 1, 100.0 + dx as f64 + first as f64));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flattened_picture_takes_an_id_nothing_has_and_never_the_empty_place_s() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-ids-{}", std::process::id()));
        let (s2b, fill) = (BTreeMap::new(), BTreeMap::new());
        // three runs, each a picture of its own, in a source whose pictures reach id 65533 and
        // one of whose shapes is 65532
        let frames = || (0..3).map(|f| vec![piece(2, 1, 0.0), piece(1, 2, f as f64 * 2.0)]).collect::<Vec<_>>();
        let ids = |piv: &BTreeMap<u16, (f64, f64)>, clips: &[u16]| {
            let art = Art { shape_to_bitmap: &s2b, shape_pivot: piv, shape_fill_scale: &fill, clips: &clips.iter().copied().collect() };
            let (mut anims, mut images) = staged(&dir, &[], frames());
            let spare = images[&1].clone();
            images.insert(65533, ExtractedImage { bitmap_id: 65533, ..spare });
            flatten(&mut anims, &mut images, &art, &dir, "t").map(|_| anims["a"].frames.values().map(|r| r[0].shape_id).collect::<Vec<_>>())
        };
        let piv = BTreeMap::from([(65532u16, (0.0, 0.0))]);
        assert_eq!(ids(&piv, &[]).unwrap(), vec![65534, 65531, 65530]);
        assert_eq!(ids(&piv, &[]).unwrap(), vec![65534, 65531, 65530], "the same ids every time");
        // a clip no frame places has its id too (a picture made of it later goes by it)
        assert_eq!(ids(&piv, &[65534, 65530]).unwrap(), vec![65531, 65529, 65528]);
        // with one id free, the second picture has none to take
        let full: BTreeMap<u16, (f64, f64)> = (0..=u16::MAX).filter(|i| *i != 7).map(|i| (i, (0.0, 0.0))).collect();
        let err = ids(&full, &[]).unwrap_err().to_string();
        assert!(err.contains("more flattened pictures than free picture ids"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flattened_picture_never_takes_a_name_already_taken() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-names-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let named = |taken: Option<String>| {
            let (mut anims, mut images) = staged(&dir, &[], vec![vec![piece(2, 1, 0.0), piece(1, 2, 3.0)]]);
            if let Some(name) = taken { images.get_mut(&1).unwrap().symbol_name = name; }
            flatten(&mut anims, &mut images, &art, &dir, "t").unwrap();
            anims["a"].frames[&0][0].symbol_name.clone()
        };
        let name = named(None);
        assert!(name.starts_with("t_flat_"), "{name}");
        assert_eq!(named(None), name, "the same run, the same name");
        // a picture of the source's by the name the run hashes to: the run's picture takes another
        let other = named(Some(name.clone()));
        assert!(other.starts_with("t_flat_") && other != name, "{other}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_its_mask_lets_nothing_of_through_takes_nothing_from_its_run() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-missed-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // a square, a mask at x 3 over the depths after it, and under that mask the square again
        // at x 100, where the mask is not, with the blend that keeps only what it covers
        let mut far = piece(2, 3, 100.0);
        far.look.blend = Some(swf::BlendMode::Alpha);
        let (mut anims, mut images) = staged(&dir, &[], vec![vec![piece(2, 1, 0.0), FrameImageEntry { clips: Some(5), ..piece(1, 2, 3.0) }, far]]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let shown: Vec<&FrameImageEntry> = anims["a"].frames[&0].iter().filter(|e| !is_blank(e)).collect();
        assert_eq!(shown.len(), 1);
        assert_eq!((images[&shown[0].shape_id].width, images[&shown[0].shape_id].height, shown[0].world_tx), (10, 10, 0.0), "the first square, whole");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_animation_whose_last_frame_is_the_last_a_frame_number_can_be_is_flattened() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-last-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let (mut anims, mut images) = staged(&dir, &[], vec![vec![piece(2, 1, 0.0), piece(1, 2, 3.0)]]);
        let frames = &mut anims.get_mut("a").unwrap().frames;
        let row = frames.remove(&0).unwrap();
        frames.insert(u16::MAX, row);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        assert_eq!(anims["a"].frames[&u16::MAX].iter().map(|e| e.drawn).collect::<Vec<_>>(), vec![crate::image_extractor::Drawn::Merged]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_erasing_piece_still_erases_from_the_parts_of_its_run_under_it() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-erase-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // two squares 6000 apart, and over them a 4 px piece at x 3 that erases
        let mut eraser = piece(1, 3, 3.0);
        eraser.look.blend = Some(swf::BlendMode::Erase);
        let (mut anims, mut images) = staged(&dir, &[], vec![vec![piece(2, 1, 0.0), piece(2, 2, 6000.0), eraser]]);
        flatten(&mut anims, &mut images, &art, &dir, "t").unwrap();
        let row = &anims["a"].frames[&0];
        // the first square with the erased columns gone, the second as it is placed
        assert_eq!((row[0].drawn, row[0].world_tx), (crate::image_extractor::Drawn::Merged, 0.0));
        let px = image::open(dir.join(&images[&row[0].shape_id].png_path)).unwrap().to_rgba8();
        assert_eq!((px.width(), px.get_pixel(0, 5).0, px.get_pixel(5, 5).0, px.get_pixel(9, 5).0), (10, [255, 0, 0, 255], [0, 0, 0, 0], [255, 0, 0, 255]));
        assert_eq!((row[1].shape_id, row[1].world_tx), (2, 6000.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_bigger_than_a_picture_whose_look_has_to_be_drawn_is_drawn_coarser() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-coarse-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // picture 5 (5000 wide, green all over) placed under a colour transform to blue
        let mut tinted = piece(5, 1, 7.0);
        tinted.look.tint = Some([1.0, 0.0, 1.0, 0.0, 0.0, 200.0]);
        let (mut anims, mut images) = staged(&dir, &[(5, 5000, false, false)], vec![vec![tinted]]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let e = &anims["a"].frames[&0][0];
        // half as fine, placed twice the size, where the piece was
        assert_eq!((images[&e.shape_id].width, images[&e.shape_id].height), (2500, 5));
        assert_eq!((e.world_tx, e.world_a, e.world_d, e.world_sx), (7.0, 2.0, 2.0, 2.0));
        let px = image::open(dir.join(&images[&e.shape_id].png_path)).unwrap().to_rgba8();
        assert_eq!(px.get_pixel(1200, 2).0, [0, 0, 200, 255]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_filtered_piece_in_a_run_too_big_is_measured_by_what_its_filter_leaves() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-lit-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // picture 4 (5000 wide, covering its first ten columns) under a glow, and a piece beside it
        let mut lit = piece(4, 1, 0.0);
        lit.look.filters = vec![swf::Filter::GlowFilter(Box::new(swf::GlowFilter {
            color: swf::Color { r: 0, g: 255, b: 0, a: 255 },
            blur_x: swf::Fixed16::from_f64(4.0), blur_y: swf::Fixed16::from_f64(4.0),
            strength: swf::Fixed8::from_f64(1.0),
            flags: swf::GlowFilterFlags::COMPOSITE_SOURCE | swf::GlowFilterFlags::from_passes(1),
        }))];
        let (mut anims, mut images) = staged(&dir, &[(4, 5000, true, false)], vec![vec![lit, piece(1, 2, 30.0)]]);
        assert_eq!(flatten(&mut anims, &mut images, &art, &dir, "t").unwrap(), 1);
        let shown: Vec<&FrameImageEntry> = anims["a"].frames[&0].iter().filter(|e| !is_blank(e)).collect();
        assert_eq!(shown.len(), 1, "one picture of the two");
        let w = images[&shown[0].shape_id].width;
        assert!(w > 34 && w < 100, "the glow's spread and the piece beside it: {w}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sheared_placement_takes_a_free_id_once_the_ones_above_are_gone() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-skew-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        // two shears of the square, in a source whose pictures reach id 65533
        let sheared = |c: f64| FrameImageEntry { world_c: c, ..piece(2, 1, 0.0) };
        let (mut anims, mut images) = staged(&dir, &[], vec![vec![sheared(0.5)], vec![sheared(0.25)]]);
        let spare = images[&1].clone();
        images.insert(65533, ExtractedImage { bitmap_id: 65533, ..spare });
        assert_eq!(crate::image_extractor::prerender_skewed_frames(&mut anims, &mut images, &art, &dir.join("library/sprites"), "t"), 2);
        assert_eq!(anims["a"].frames.values().map(|r| r[0].shape_id).collect::<Vec<_>>(), vec![65534, 65532]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_s_key_is_spelled_the_same_as_ever() {
        // a picture's file is named by a hash of this text, part of which is how the compiler and
        // the swf reader print a look: if this fails after an upgrade of either, every flattened
        // picture of every project has been renamed
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill, clips: &Default::default() };
        let mut e = piece(2, 1, 10.5);
        e.alpha = 0.5;
        e.look.tint = Some([1.0, 0.5, 0.0, 0.0, -20.0, 255.0]);
        e.look.blend = Some(swf::BlendMode::Add);
        e.look.filters = vec![swf::Filter::BlurFilter(Box::new(swf::BlurFilter {
            blur_x: swf::Fixed16::from_f64(4.0), blur_y: swf::Fixed16::from_f64(2.5), flags: swf::BlurFilterFlags::from_passes(2),
        }))];
        assert_eq!(run_key(&[&piece(1, 1, 0.0), &e], &art).0, "1:3ff0000000000000,0,0,3ff0000000000000,0,0:4607182418800017408:Look { tint: None, blend: None, filters: [] }|\
             2:3ff0000000000000,0,0,3ff0000000000000,4025000000000000,0:4602678819172646912:Look { tint: Some([1.0, 0.5, 0.0, 0.0, -20.0, 255.0]), blend: Some(Add), \
             filters: [BlurFilter(BlurFilter { blur_x: 4.0, blur_y: 2.5, flags: BlurFilterFlags(0x10) })] }|");
    }

    #[test]
    fn jitter_takes_a_keyframe_a_frame() {
        let t: Vec<Pose> = (0..8).map(|i| p(if i % 2 == 0 { 0.0 } else { 5.0 }, i as f64, 0.0)).collect();
        assert!(keyframes_at(&t) * 2 > t.len());
    }
}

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
//!   picture and placement, so it can still hold and tween.
//!
//! The layers are then the runs and the fighter's pieces in depth order: the effects behind the
//! fighter, the fighter, and the effects in front of it.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::image_extractor::{AnimFrameImages, ExtractedImage, FrameImageEntry, ImageLocalMatrix, ImageSrc, Masking, ShapeToBitmapMap};

/// How finely a flattened picture is drawn, in its pixels per the source's: the source's own
/// (drawn finer, the pictures came out a third bigger for no gain at the size the game shows them).
const RES: f64 = 1.0;

/// What a piece's picture is and how it sits in the piece's own coordinates.
pub struct Art<'a> {
    pub shape_to_bitmap: &'a ShapeToBitmapMap,
    pub shape_pivot: &'a BTreeMap<u16, (f64, f64)>,
    pub shape_fill_scale: &'a BTreeMap<u16, crate::image_extractor::FillLinear>,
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
    let mut next_id: u16 = images.keys().copied().filter(|k| *k != u16::MAX).max().unwrap_or(0).max(59_999) + 1;
    let mut count = 0usize;
    let styled = anim_images.values().flat_map(|a| a.frames.values().flatten()).filter(|e| !e.look.is_plain()).count();
    if styled > 0 { log::info!("{styled} placement(s) drawn with their colour, blend or filters"); }

    // each animation's frames as their units (runs of pieces drawn together, and pieces kept as they are)
    let mut plans: Vec<BTreeMap<u16, Vec<(Masking, Vec<usize>)>>> = Vec::new();
    for anim in anim_images.values_mut() {
        let total = anim.frames.keys().max().map(|m| *m as u32 + 1).unwrap_or(0) as u16;
        if total == 0 { plans.push(BTreeMap::new()); continue }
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
                let Some(m) = masks.iter().find(|m| masked_by(m, e)) else { continue };
                // (the animation's own mask is over any mask inside a clip it places)
                if live { by[i] = true } else { e.under.insert(0, masks.iter().filter(|x| x.at == m.at).cloned().collect()) }
            }
            if !live { entries.retain(|e| e.clips.is_none()); by.truncate(entries.len()); }
            through.insert(*f, by);
        }
        // a frame of the fighter whose every piece is placed under one colour transform, and
        // nothing else a picture cannot say, shows it on the whole fighter: the transform comes off
        // the pieces and is kept as the frame's, so the fighter's own pictures keep the colours a
        // costume maps (baked in, they are colours no costume knows)
        for (f, entries) in anim.frames.iter_mut() {
            let shown: Vec<&FrameImageEntry> = entries.iter().filter(|e| !is_blank(e) && e.masks_at().is_none()).collect();
            let Some(t) = shown.first().and_then(|e| e.look.tint) else { continue };
            let alike = shown.iter().all(|e| e.look.tint == Some(t) && e.look.blend.is_none() && e.look.filters.is_empty());
            if !alike || !shown.iter().any(|e| own(e)) { continue }
            for e in entries.iter_mut() { e.look.tint = None; }
            anim.tints.insert(*f, t);
        }
        // each frame as its units, bottom to top: a run of effect art, a piece of the fighter, the
        // next run and so on (an empty run where two pieces of the fighter meet). the layers are the
        // units' places, so the art behind the fighter, the fighter and the art in front of it each
        // keep a layer of their own
        // a mask is a unit of its own too, and what it masks a run apart from what it does not
        let mut list: BTreeMap<u16, Vec<(Masking, Vec<usize>)>> = BTreeMap::new();
        for f in 0..total {
            let Some(entries) = anim.frames.get(&f) else { continue };
            let by = &through[&f];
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
            list.insert(f, units);
        }
        plans.push(list);
    }

    // every run to draw, once each, in the order first met (so the pictures' ids are the same every
    // build), drawn side by side
    let to_draw = |entries: &[FrameImageEntry], run: &[usize]| !run.is_empty()
        && !(run.len() == 1 && entries[run[0]].look.is_plain() && entries[run[0]].under.is_empty());
    let mut runs: Vec<(String, Vec<FrameImageEntry>)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (anim, list) in anim_images.values().zip(&plans) {
        for (f, units) in list {
            let entries = &anim.frames[f];
            for (_, run) in units.iter().filter(|(_, run)| to_draw(entries, run)) {
                let pieces: Vec<&FrameImageEntry> = run.iter().map(|i| &entries[*i]).collect();
                let (key, ..) = run_key(&pieces, art);
                if seen.insert(key.clone()) { runs.push((key, pieces.into_iter().cloned().collect())) }
            }
        }
    }
    let wanted: std::collections::BTreeSet<u16> = runs.iter().flat_map(|(_, p)| p.iter().chain(p.iter().flat_map(|e| e.under.iter().flatten())))
        .map(|e| art.bitmap_of(e)).collect();
    let decoded: HashMap<u16, Option<image::RgbaImage>> = {
        use rayon::prelude::*;
        wanted.into_par_iter().map(|b| (b, images.get(&b).and_then(|img| image::open(char_dir.join(&img.png_path)).ok()).map(|i| i.to_rgba8()))).collect()
    };
    let pictures: Vec<Option<Drawing>> = {
        use rayon::prelude::*;
        runs.par_iter().map(|(_, pieces)| draw_run(&pieces.iter().collect::<Vec<_>>(), art, images, &decoded)).collect()
    };
    // a picture drawn the same as one before it is that one, placed where this run puts it
    let mut drawn: HashMap<String, Option<(u16, String, f64, f64)>> = HashMap::new();
    let mut alike: HashMap<(u32, u32, u64), Vec<(u16, String, usize)>> = HashMap::new();
    for (i, ((key, pieces), pic)) in runs.iter().zip(&pictures).enumerate() {
        let Some(pic) = pic else { drawn.insert(key.clone(), None); continue };
        let first = art.transform(&pieces[0]);
        let (ox, oy) = (first[4].floor(), first[5].floor());
        let same = alike.entry((pic.w, pic.h, fnv(&pic.data))).or_default();
        let (id, sym) = match same.iter().find(|(.., j)| pictures[*j].as_ref().is_some_and(|q| q.data == pic.data)) {
            Some((id, sym, _)) => (*id, sym.clone()),
            None => {
                let sym = format!("{}_flat_{:016x}", crate::image_extractor::sanitize_name(char_name), fnv(key.as_bytes()));
                image::save_buffer(sprites.join(format!("{sym}.png")), &pic.data, pic.w, pic.h, image::ExtendedColorType::Rgba8)?;
                images.insert(next_id, ExtractedImage {
                    bitmap_id: next_id, symbol_name: sym.clone(), width: pic.w, height: pic.h,
                    png_path: format!("library/sprites/{sym}.png"), is_vector: true, linked: false,
                });
                same.push((next_id, sym.clone(), i));
                let id = next_id;
                next_id = next_id.checked_add(1).ok_or_else(|| anyhow::anyhow!("{char_name}: more flattened pictures than picture ids"))?;
                count += 1;
                (id, sym)
            }
        };
        drawn.insert(key.clone(), Some((id, sym, pic.x - ox, pic.y - oy)));
    }

    for (anim, list) in anim_images.values_mut().zip(plans) {
        if list.is_empty() { continue }
        let lanes = list.values().map(Vec::len).max().unwrap_or(1);
        let mut frames: BTreeMap<u16, Vec<FrameImageEntry>> = BTreeMap::new();
        let mut roles: BTreeMap<u16, Vec<Masking>> = BTreeMap::new();
        for (f, units) in &list {
            let entries = &anim.frames[f];
            let base = entries.first().map(|e| e.depth).unwrap_or(0);
            let mut row: Vec<FrameImageEntry> = (0..lanes).map(|_| blank(base)).collect();
            let mut role = vec![Masking::None; lanes];
            for (slot, (r, run)) in units.iter().enumerate() {
                role[slot] = *r;
                if run.is_empty() { continue }
                if !to_draw(entries, run) { row[slot] = entries[run[0]].clone(); continue }
                // a run of pieces: one picture, drawn once for every frame that places them alike
                let pieces: Vec<&FrameImageEntry> = run.iter().map(|i| &entries[*i]).collect();
                let (key, ox, oy) = run_key(&pieces, art);
                let hit = drawn.get(&key).cloned().flatten();
                let Some((id, sym, x, y)) = hit else { row[slot] = pieces[0].clone(); continue };
                let (x, y) = (x + ox, y + oy);
                let k = 1.0 / RES;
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

/// Draws a run of pieces into one picture, cut to the pixels it covers. None when nothing of it
/// can be drawn.
fn draw_run(
    pieces: &[&FrameImageEntry],
    art: &Art,
    images: &BTreeMap<u16, ExtractedImage>,
    decoded: &HashMap<u16, Option<image::RgbaImage>>,
) -> Option<Drawing> {
    let (canvas, x0, y0) = compose(pieces, art, images, decoded)?;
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
    Some(Drawing { data: out, w: cw, h: ch, x: x0 + l as f64 / RES, y: y0 + t as f64 / RES })
}

/// The pieces drawn together, in order, each through its own placement (premultiplied), and where
/// the picture's corner is in the world. None when nothing of it can be drawn.
fn compose(
    pieces: &[&FrameImageEntry],
    art: &Art,
    images: &BTreeMap<u16, ExtractedImage>,
    decoded: &HashMap<u16, Option<image::RgbaImage>>,
) -> Option<(tiny_skia::Pixmap, f64, f64)> {
    // each piece's picture as it looks placed: coloured, filtered, where its corner went, and the
    // masks it is drawn through (each one's pictures and where they went)
    type Placed = ([f64; 6], tiny_skia::Pixmap, f32, tiny_skia::BlendMode, Option<Vec<Vec<([f64; 6], tiny_skia::Pixmap)>>>);
    let mut placed: Vec<Placed> = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let premultiplied = |rgba: image::RgbaImage| -> Option<tiny_skia::Pixmap> {
        let (w, h) = rgba.dimensions();
        let mut data = rgba.into_raw();
        for px in data.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            for c in &mut px[..3] { *c = ((*c as u32 * a + 127) / 255) as u8; }
        }
        tiny_skia::IntSize::from_wh(w, h).and_then(|s| tiny_skia::Pixmap::from_vec(data, s))
    };
    // where a picture placed by `m` reaches: its left, top, right and bottom
    let reach = |m: &[f64; 6], w: f64, h: f64| [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].iter()
        .map(|(u, v)| (m[0] * u + m[2] * v + m[4], m[1] * u + m[3] * v + m[5]))
        .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(a, b, c, d), (x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)));
    for e in pieces.iter().filter(|e| !unseen(e)) {
        let bmp = art.bitmap_of(e);
        if !images.contains_key(&bmp) { continue }
        let Some(Some(rgba)) = decoded.get(&bmp) else { continue };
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
            let (out, dx, dy) = crate::swf_filter::apply(&rgba, &e.look.filters, sx, sy);
            // the filter grew the picture: its corner moved by (dx, dy) of its own pixels
            m[4] += m[0] * dx as f64 + m[2] * dy as f64;
            m[5] += m[1] * dx as f64 + m[3] * dy as f64;
            rgba = out;
        }
        let (w, h) = rgba.dimensions();
        let Some(pix) = premultiplied(rgba) else { continue };
        let mut at = reach(&m, w as f64, h as f64);
        // (only what the mask lets through is drawn, so the picture reaches no further than it)
        // (a mask of several pieces lets through what any of them covers; under several masks
        // only what every one of them lets through is drawn)
        let mask: Option<Vec<Vec<([f64; 6], tiny_skia::Pixmap)>>> = if e.under.is_empty() { None } else {
            let masks: Vec<Vec<([f64; 6], tiny_skia::Pixmap)>> = e.under.iter().map(|under| {
                let mut cover = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                let parts: Vec<([f64; 6], tiny_skia::Pixmap)> = under.iter().filter_map(|u| {
                    let bmp = art.bitmap_of(u);
                    images.get(&bmp)?;
                    let rgba = decoded.get(&bmp)?.clone()?;
                    let (w, h) = rgba.dimensions();
                    let mu = art.transform(u);
                    let r = reach(&mu, w as f64, h as f64);
                    cover = (cover.0.min(r.0), cover.1.min(r.1), cover.2.max(r.2), cover.3.max(r.3));
                    Some((mu, premultiplied(rgba)?))
                }).collect();
                at = (at.0.max(cover.0), at.1.max(cover.1), at.2.min(cover.2), at.3.min(cover.3));
                parts
            }).collect();
            masks.iter().all(|parts| !parts.is_empty()).then_some(masks)
        };
        // (a piece its mask lets nothing of through draws nothing)
        if !e.under.is_empty() && (mask.is_none() || at.0 >= at.2 || at.1 >= at.3) { continue }
        x0 = x0.min(at.0); y0 = y0.min(at.1); x1 = x1.max(at.2); y1 = y1.max(at.3);
        placed.push((m, pix, e.alpha as f32, blend_of(e.look.blend), mask));
    }
    if placed.is_empty() { return None }
    let (x0, y0) = (x0.floor(), y0.floor());
    let (w, h) = (((x1 - x0) * RES).ceil().max(1.0), ((y1 - y0) * RES).ceil().max(1.0));
    if w > 4096.0 || h > 4096.0 { return None }
    let mut canvas = tiny_skia::Pixmap::new(w as u32, h as u32)?;
    let on_canvas = |m: &[f64; 6]| {
        let r = RES as f32;
        tiny_skia::Transform::from_row(
            m[0] as f32 * r, m[1] as f32 * r, m[2] as f32 * r, m[3] as f32 * r,
            ((m[4] - x0) * RES) as f32, ((m[5] - y0) * RES) as f32)
    };
    for (m, pix, alpha, blend, mask) in &placed {
        let paint = tiny_skia::PixmapPaint { opacity: alpha.clamp(0.0, 1.0), blend_mode: *blend, quality: tiny_skia::FilterQuality::Bicubic };
        match mask {
            None => canvas.draw_pixmap(0, 0, pix.as_ref(), &paint, on_canvas(m), None),
            // drawn alone, then onto the rest through the mask's shape (a mask cuts by its shape,
            // not by how it is coloured)
            Some(masks) => {
                let Some(mut alone) = tiny_skia::Pixmap::new(w as u32, h as u32) else { continue };
                let plain = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
                alone.draw_pixmap(0, 0, pix.as_ref(), &plain, on_canvas(m), None);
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
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill };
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
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill };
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
    fn a_mask_inside_a_placed_clip_masks_only_that_clip_in_that_placement_in_a_project_kept_in_ssf2() {
        let dir = std::env::temp_dir().join(format!("peptide-flatten-nested-mask-{}", std::process::id()));
        let (s2b, piv, fill) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill };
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
        let art = Art { shape_to_bitmap: &s2b, shape_pivot: &piv, shape_fill_scale: &fill };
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

    #[test]
    fn jitter_takes_a_keyframe_a_frame() {
        let t: Vec<Pose> = (0..8).map(|i| p(if i % 2 == 0 { 0.0 } else { 5.0 }, i as f64, 0.0)).collect();
        assert!(keyframes_at(&t) * 2 > t.len());
    }
}

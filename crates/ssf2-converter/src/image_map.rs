//! which placement in a package each frame of a converted animation's pictures was read from, and
//! the way back. a project native to SSF2 keeps this from its import (`Kept`, in `source/images.json`),
//! and when it is published each image layer is compared with that, frame by frame: a picture moved,
//! turned or scaled goes back into the placement it came from, one swapped for another picture has
//! that placement show a shape painting the new one, one taken off a frame is taken off the clip
//! there, and one put on a frame (or a whole new image layer) is placed on the clip there. an opacity
//! changed goes into the colours of its placement. a change
//! made in the editor's space is carried back through everything the import did to the picture on
//! that frame, read off the frame itself: the clip placement, the shape's fill, and the pose the
//! import gave it. a conversion records while `record` is held.

use crate::box_map::{inverse, runs_now, symbol_on, then, Affine, Change, Opacity, Plan, Slot};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

/// a picture's pose as an IMAGE keyframe gives it: x, y, scale x, scale y, rotation
pub type Pose = [f64; 5];

const SAME: f64 = 0.005;

/// where an entity's layer keeps what Peptide reads of it that the format has no field for: a mask
/// layer (`"mask": true`) and a layer drawn through one (`"maskedBy"`, the mask layer's id). only a
/// project kept in SSF2 has masks; Fraymakers has none, so its conversions draw them into the art
pub const META: &str = "com.peptide.PeptideMetadata";

/// what a layer is to the masks of its animation, as its entity says
#[derive(Clone, Debug, PartialEq)]
pub enum Role { Plain, Mask, Masked(String) }

pub fn role_of(layer: &Value) -> Role {
    let m = &layer["pluginMetadata"][META];
    if m["mask"] == true { Role::Mask } else if let Some(by) = m["maskedBy"].as_str() { Role::Masked(by.to_string()) } else { Role::Plain }
}

fn one() -> usize { 1 }

/// one placement a frame's picture was read from: the clip, its frame (0-based), the depth, the
/// shape placed and its matrix there, and the shape's fill (the picture's pixels to the shape's space)
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Src {
    pub clip: u16,
    pub frame: u16,
    pub depth: u16,
    pub shape: u16,
    pub matrix: Affine,
    pub fill: Affine,
}

/// where a frame's picture stands among its clip's placements, for the masks: the clip, its frame
/// (0-based), the depth of the placement it is (the top one, for a picture of several), and the
/// last depth that placement masks, where it is a mask
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub clip: u16,
    pub frame: u16,
    pub depth: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clips: Option<u16>,
}

/// an image layer as the conversion made it: for each of its frames the placement it is, where it
/// is one placement of the animation's own clip on the frame it shows
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LayerRead {
    pub layer: String,
    pub frames: Vec<Option<Src>>,
    /// the frames the clip places nothing new on, holding what the frame before showed
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<usize>,
    /// the frames whose picture the import drew from several pieces, or from a piece with a look
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<Option<Stack>>,
    /// where a frame's piece stands in the clip it is a placement of, where that is a clip the
    /// animation places (its own stack, and its masks, are that clip's)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nest: Vec<Option<Stack>>,
    /// the merged frames whose pieces are each a placement of the clip's own: the picture's pixels
    /// to the clip's space, and the pieces. a picture drawn from them moves, turns or scales them
    /// all alike
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pieces: BTreeMap<usize, (Affine, Vec<Src>)>,
    /// the merged frames whose pieces are in clips of different spaces: each piece's own picture's
    /// pixels to its clip's space, in the order of its pieces
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub piece_at: BTreeMap<usize, Vec<Affine>>,
    /// the placement of the clip a frame's placement is in, where that clip is placed inside another
    /// of the package's clips (the placement a copy of it is placed by)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<Option<Stack>>,
    /// frames its clip was given to publish (`clip_length`) that show a clip inside it playing on
    #[serde(skip)]
    pub plays_on: Vec<usize>,
}

impl LayerRead {
    /// a layer showing one part of a clip on each of its frames (a projectile's or an effect's):
    /// the placement each is, where it stands on the clip shown (and the depths it masks there),
    /// and where it is a piece of a clip placed there, its place in that clip: the one its masking
    /// is at, else the one placing it. a part drawn anew (cut to a mask) is merged
    pub(crate) fn of_parts(layer: String, shown: &[Option<crate::image_extractor::Part>]) -> LayerRead {
        let stack = |l: &crate::image_extractor::Level| Stack { clip: l.clip, frame: l.frame, depth: l.depth, clips: l.clips };
        let inner = |p: &crate::image_extractor::Part| {
            let at = if p.mask != crate::image_extractor::Masking::None && p.level > 0 { p.level } else { p.path.len().checked_sub(1)? };
            (at > 0).then(|| stack(&p.path[at]))
        };
        LayerRead {
            layer,
            frames: shown.iter().map(|p| p.as_ref().and_then(|p| p.src())).collect(),
            merged: shown.iter().enumerate().filter(|(_, p)| p.as_ref().is_some_and(|p| p.src().is_none())).map(|(i, _)| i).collect(),
            stack: shown.iter().map(|p| p.as_ref().and_then(|p| p.path.first().map(stack))).collect(),
            nest: shown.iter().map(|p| p.as_ref().and_then(inner)).collect(),
            via: shown.iter().map(|p| p.as_ref().and_then(|p| p.path.len().checked_sub(2).map(|i| stack(&p.path[i])))).collect(),
            ..Default::default()
        }
    }
}

/// a shape of the package that paints a picture: its id and its fill
pub type Painter = (u16, Affine);

/// an image layer of a project as it was imported: as recorded, plus the animations it is on, the
/// engine frames to one of its recorded frames, and its picture (the image file's guid) and pose
/// on each engine frame then
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Kept {
    pub entity: String,
    pub anims: Vec<String>,
    #[serde(default = "one")]
    pub step: usize,
    pub read: LayerRead,
    pub was: Vec<Option<(String, Pose)>>,
    /// its picture's opacity on each engine frame then
    #[serde(default)]
    pub alpha: Vec<f64>,
    /// where the layer sat in its animation as imported, bottom first
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sits: Option<usize>,
}

/// what a project keeps of its import's pictures: its image layers, and the shape that paints each
/// of the package's pictures (by the picture's id)
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Images {
    pub layers: Vec<Kept>,
    pub painters: BTreeMap<u16, Painter>,
}

#[derive(Default)]
struct Seen { layers: Vec<LayerRead>, painters: BTreeMap<u16, Painter> }
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// recording until dropped; `take` gives what was recorded.
pub struct Guard;
impl Drop for Guard {
    fn drop(&mut self) { if let Ok(mut s) = SEEN.lock() { *s = None; } }
}

pub fn record() -> Guard {
    if let Ok(mut s) = SEEN.lock() { *s = Some(Seen::default()); }
    Guard
}

/// what was recorded so far, emptied: the layers, and the painters
pub fn take() -> (Vec<LayerRead>, BTreeMap<u16, Painter>) {
    SEEN.lock().ok().and_then(|mut s| s.as_mut().map(|s| (std::mem::take(&mut s.layers), std::mem::take(&mut s.painters)))).unwrap_or_default()
}

pub(crate) fn recording() -> bool { SEEN.lock().map(|s| s.is_some()).unwrap_or(false) }

pub(crate) fn seen(read: LayerRead) {
    if let Ok(mut s) = SEEN.lock() { if let Some(v) = s.as_mut() { v.layers.push(read); } }
}

/// a layer cut out of a recorded one: its frames `start..end` (a projectile label's own animation)
pub(crate) fn seen_cut(from: &str, layer: &str, start: u32, end: u32) {
    let (start, end) = (start as usize, end as usize);
    let Ok(mut s) = SEEN.lock() else { return };
    let Some(v) = s.as_mut() else { return };
    let Some(was) = v.layers.iter().find(|l| l.layer == from) else { return };
    let slice = |x: &[Option<Src>]| x.iter().skip(start).take(end.saturating_sub(start)).copied().collect::<Vec<_>>();
    let frames = slice(&was.frames);
    if frames.is_empty() { return }
    let within = |x: &[usize]| x.iter().filter(|&&i| i >= start && i < end).map(|i| i - start).collect::<Vec<_>>();
    let stacks = |x: &[Option<Stack>]| x.iter().skip(start).take(end.saturating_sub(start)).copied().collect::<Vec<_>>();
    let cut = LayerRead {
        layer: layer.to_string(), frames, held: within(&was.held), merged: within(&was.merged),
        stack: stacks(&was.stack), nest: stacks(&was.nest),
        pieces: was.pieces.iter().filter(|(i, _)| **i >= start && **i < end).map(|(i, p)| (i - start, p.clone())).collect(),
        piece_at: was.piece_at.iter().filter(|(i, _)| **i >= start && **i < end).map(|(i, p)| (i - start, p.clone())).collect(),
        via: stacks(&was.via), ..Default::default()
    };
    v.layers.push(cut);
}

/// a shape painting picture `bitmap`; the first one seen paints it, but a shape that paints it
/// as it is (its fill only moving it) is preferred
pub(crate) fn seen_painter(bitmap: u16, painter: Painter) {
    let plain = |f: &Affine| (f[0] - 1.0).abs() < 1e-9 && f[1].abs() < 1e-9 && f[2].abs() < 1e-9 && (f[3] - 1.0).abs() < 1e-9;
    if let Ok(mut s) = SEEN.lock() {
        if let Some(v) = s.as_mut() {
            match v.painters.get(&bitmap) {
                Some(was) if plain(&was.1) || !plain(&painter.1) => {}
                _ => { v.painters.insert(bitmap, painter); }
            }
        }
    }
}

/// the fill of a shape as the import reads it: the fill's linear part and the picture's corner
/// within the shape, in the picture's pixels (`fm_placement::image_placement`)
pub fn fill_of(linear: [f64; 4], pivot: (f64, f64)) -> Affine {
    let [a, b, c, d] = linear;
    [a, b, c, d, a * pivot.0 + c * pivot.1, b * pivot.0 + d * pivot.1]
}

/// the picture's pixels to the editor's space, as FrayTools draws a still frame of it
fn drawn(p: &Pose) -> Affine {
    let (sin, cos) = p[4].to_radians().sin_cos();
    [cos * p[2], sin * p[2], -sin * p[3], cos * p[3], p[0], p[1]]
}

fn same(a: &(String, Pose), b: &(String, Pose)) -> bool { a.0 == b.0 && a.1.iter().zip(&b.1).all(|(x, y)| (x - y).abs() < SAME) }

/// an entity with its layers and keyframes found by id
struct Ent<'a> { json: &'a Value, layers: HashMap<&'a str, &'a Value>, kfs: HashMap<&'a str, &'a Value>, syms: HashMap<&'a str, &'a Value> }

impl<'a> Ent<'a> {
    fn of(json: &'a Value) -> Ent<'a> {
        let by_id = |key: &str| -> HashMap<&'a str, &'a Value> { json[key].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
        Ent { json, layers: crate::box_map::layers_on(json, by_id("layers")), kfs: by_id("keyframes"), syms: by_id("symbols") }
    }

    /// the picture an image layer shows on each engine frame, and where, as long as the layer runs
    /// (a tween's frames where it puts them), and its opacity on each
    fn timeline(&self, layer: &str) -> (Vec<Option<(String, Pose)>>, Vec<f64>) {
        let mut out = (Vec::new(), Vec::new());
        let Some(l) = self.layers.get(layer) else { return out };
        let num = |s: &Value, k: &str| s[k].as_f64().unwrap_or(0.0);
        let kfs: Vec<&Value> = l["keyframes"].as_array().into_iter().flatten().filter_map(|k| self.kfs.get(k.as_str()?).copied()).collect();
        for (i, k) in kfs.iter().enumerate() {
            for j in 0..k["length"].as_u64().unwrap_or(1).max(1) {
                let s = symbol_on(&kfs, &self.syms, i, j, "IMAGE").filter(|s| s["imageAsset"].is_string());
                out.1.push(s.as_ref().and_then(|s| s["alpha"].as_f64()).unwrap_or(1.0));
                out.0.push(s.map(|s| (s["imageAsset"].as_str().unwrap_or_default().to_string(), [num(&s, "x"), num(&s, "y"), num(&s, "scaleX"), num(&s, "scaleY"), num(&s, "rotation")])));
            }
        }
        out
    }

    /// the animations a layer is on
    fn anims_of(&self, layer: &str) -> Vec<String> {
        self.json["animations"].as_array().into_iter().flatten()
            .filter(|a| a["layers"].as_array().is_some_and(|ls| ls.iter().any(|l| l == layer)))
            .filter_map(|a| a["name"].as_str().map(str::to_string)).collect()
    }
}

/// what a project keeps of its import's pictures: each image layer the conversion recorded, with
/// its picture on each of its frames as the project has it. `entities` are the project's entity
/// files (path within the project, contents) as the import leaves them.
pub fn keep(reads: &[LayerRead], painters: &BTreeMap<u16, Painter>, entities: &[(String, Value)]) -> Images {
    let by_layer: HashMap<&str, &LayerRead> = reads.iter().map(|r| (r.layer.as_str(), r)).collect();
    let mut layers = Vec::new();
    for (path, json) in entities {
        let e = Ent::of(json);
        for (id, l) in &e.layers {
            if l["type"] != "IMAGE" { continue }
            let (was, alpha) = e.timeline(id);
            let read = by_layer.get(id).map(|r| (*r).clone()).unwrap_or_else(|| LayerRead { layer: id.to_string(), ..Default::default() });
            // (a recorded frame is as many engine frames as the layer runs over the recorded ones)
            let step = if !read.frames.is_empty() && was.len().is_multiple_of(read.frames.len()) { was.len() / read.frames.len() } else { 1 };
            let sits = e.json["animations"].as_array().into_iter().flatten().find_map(|a| a["layers"].as_array()?.iter().position(|l| l == id));
            layers.push(Kept { entity: path.clone(), anims: e.anims_of(id), step, read, was, alpha, sits });
        }
    }
    layers.sort_by(|a, b| (&a.entity, &a.read.layer).cmp(&(&b.entity, &b.read.layer)));
    Images { layers, painters: painters.clone() }
}

/// the editor's space to a clip's on a frame, and that frame: read off a frame of the layer (or
/// of another layer of its animation) where the import placed a picture of the package
pub fn clip_space(src: &Src, was: &(String, Pose)) -> Option<Affine> {
    Some(then(&then(&src.matrix, &src.fill), &inverse(&drawn(&was.1))?))
}

/// each picture of the project that differs from how it was imported, frame by frame, as the
/// changes to the placements it goes back to. `painters` gives the shape that paints each picture
/// the project uses (by its image file's guid), the package's own and any put in for it.
/// frames of the editor that show one frame of the package's clip have to agree.
///
/// two edits that set one clip frame differently, reaching it through two placements of its clip
/// inside other clips, are both written: the placement the later one comes through places a copy of
/// the clip, which takes its edits (and every other frame shown through that placement). two that
/// reach it through one placement are one picture of the package, and said not written.
pub fn plan(kept: &Images, entities: &[(String, Value)], painters: &HashMap<String, Painter>, fresh: &[crate::box_map::Fresh]) -> Result<Plan> {
    // (the copies: by the placement that places one, and the clip it copies, the copy's id. an id
    // past any a package uses until it is written, where the package gives it one it has free)
    let mut forks: BTreeMap<(u16, u16, u16), u16> = BTreeMap::new();
    loop {
        let (mut plan, more) = plan_once(kept, entities, painters, &forks, fresh)?;
        let fresh: Vec<(u16, u16, u16)> = more.into_iter().filter(|f| !forks.contains_key(f)).collect();
        if fresh.is_empty() || forks.len() > 64 {
            for ((clip, depth, of), id) in &forks {
                if !plan.changes.contains(&Change::Copy { of: *of, id: *id, class: None }) { plan.changes.push(Change::Copy { of: *of, id: *id, class: None }); }
                plan.changes.push(Change::Point { clip: *clip, depth: *depth, from: *of, to: *id, frame: None });
                // (the copy is named by the animation whose edits went into it)
                let theirs = format!("clip {id} inside it changed, wherever it is placed");
                let at = plan.written.iter().find_map(|w| w.split_once(": ").filter(|(_, n)| *n == theirs).map(|(l, _)| l.to_string()));
                plan.written.retain(|w| !w.ends_with(&theirs));
                plan.written.push(format!("{}: clip {of} copied where clip {clip} places it at depth {depth}, and the copy changed", at.unwrap_or_default()));
            }
            plan.written.sort();
            plan.written.dedup();
            return Ok(plan)
        }
        for f in fresh { let id = u16::MAX - forks.len() as u16; forks.insert(f, id); }
    }
}

/// each animation's frames: where the clip has a frame of its own, the clip, its frame and the
/// editor's space to the clip's there
fn spaces_of(kept: &Images) -> HashMap<(&str, &str), BTreeMap<usize, (u16, u16, Affine)>> {
    let mut spaces: HashMap<(&str, &str), BTreeMap<usize, (u16, u16, Affine)>> = HashMap::new();
    for k in &kept.layers {
        for (r, s) in k.read.frames.iter().enumerate() {
            let (Some(s), Some(w)) = (s, k.was.get(r * k.step).cloned().flatten()) else { continue };
            if k.read.nest.get(r).is_some_and(Option::is_some) { continue }
            let Some(space) = clip_space(s, &w) else { continue };
            for a in &k.anims { spaces.entry((k.entity.as_str(), a.as_str())).or_default().entry(r * k.step).or_insert((s.clip, s.frame, space)); }
        }
    }
    // (a frame with no picture of the package's own is a frame of its clip all the same, where the
    // animation plays that clip straight through and draws it in one place)
    let mut runs: HashMap<(&str, &str), usize> = HashMap::new();
    for k in &kept.layers { for a in &k.anims { let n = runs.entry((k.entity.as_str(), a.as_str())).or_default(); *n = (*n).max(k.read.frames.len() * k.step); } }
    for (key, at) in &mut spaces {
        let step = kept.layers.iter().find(|k| k.entity == key.0 && k.anims.iter().any(|a| a == key.1)).map_or(1, |k| k.step.max(1));
        let Some((&i, &(clip, frame, space))) = at.first_key_value() else { continue };
        let Some(from) = (frame as usize).checked_sub(i / step) else { continue };
        if !at.iter().all(|(i, (c, f, s))| *c == clip && *f as usize == from + i / step && s.iter().zip(&space).all(|(a, b)| (a - b).abs() < 1e-3)) { continue }
        for i in (0..runs.get(key).copied().unwrap_or(0)).step_by(step) { at.entry(i).or_insert((clip, (from + i / step) as u16, space)); }
    }
    spaces
}

/// the same, for a box put on an animation with no box of the package. a frame with no picture of its own is where the
/// frame before it is
pub fn spots(kept: &Images) -> Vec<crate::box_map::Spot> {
    spaces_of(kept).into_iter().map(|((entity, anim), mut at)| {
        let mine: Vec<&Kept> = kept.layers.iter().filter(|k| k.entity == entity && k.anims.iter().any(|a| a == anim)).collect();
        let step = mine.first().map_or(1, |k| k.step.max(1));
        let runs = mine.iter().map(|k| k.read.frames.len() * k.step).max().unwrap_or(0);
        if let Some((from, clip)) = at.first_key_value().and_then(|(i, s)| Some(((s.1 as usize).checked_sub(i / step)?, s.0))) {
            if at.iter().all(|(i, s)| s.0 == clip && s.1 as usize == from + i / step) {
                for i in (0..runs).step_by(step) {
                    let Some(space) = at.range(..=i).next_back().or(at.first_key_value()).map(|(_, s)| s.2) else { continue };
                    at.entry(i).or_insert((clip, (from + i / step) as u16, space));
                }
            }
        }
        crate::box_map::Spot { entity: entity.into(), anim: anim.into(), layers: mine.iter().map(|k| k.read.layer.clone()).collect(), step, at }
    }).collect()
}

/// where a clip placed inside an animation's own clip has every picture shown through it changed alike on a
/// frame (mirrored with the whole animation, or moved together), what its placement takes there. by entity,
/// animation, engine frame and the placement's depth
fn lifts<'a>(kept: &'a Images, ents: &HashMap<&str, Ent>, spaces: &HashMap<(&'a str, &'a str), BTreeMap<usize, (u16, u16, Affine)>>) -> HashMap<(&'a str, &'a str, usize, u16), Affine> {
    let mut out = HashMap::new();
    for (&(entity, anim), at) in spaces {
        let Some(e) = ents.get(entity) else { continue };
        let on: Vec<(&Kept, Vec<Option<(String, Pose)>>)> = kept.layers.iter().filter(|k| k.entity == entity && k.anims.iter().any(|a| a == anim)).map(|k| (k, e.timeline(&k.read.layer).0)).collect();
        for i in 0..on.iter().map(|(k, _)| k.was.len()).max().unwrap_or(0) {
            // (by placement: the clip it places, and the matrix each picture through it would give it. none: not alike)
            let mut through: BTreeMap<u16, (u16, Option<Affine>)> = BTreeMap::new();
            let mut elsewhere: BTreeSet<u16> = BTreeSet::new();
            for (k, line) in &on {
                let step = k.step.max(1);
                let r = i / step;
                let Some(w) = k.was.get(i).cloned().flatten() else { continue };
                let src = k.read.frames.get(r).copied().flatten();
                let pieces = k.read.pieces.get(&r);
                let clips: BTreeSet<u16> = src.iter().map(|s| s.clip).chain(pieces.into_iter().flat_map(|(_, p)| p.iter().map(|s| s.clip))).collect();
                let Some(v) = k.read.via.get(r).copied().flatten() else { elsewhere.extend(clips); continue };
                // (pieces that are placements on the animation's own clip are moved there)
                if clips.iter().all(|c| *c == v.clip) { continue }
                // (a frame with no picture straight on the animation's clip is where the frames about it are, which agree)
                let (before, after) = (at.range(..=i - i % step).next_back(), at.range(i - i % step..).next());
                let own = before.or(after).zip(after.or(before)).filter(|((_, a), (_, b))| a.0 == v.clip && b.0 == v.clip && a.2.iter().zip(&b.2).all(|(x, y)| (x - y).abs() < 2e-2)).map(|((_, a), _)| a.2);
                let inner = match (src, pieces) {
                    (Some(s), _) => clip_space(&s, &w),
                    (None, Some((all, _))) => k.read.piece_at.get(&r).and_then(|p| p.first()).or(Some(all)).and_then(|a| Some(then(a, &inverse(&drawn(&w.1))?))),
                    _ => None,
                };
                let to = (|| {
                    let n = line.get(i).cloned().flatten().filter(|n| n.0 == w.0 && !same(n, &w))?;
                    Some(then(&own?, &then(&then(&drawn(&n.1), &inverse(&drawn(&w.1))?), &inverse(&inner?)?)))
                })().filter(|_| clips.len() == 1 && !clips.contains(&v.clip) && !k.read.held.contains(&r));
                let clip = clips.first().copied().unwrap_or_default();
                through.entry(v.depth).and_modify(|(c, was)| {
                    let alike = was.zip(to).is_some_and(|(a, b)| a.iter().zip(&b).enumerate().all(|(i, (x, y))| (x - y).abs() <= if i < 4 { 2e-3 } else { 5e-2 }));
                    if *c != clip || !alike { *was = None; }
                }).or_insert((clip, to));
            }
            for (depth, (clip, to)) in through { if let Some(m) = to.filter(|_| !elsewhere.contains(&clip)) { out.insert((entity, anim, i, depth), m); } }
        }
    }
    out
}

/// one plan with the copies `forks` made: the edits that come through a placement placing a copy
/// are the copy's. what it gives back too: the copies it wants made
fn plan_once(kept: &Images, entities: &[(String, Value)], painters: &HashMap<String, Painter>, forks: &BTreeMap<(u16, u16, u16), u16>, fresh: &[crate::box_map::Fresh]) -> Result<(Plan, BTreeSet<(u16, u16, u16)>)> {
    let copied;
    let kept = if forks.is_empty() { kept } else {
        let mut k = kept.clone();
        for l in &mut k.layers {
            let r = &mut l.read;
            for (i, v) in r.via.iter().enumerate() {
                let Some(v) = v else { continue };
                let Some(c) = r.frames.get(i).copied().flatten().map(|s| s.clip).or_else(|| r.nest.get(i).copied().flatten().map(|n| n.clip)) else { continue };
                let Some(&id) = forks.get(&(v.clip, v.depth, c)) else { continue };
                if let Some(Some(s)) = r.frames.get_mut(i) { s.clip = id; }
                if let Some(Some(n)) = r.nest.get_mut(i) { if n.clip == c { n.clip = id; } }
                if let Some(Some(n)) = r.stack.get_mut(i) { if n.clip == c { n.clip = id; } }
            }
        }
        copied = k;
        &copied
    };
    let mut wants_forks: BTreeSet<(u16, u16, u16)> = BTreeSet::new();
    let mut plan = Plan::default();
    // what each placement on each clip frame is set to, by which layer's frame, and whether that
    // frame was edited (a frame left as imported gives way to one that was)
    let mut set: BTreeMap<(u16, u16, String), (Option<Change>, String, bool, Option<Stack>)> = BTreeMap::new();
    let ents: HashMap<&str, Ent> = entities.iter().map(|(p, j)| (p.as_str(), Ent::of(j))).collect();
    let mut spaces = spaces_of(kept);
    for f in fresh {
        let at = spaces.entry((f.entity.as_str(), f.anim.as_str())).or_default();
        for i in 0..f.frames { at.entry(i * f.step).or_insert((f.clip, f.from + i as u16, f.space)); }
    }
    let lifted = lifts(kept, &ents, &spaces);
    let mut want = |key: (u16, u16, String), change: Option<Change>, by: String, edited: bool, via: Option<Stack>, plan: &mut Plan| {
        match set.get(&key) {
            Some((other, who, true, was)) if edited && !match (other, &change) { (Some(a), Some(b)) => a.alike(b), (a, b) => a == b } => match (via, was) {
                // (two engine frames of one frame of the clip: the package plays 30 frames a second)
                _ if by.rsplit_once(" frame ").zip(who.rsplit_once(" frame ")).is_some_and(|((a, n), (b, m))| a == b && n.parse::<i64>().ok().zip(m.parse::<i64>().ok()).is_some_and(|(n, m)| (n - m).abs() == 1)) =>
                    plan.not_written.push(format!("{by}: one frame of the package's clip with {who} (it plays 30 frames a second, each two of the editor's), set differently")),
                // (through another placement of the clip: that placement places a copy)
                (Some(v), Some(w)) if (v.clip, v.depth) != (w.clip, w.depth) => { wants_forks.insert((v.clip, v.depth, key.0)); }
                (Some(v), Some(w)) if v.frame != w.frame => plan.not_written.push(format!("{by}: shows clip {}'s frame {} with {who}, set differently, through one placement of it that shows it on both", key.0, key.1 + 1)),
                _ => plan.not_written.push(format!("{by}: shows one frame of the package's clip with {who}, set differently")),
            },
            Some((_, _, false, _)) if edited => {
                if let Some(c) = &change { plan.changes.push(c.clone()); }
                set.insert(key, (change, by, true, via));
            }
            Some(_) => {}
            None => {
                if let Some(c) = &change { plan.changes.push(c.clone()); }
                set.insert(key, (change, by, edited, via));
            }
        }
    };
    let mut layers_done = std::collections::BTreeSet::new();
    let mut shorter: BTreeMap<String, usize> = BTreeMap::new();
    // each picture placed anew: its entity, its layer, the clip and its frame, the engine frame
    let mut placed: Vec<(String, String, u16, u16, usize)> = Vec::new();
    for k in &kept.layers {
        layers_done.insert((k.entity.as_str(), k.read.layer.as_str()));
        let Some(e) = ents.get(k.entity.as_str()) else { continue };
        // (on no animation as it was imported, nor now)
        if k.anims.is_empty() && !e.layers.contains_key(k.read.layer.as_str()) { continue }
        let label = format!("{} {}", k.entity, k.anims.first().map(String::as_str).or_else(|| e.layers.get(k.read.layer.as_str())?["name"].as_str()).unwrap_or(&k.read.layer));
        let beside = kept.layers.iter().filter(|o| o.entity == k.entity && o.anims.iter().any(|a| k.anims.contains(a))).map(|o| o.read.layer.clone());
        let Some(runs) = runs_now(e.json, &e.layers, &e.kfs, &k.read.layer, &k.anims, beside) else {
            // (a layer the package has nothing of was the conversion's own)
            let said = format!("{label}: the animation taken out, and it stays in the package");
            if !k.read.frames.is_empty() && !plan.not_written.contains(&said) { plan.not_written.push(said); }
            continue
        };
        let (line, alpha) = e.timeline(&k.read.layer);
        // (an opacity now and as imported, where it differs)
        let faded = |i: usize| -> Option<(f64, f64)> {
            let (now, was) = (*alpha.get(i)?, if k.alpha.is_empty() { return None } else { k.alpha.get(i).copied().unwrap_or(1.0) });
            (line.get(i)?.is_some() && (now - was).abs() >= SAME).then_some((now, was))
        };
        let (mut changed, mut unfaded) = (BTreeSet::new(), 0);
        // the clips the animation places that its edits are written into (every place they show)
        let mut inside: BTreeSet<u16> = BTreeSet::new();
        let step = k.step.max(1);
        let edited_at = |i: usize| match (line.get(i).cloned().flatten(), k.was.get(i).cloned().flatten()) { (Some(n), Some(w)) => !same(&n, &w), (None, None) => false, _ => true };
        for i in 0..line.len().max(k.was.len()) {
            let (now, was) = (line.get(i).cloned().flatten(), k.was.get(i).cloned().flatten());
            let edited = edited_at(i);
            let by = format!("{label} frame {}", i + 1);
            // (an engine frame inside one recorded frame is that frame of the package's clip too: left as
            // imported, it goes with the frame it starts on; edited, it is written there, as any other
            // frame showing that frame of the clip)
            if i % step != 0 && !edited && faded(i).is_none() { continue }
            // (the animation ends before this frame, and the package's clip does not)
            if now.is_none() && i >= runs {
                if was.is_some() && !k.read.frames.is_empty() { shorter.entry(label.clone()).or_insert(runs); }
                continue
            }
            if k.read.plays_on.contains(&(i / step)) { continue }
            let src = k.read.frames.get(i / step).copied().flatten();
            if let (Some((to, from)), Some(_)) = (faded(i), &was) {
                let nested = k.read.nest.get(i / step).is_some_and(Option::is_some);
                // (what it was imported at is the opacity of its own placement, times those of the clips it is in.
                // drawn from one piece, it has that piece's opacity in it, and drawn from several, no one of them has it)
                let at = match (src, k.read.pieces.get(&(i / step)).map(|(_, p)| p.as_slice())) {
                    (Some(s), _) if !nested => Some((s, Opacity::To(to))),
                    (Some(s), _) if from >= SAME => Some((s, Opacity::Times(to / from))),
                    (None, Some([s])) if from >= SAME => Some((*s, Opacity::Times(to / from))),
                    _ => None,
                };
                match at {
                    Some((s, to)) => {
                        want((s.clip, s.frame, format!("a{}", s.depth)), Some(Change::Fade { clip: s.clip, at: Slot::Depth(s.depth), frame: s.frame, to }), by.clone(), true, k.read.via.get(i / step).copied().flatten(), &mut plan);
                        changed.insert(i);
                        if nested { inside.insert(s.clip); }
                    }
                    None => unfaded += 1,
                }
            }
            // (every picture shown through one placement of a clip changed alike: that placement is moved, and
            // the clip is as it was)
            if let (true, Some(v)) = (edited, k.read.via.get(i / step).copied().flatten()) {
                if let Some(matrix) = k.anims.iter().find_map(|a| lifted.get(&(k.entity.as_str(), a.as_str(), i, v.depth))) {
                    want((v.clip, v.frame, format!("d{}", v.depth)), Some(Change::Move { clip: v.clip, depth: v.depth, frame: v.frame, matrix: *matrix }), by.clone(), true, None, &mut plan);
                    let held = src.into_iter().chain(k.read.pieces.get(&(i / step)).into_iter().flat_map(|(_, p)| p.iter().copied()));
                    for s in held { want((s.clip, s.frame, format!("d{}", s.depth)), None, by.clone(), true, Some(v), &mut plan); }
                    changed.insert(i);
                    continue
                }
            }
            match (src, &was) {
                // a placement of the package's own on this frame: it moves, swaps, goes, or stays
                (Some(s), Some(w)) => {
                    let key = (s.clip, s.frame, format!("d{}", s.depth));
                    let Some(space) = clip_space(&s, w) else { continue };
                    let change = match &now {
                        None => Some(Change::Gone { clip: s.clip, depth: s.depth, frame: s.frame }),
                        Some(n) if edited => {
                            let (shape, fill) = if n.0 == w.0 { (s.shape, s.fill) } else {
                                match painters.get(&n.0) { Some(p) => *p, None => { plan.not_written.push(format!("{by}: a picture the package has no shape for")); continue } }
                            };
                            let Some(unfill) = inverse(&fill) else { continue };
                            let matrix = then(&space, &then(&drawn(&n.1), &unfill));
                            Some(if shape == s.shape { Change::Move { clip: s.clip, depth: s.depth, frame: s.frame, matrix } } else { Change::Swap { clip: s.clip, depth: s.depth, frame: s.frame, shape, matrix } })
                        }
                        Some(_) => None,
                    };
                    if change.is_some() { changed.insert(i); }
                    if change.is_some() && k.read.nest.get(i / step).is_some_and(Option::is_some) { inside.insert(s.clip); }
                    want(key, change, by, edited, k.read.via.get(i / step).copied().flatten(), &mut plan);
                }
                // nothing here before: a picture put on is placed on the clip, as this layer's own
                (None, None) if edited => {
                    let Some(n) = &now else { continue };
                    let Some(&(clip, frame, space)) = k.anims.iter().find_map(|a| spaces.get(&(k.entity.as_str(), a.as_str()))?.get(&(i - i % step))) else {
                        plan.not_written.push(format!("{by}: a frame the package's clip has no frame of its own for"));
                        continue
                    };
                    let Some(&(shape, fill)) = painters.get(&n.0) else { plan.not_written.push(format!("{by}: a picture the package has no shape for")); continue };
                    let Some(unfill) = inverse(&fill) else { continue };
                    let matrix = then(&space, &then(&drawn(&n.1), &unfill));
                    want((clip, frame, k.read.layer.to_string()), Some(Change::Add { clip, chain: k.read.layer.clone(), frame, shape, name: String::new(), matrix }), by.clone(), true, None, &mut plan);
                    let to = alpha.get(i).copied().unwrap_or(1.0);
                    if 1.0 - to >= SAME { want((clip, frame, format!("a{}", k.read.layer)), Some(Change::Fade { clip, at: Slot::Chain(k.read.layer.clone()), frame, to: Opacity::To(to) }), by, true, None, &mut plan); }
                    placed.push((k.entity.clone(), k.read.layer.clone(), clip, frame, i));
                    changed.insert(i);
                }
                (_, _) if edited && k.read.held.contains(&(i / step)) => plan.not_written.push(format!("{by}: held over from a frame before, where the package's clip places nothing new")),
                // a picture drawn from several pieces: moved, turned or scaled, every piece goes alike; taken off, every one goes
                (None, Some(w)) if edited && k.read.pieces.contains_key(&(i / step)) => {
                    let (at, pieces) = &k.read.pieces[&(i / step)];
                    // (each piece's picture's pixels to its clip's space)
                    let at_of = |j: usize| k.read.piece_at.get(&(i / step)).and_then(|v| v.get(j)).copied().unwrap_or(*at);
                    let moved = match &now {
                        None => Some(pieces.iter().map(|p| Change::Gone { clip: p.clip, depth: p.depth, frame: p.frame }).collect::<Vec<_>>()),
                        Some(n) if n.0 == w.0 => pieces.iter().enumerate().map(|(j, p)| {
                            // (the picture's pixels to the clip, as placed now, after as placed then)
                            let at = at_of(j);
                            let space = then(&at, &inverse(&drawn(&w.1))?);
                            let by = then(&space, &then(&drawn(&n.1), &inverse(&at)?));
                            Some(Change::Move { clip: p.clip, depth: p.depth, frame: p.frame, matrix: then(&by, &p.matrix) })
                        }).collect(),
                        // another picture: the first piece's placement shows it, and the rest go
                        Some(n) => match (painters.get(&n.0), inverse(&drawn(&w.1))) {
                            (Some(&(shape, fill)), Some(undrawn)) => inverse(&fill).map(|unfill| {
                                let space = then(&at_of(0), &undrawn);
                                let first = pieces[0];
                                std::iter::once(Change::Swap { clip: first.clip, depth: first.depth, frame: first.frame, shape, matrix: then(&space, &then(&drawn(&n.1), &unfill)) })
                                    .chain(pieces[1..].iter().map(|p| Change::Gone { clip: p.clip, depth: p.depth, frame: p.frame })).collect()
                            }),
                            _ => None,
                        },
                    };
                    match moved {
                        Some(list) => {
                            let own = k.read.stack.get(i / step).copied().flatten().map(|s| s.clip);
                            inside.extend(pieces.iter().map(|p| p.clip).filter(|c| Some(*c) != own));
                            for c in list {
                                let (Change::Move { clip, depth, frame, .. } | Change::Swap { clip, depth, frame, .. } | Change::Gone { clip, depth, frame }) = c else { continue };
                                want((clip, frame, format!("d{depth}")), Some(c), by.clone(), true, None, &mut plan);
                            }
                            changed.insert(i);
                        }
                        None => plan.not_written.push(format!("{by}: a picture the package has no shape for")),
                    }
                }
                (_, _) if edited && k.read.merged.contains(&(i / step)) => plan.not_written.push(format!("{by}: a picture the import drew from several of the package's pieces")),
                (_, _) if edited => plan.not_written.push(format!("{by}: a picture the import drew anew from the package's (a skew), which no placement shows as it is")),
                _ => {}
            }
        }
        if unfaded > 0 { plan.not_written.push(format!("{label}: the opacity of {unfaded} picture frame(s), which no one placement of the package has")); }
        if !changed.is_empty() { plan.written.push(format!("{label}: {} picture frame(s)", changed.len())); }
        for clip in inside { plan.written.push(format!("{label}: clip {clip} inside it changed, wherever it is placed")); }
    }
    for (label, runs) in shorter { plan.not_written.push(format!("{label}: now {runs} frame(s), but the package's clip is longer, with its pictures past them as they were")); }
    // image layers the import did not make: placed on the clip their animation shows
    for (path, e) in &ents {
        for (id, l) in &e.layers {
            if l["type"] != "IMAGE" || layers_done.contains(&(*path, *id)) { continue }
            let anims = e.anims_of(id);
            let label = format!("{path} {} {}", anims.first().map(String::as_str).unwrap_or(""), l["name"].as_str().unwrap_or(id));
            let mut added = 0;
            let (line, alpha) = e.timeline(id);

            for (i, n) in line.iter().enumerate() {
                let Some(n) = n else { continue };
                let by = format!("{label} frame {}", i + 1);
                // (an engine frame inside one of the clip's frames is that frame: showing what the frame it
                // starts on shows, it is written with that one)
                let Some((j, &(clip, frame, space))) = (0..=i).rev().find_map(|j| Some((j, anims.iter().find_map(|a| spaces.get(&(*path, a.as_str()))?.get(&j))?))) else {
                    plan.not_written.push(format!("{by}: a frame the package's clip has no frame of its own for"));
                    continue
                };
                if j != i && line.get(j) == Some(&Some(n.clone())) && alpha[j] == alpha[i] { continue }
                let Some(&(shape, fill)) = painters.get(&n.0) else { plan.not_written.push(format!("{by}: a picture the package has no shape for")); continue };
                let Some(unfill) = inverse(&fill) else { continue };
                let matrix = then(&space, &then(&drawn(&n.1), &unfill));
                want((clip, frame, id.to_string()), Some(Change::Add { clip, chain: id.to_string(), frame, shape, name: String::new(), matrix }), by.clone(), true, None, &mut plan);
                if 1.0 - alpha[i] >= SAME { want((clip, frame, format!("a{id}")), Some(Change::Fade { clip, at: Slot::Chain(id.to_string()), frame, to: Opacity::To(alpha[i]) }), by, true, None, &mut plan); }
                placed.push((path.to_string(), id.to_string(), clip, frame, i));
                added += 1;
            }
            if added > 0 { plan.written.push(format!("{label}: added, {added} frame(s)")); }
        }
    }
    stacking(kept, &ents, &placed, &mut |key, change, by, plan: &mut Plan| want(key, change, by, true, None, plan), &mut plan);
    plan.written.sort();
    plan.written.dedup();
    Ok((plan, wants_forks))
}

/// the placements of each clip frame stacked as the project stacks its layers, and masking as its
/// mask layers do: a placement of a layer made a mask masks the placements of the layers in its
/// group on that frame, one no longer a mask masks nothing. a clip frame whose placements the layers
/// stack differently from the package's depths is stacked again, its depths handed out anew.
fn stacking(kept: &Images, ents: &HashMap<&str, Ent>, placed: &[(String, String, u16, u16, usize)], want: &mut impl FnMut((u16, u16, String), Option<Change>, String, &mut Plan), plan: &mut Plan) {
    // a placement on a clip frame: where its layer sits in its animation, the placement, the layer, the
    // depths it masked in the package, the frame said for a message, and whether the layer's mask (or
    // the lack of one) is this clip's: a piece of a clip the animation places stands among the
    // animation's clip's placements where that clip is placed, and masks among its own clip's
    struct At { idx: usize, was: Option<usize>, slot: Slot, layer: String, clips: Option<u16>, by: String, here: bool }
    let sits = |e: &Ent, layer: &str| e.json["animations"].as_array().into_iter().flatten().find_map(|a| {
        let i = a["layers"].as_array()?.iter().position(|l| l == layer)?;
        Some((a["name"].as_str().unwrap_or("").to_string(), i))
    });
    // (by clip frame, entity, animation, and the placement of the animation's clip a piece of a clip it
    // places comes through: a clip placed twice stacks and masks inside each placement apart)
    let mut frames: BTreeMap<(u16, u16, String, String, Option<(u16, u16, u16)>), Vec<At>> = BTreeMap::new();
    for k in &kept.layers {
        let Some(e) = ents.get(k.entity.as_str()) else { continue };
        let Some((anim, idx)) = sits(e, &k.read.layer) else { continue };
        // (a project kept before the import's order was: the slot the import made the layer for, its id
        // being made from the fighter, the animation and the slot)
        let was = k.sits.or_else(|| {
            let id = e.json["id"].as_str()?;
            k.anims.iter().find_map(|a| (0..256).find(|s| crate::uuid_gen::det_uuid(&format!("{id}::layer_image_{a}_{s}")) == k.read.layer))
        });
        // (a picture drawn from several pieces stacks each piece where its layer sits)
        let inside = |r: usize| k.read.nest.get(r).is_some_and(Option::is_some);
        let outer_mask = |r: usize| k.read.stack.get(r).copied().flatten().is_some_and(|s| s.clips.is_some());
        let via = |r: usize| k.read.stack.get(r).copied().flatten().map(|s| (s.clip, s.frame, s.depth));
        let pieces = k.read.pieces.iter().flat_map(|(r, (_, ps))| ps.iter().map(move |p| (*r, p.clip, p.frame, p.depth, None, true, None)));
        let one = k.read.stack.iter().enumerate().filter_map(|(r, s)| s.as_ref().map(|s| (r, s.clip, s.frame, s.depth, s.clips, !inside(r) || s.clips.is_some(), None)));
        let nested = k.read.nest.iter().enumerate().filter_map(|(r, s)| s.as_ref().map(|s| (r, s.clip, s.frame, s.depth, s.clips, !outer_mask(r), via(r))));
        for (r, clip, frame, depth, clips, here, via) in one.chain(nested).chain(pieces) {
            let list = frames.entry((clip, frame, k.entity.clone(), anim.clone(), via)).or_default();
            if list.iter().any(|a| a.layer == k.read.layer && a.slot == Slot::Depth(depth)) { continue }
            list.push(At { idx, was, slot: Slot::Depth(depth), layer: k.read.layer.clone(), clips, by: format!("{} {anim} frame {}", k.entity, r * k.step.max(1) + 1), here });
        }
    }
    for (path, id, clip, frame, i) in placed {
        let Some(e) = ents.get(path.as_str()) else { continue };
        let Some((anim, idx)) = sits(e, id) else { continue };
        let list = frames.entry((*clip, *frame, path.clone(), anim.clone(), None)).or_default();
        if list.iter().any(|a| a.layer == *id) { continue }
        list.push(At { idx, was: None, slot: Slot::Chain(id.clone()), layer: id.clone(), clips: None, by: format!("{path} {anim} frame {}", i + 1), here: true });
    }
    // what a layer is to the masks: a layer drawn through one that is no mask is drawn plain
    let role = |path: &str, layer: &str| -> Role {
        let Some(e) = ents.get(path) else { return Role::Plain };
        match e.layers.get(layer).map(|l| role_of(l)) {
            Some(Role::Masked(m)) if e.layers.get(m.as_str()).is_some_and(|l| role_of(l) == Role::Mask) => Role::Masked(m),
            Some(Role::Mask) => Role::Mask,
            _ => Role::Plain,
        }
    };
    for list in frames.values_mut() { list.sort_by_key(|a| a.idx); }
    // a mask whose group is not the one the package gives it, on a frame: the mask and its group hold
    // their place among the frame's other layers
    let regrouped = |path: &str, list: &[At]| -> BTreeSet<Slot> {
        let mut out = BTreeSet::new();
        for m in list.iter().filter(|m| m.here && role(path, &m.layer) == Role::Mask) {
            let group: BTreeSet<&Slot> = list.iter().filter(|b| role(path, &b.layer) == Role::Masked(m.layer.clone())).map(|b| &b.slot).collect();
            let had: BTreeSet<&Slot> = match (&m.slot, m.clips) {
                (Slot::Depth(d), Some(c)) => list.iter().filter(|b| matches!(b.slot, Slot::Depth(x) if x > *d && x <= c)).map(|b| &b.slot).collect(),
                _ => BTreeSet::new(),
            };
            if group != had { out.insert(m.slot.clone()); out.extend(group.into_iter().cloned()); }
        }
        out
    };
    // what the layers want of each clip's stacking: a placement under another where the project stacks the
    // pair the other way from the import, where one of them is new, or where one holds a regrouped mask's
    // place; any other pair keeps the order the package gives it. by clip, then frame: (under, over, frame said)
    let mut pairs: BTreeMap<u16, BTreeMap<u16, Vec<(Slot, Slot, String)>>> = BTreeMap::new();
    for ((clip, frame, path, ..), list) in &frames {
        let held = regrouped(path, list);
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                if a.slot == b.slot || a.layer == b.layer { continue }
                let swapped = matches!((a.was, b.was), (Some(x), Some(y)) if x > y);
                let new = matches!(a.slot, Slot::Chain(_)) || matches!(b.slot, Slot::Chain(_));
                if swapped || new || held.contains(&a.slot) || held.contains(&b.slot) {
                    pairs.entry(*clip).or_default().entry(*frame).or_default().push((a.slot.clone(), b.slot.clone(), b.by.clone()));
                }
            }
        }
    }
    // the slots bottom first, as stacked under these pairs (in the package's order where they say nothing)
    let stack = |slots: &BTreeSet<Slot>, pairs: &BTreeSet<(Slot, Slot)>| -> Option<Vec<Slot>> {
        let mut over: HashMap<&Slot, Vec<&Slot>> = HashMap::new();
        let mut under_n: BTreeMap<&Slot, usize> = slots.iter().map(|s| (s, 0)).collect();
        for (a, b) in pairs { over.entry(a).or_default().push(b); *under_n.entry(b).or_default() += 1; }
        let mut ready: BTreeSet<&Slot> = under_n.iter().filter(|(_, n)| **n == 0).map(|(s, _)| *s).collect();
        let mut stacked = Vec::new();
        while let Some(s) = ready.pop_first() {
            stacked.push(s.clone());
            for o in over.get(s).into_iter().flatten() { let n = under_n.get_mut(o)?; *n -= 1; if *n == 0 { ready.insert(o); } }
        }
        (stacked.len() == under_n.len()).then_some(stacked)
    };
    // each clip's frames in stretches that stack alike, the next starting where a frame wants the other way
    // round: the rank of each slot on each frame
    let mut rank: HashMap<(u16, u16, Slot), usize> = HashMap::new();
    let mut round: BTreeSet<(u16, u16)> = BTreeSet::new();
    let mut restacked: BTreeMap<String, BTreeSet<u16>> = BTreeMap::new();
    for (clip, by_frame) in &pairs {
        let slots: BTreeSet<Slot> = frames.iter().filter(|(k, _)| k.0 == *clip).flat_map(|(_, l)| l.iter().map(|a| a.slot.clone())).collect();
        let mut stretch: (Vec<u16>, BTreeSet<(Slot, Slot)>) = (Vec::new(), BTreeSet::new());
        let mut done: Vec<(Vec<u16>, Vec<Slot>)> = Vec::new();
        for (frame, ps) in by_frame {
            let mine: BTreeSet<(Slot, Slot)> = ps.iter().map(|(a, b, _)| (a.clone(), b.clone())).collect();
            if stack(&slots, &mine).is_none() {
                round.insert((*clip, *frame));
                plan.not_written.push(format!("{}: its layers stack one way in one animation and another way in another, on one frame of the package", ps[0].2));
                continue
            }
            let both: BTreeSet<(Slot, Slot)> = stretch.1.union(&mine).cloned().collect();
            if stack(&slots, &both).is_some() { stretch.0.push(*frame); stretch.1 = both; continue }
            let order = stack(&slots, &stretch.1).expect("a stretch that stacked");
            done.push((std::mem::take(&mut stretch.0), order));
            stretch = (vec![*frame], mine);
        }
        let order = stack(&slots, &stretch.1).expect("a stretch that stacked");
        done.push((stretch.0, order));
        // (a frame with no pairs stacks as the stretch it falls in)
        let starts: Vec<u16> = done.iter().map(|(fs, _)| fs.first().copied().unwrap_or(0)).collect();
        let frames_of: BTreeSet<u16> = frames.keys().filter(|k| k.0 == *clip).map(|k| k.1).collect();
        for f in frames_of {
            let i = starts.iter().rposition(|s| *s <= f).unwrap_or(0);
            for (r, s) in done[i].1.iter().enumerate() { rank.insert((*clip, f, s.clone()), r); }
        }
        for (frame, ps) in by_frame {
            if round.contains(&(*clip, *frame)) { continue }
            for (a, b, by) in ps {
                want((*clip, *frame, format!("o{a:?}<{b:?}")), Some(Change::Order { clip: *clip, frame: *frame, slots: vec![a.clone(), b.clone()] }), by.clone(), plan);
                restacked.entry(by.rsplit_once(" frame ").map(|(l, _)| l.to_string()).unwrap_or_default()).or_default().insert(*frame);
            }
        }
    }
    for (label, n) in restacked { plan.written.push(format!("{label}: {} frame(s) restacked", n.len())); }
    // (each frame's placements as the package will stack them)
    for ((clip, frame, ..), list) in frames.iter_mut() { list.sort_by_key(|a| rank.get(&(*clip, *frame, a.slot.clone())).copied().unwrap_or(a.idx)); }
    let mut masked_n: BTreeMap<String, usize> = BTreeMap::new();
    // (a clip the animation places, its masks set: every place it shows has them)
    let mut inside: BTreeSet<(String, u16)> = BTreeSet::new();
    for ((clip, frame, path, _, via), list) in &frames {
        for (p, a) in list.iter().enumerate() {
            if !a.here { continue }
            let label = a.by.rsplit_once(" frame ").map(|(l, _)| l.to_string()).unwrap_or_default();
            let to = match role(path, &a.layer) {
                Role::Mask => {
                    let mine = |b: &At| role(path, &b.layer) == Role::Masked(a.layer.clone());
                    let n = list[p + 1..].iter().take_while(|b| mine(b)).count();
                    if list[..p].iter().any(mine) || list[p + 1 + n..].iter().any(mine) || round.contains(&(*clip, *frame)) {
                        plan.not_written.push(format!("{}: a mask whose group has a layer of another in it", a.by));
                        continue
                    }
                    let group: Vec<&Slot> = list[p + 1..p + 1 + n].iter().map(|b| &b.slot).collect();
                    // (a placement masks all it draws: a clip's, every piece of it, on whichever layer)
                    if list.iter().any(|b| b.layer != a.layer && !mine(b) && group.contains(&&b.slot)) {
                        plan.not_written.push(format!("{}: a mask over a placement a layer outside its group draws from too", a.by));
                        continue
                    }
                    // (the package's own mask, masking what it did: nothing to write)
                    if let (Slot::Depth(d), Some(c)) = (&a.slot, a.clips) {
                        let had: BTreeSet<&Slot> = list.iter().filter(|b| matches!(b.slot, Slot::Depth(x) if x > *d && x <= c)).map(|b| &b.slot).collect();
                        if group.iter().copied().collect::<BTreeSet<_>>() == had { continue }
                    }
                    Some(list[p + n].slot.clone())
                }
                _ if a.clips.is_some() => None,
                _ => continue,
            };
            want((*clip, *frame, format!("c{:?}", a.slot)), Some(Change::Clip { clip: *clip, at: a.slot.clone(), frame: *frame, to }), a.by.clone(), plan);
            if via.is_some() { inside.insert((label.clone(), *clip)); }
            *masked_n.entry(label).or_default() += 1;
        }
    }
    for (label, n) in masked_n { plan.written.push(format!("{label}: {n} mask frame(s)")); }
    for (label, c) in inside { plan.written.push(format!("{label}: clip {c} inside it changed, wherever it is placed")); }
}

/// every picture (by its image file's guid) the project shows where it differs from the import:
/// on a frame of an image layer that changed, or on an image layer the import did not make
pub fn pictures_edited_in(kept: &Images, entities: &[(String, Value)]) -> std::collections::BTreeSet<String> {
    let was: HashMap<(&str, &str), &Kept> = kept.layers.iter().map(|k| ((k.entity.as_str(), k.read.layer.as_str()), k)).collect();
    let mut out = std::collections::BTreeSet::new();
    for (path, json) in entities {
        let e = Ent::of(json);
        for (id, l) in &e.layers {
            if l["type"] != "IMAGE" { continue }
            let (line, _) = e.timeline(id);
            let before = was.get(&(path.as_str(), *id));
            for (i, now) in line.into_iter().enumerate() {
                let Some(now) = now else { continue };
                if before.and_then(|k| k.was.get(i).cloned().flatten()).is_some_and(|w| w.0 == now.0) { continue }
                out.insert(now.0);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// an entity with one image layer, its keyframes one frame each
    fn entity(frames: &[Option<(&str, Pose)>]) -> Value {
        let mut kfs = Vec::new();
        let mut syms = Vec::new();
        let mut ids = Vec::new();
        for (i, f) in frames.iter().enumerate() {
            let sym = f.map(|(g, p)| {
                syms.push(json!({ "$id": format!("s{i}"), "imageAsset": g, "x": p[0], "y": p[1], "scaleX": p[2], "scaleY": p[3], "rotation": p[4], "alpha": 1.0, "pivotX": 0.0, "pivotY": 0.0 }));
                format!("s{i}")
            });
            kfs.push(json!({ "$id": format!("k{i}"), "length": 1, "symbol": sym, "tweened": false }));
            ids.push(format!("k{i}"));
        }
        json!({ "animations": [{ "name": "stand", "layers": ["L"] }], "layers": [{ "$id": "L", "type": "IMAGE", "keyframes": ids }], "keyframes": kfs, "symbols": syms })
    }

    #[test]
    fn a_moved_picture_moves_its_placement_and_a_swapped_one_swaps_its_shape() {
        // the clip places shape 7 at (10, 20) doubled; the import drew it at the fighter's scale 1.1, shifted
        let src = |frame| Some(Src { clip: 5, frame, depth: 3, shape: 7, matrix: [2.0, 0.0, 0.0, 2.0, 10.0, 20.0], fill: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        let at = |m: &Affine| -> Pose { [m[4] * 1.1 + 1.0, m[5] * 1.1, m[0] * 1.1, m[3] * 1.1, 0.0] };
        let was = at(&[2.0, 0.0, 0.0, 2.0, 10.0, 20.0]);
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: "L".into(), frames: vec![src(0), src(1), src(2)], ..Default::default() },
            was: vec![Some(("a".into(), was)); 3] }], painters: BTreeMap::new() };
        let moved = at(&[2.0, 0.0, 0.0, 2.0, 30.0, 20.0]);
        let now = entity(&[Some(("a", moved)), Some(("b", was)), None]);
        let painters = HashMap::from([("b".to_string(), (9u16, [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]))]);
        let p = plan(&kept, &[("e".into(), now)], &painters, &[]).unwrap();
        let close = |a: &Affine, b: &Affine| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        match &p.changes[0] { Change::Move { frame: 0, depth: 3, matrix, .. } => assert!(close(matrix, &[2.0, 0.0, 0.0, 2.0, 30.0, 20.0]), "{matrix:?}"), c => panic!("{c:?}") }
        // (shape 9 paints its picture at half size, so it is placed at twice the scale)
        match &p.changes[1] { Change::Swap { frame: 1, shape: 9, matrix, .. } => assert!(close(matrix, &[4.0, 0.0, 0.0, 4.0, 10.0, 20.0]), "{matrix:?}"), c => panic!("{c:?}") }
        assert!(matches!(p.changes[2], Change::Gone { frame: 2, depth: 3, .. }));
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
    }

    /// layer L showing picture `a` where it was imported, on each of `n` frames of clip 5
    fn still(n: u16) -> Images {
        let src = |frame| Some(Src { clip: 5, frame, depth: 3, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![1.0; n as usize],
            read: LayerRead { layer: "L".into(), frames: (0..n).map(src).collect(), ..Default::default() }, was: vec![Some(("a".into(), [0.0, 0.0, 1.0, 1.0, 0.0])); n as usize] }], painters: BTreeMap::new() }
    }

    #[test]
    fn an_eased_tween_is_written_where_the_editor_shows_it_on_each_frame() {
        let mut e = entity(&[Some(("a", [0.0, 0.0, 1.0, 1.0, 0.0])), Some(("a", [8.0, 0.0, 1.0, 1.0, 0.0]))]);
        e["keyframes"][0]["length"] = json!(4);
        e["keyframes"][0]["tweened"] = json!(true);
        e["keyframes"][0]["tweenType"] = json!("EASE_IN_QUAD");
        let xs = |e: &Value| -> Vec<(u16, f64)> {
            plan(&still(5), &[("e".into(), e.clone())], &HashMap::new(), &[]).unwrap().changes.iter().map(|c| match c { Change::Move { frame, matrix, .. } => (*frame, matrix[4]), c => panic!("{c:?}") }).collect()
        };
        assert_eq!(xs(&e), vec![(1, 0.5), (2, 2.0), (3, 4.5), (4, 8.0)]);
        e["keyframes"][0]["pluginMetadata"] = json!({ META: { "tweenStep": 2 } });
        assert_eq!(xs(&e), vec![(2, 2.0), (3, 2.0), (4, 8.0)]);
    }

    #[test]
    fn an_animation_cut_short_or_taken_out_is_said_not_written() {
        let at = |n: usize| entity(&vec![Some(("a", [0.0, 0.0, 1.0, 1.0, 0.0])); n]);
        let run = |e: Value| plan(&still(4), &[("e".into(), e)], &HashMap::new(), &[]).unwrap();
        assert!(run(at(4)).not_written.is_empty());
        let p = run(at(2));
        assert!(p.changes.is_empty() && p.not_written.len() == 1 && p.not_written[0].contains("now 2 frame(s)"), "{p:?}");
        let mut e = at(4);
        e["animations"] = json!([]);
        let p = run(e);
        assert!(p.changes.is_empty() && p.not_written.len() == 1 && p.not_written[0].contains("taken out"), "{p:?}");
    }

    #[test]
    fn an_opacity_goes_to_the_placement_a_picture_is_drawn_by() {
        let mut faded = entity(&[Some(("a", [0.0, 0.0, 1.0, 1.0, 0.0])), Some(("a", [0.0, 0.0, 1.0, 1.0, 0.0]))]);
        faded["symbols"][0]["alpha"] = json!(0.3);
        let run = |k: &Images| plan(k, &[("e".into(), faded.clone())], &HashMap::new(), &[]).unwrap();
        let fade = |clip, depth, to| Change::Fade { clip, at: Slot::Depth(depth), frame: 0, to };
        // the clip's own: at what the editor says
        let p = run(&still(2));
        assert_eq!((p.changes, p.not_written.len(), &p.written[..]), (vec![fade(5, 3, Opacity::To(0.3))], 0, &["e stand: 1 picture frame(s)".to_string()][..]));
        // one of a clip placed there, imported at 0.6 with the clip's own fade in it: half what it was
        let mut nested = still(2);
        let l = &mut nested.layers[0];
        l.alpha[0] = 0.6;
        l.read.nest = vec![Some(Stack { clip: 5, frame: 0, depth: 3, clips: None }); 2];
        assert_eq!(run(&nested).changes, vec![fade(5, 3, Opacity::Times(0.5))]);
        // drawn from one piece, which has a look of its own; from two, neither has the picture's opacity
        let mut merged = still(2);
        let l = &mut merged.layers[0];
        let piece = l.read.frames[0].take().unwrap();
        l.read.merged = vec![0];
        l.read.pieces = BTreeMap::from([(0, (piece.matrix, vec![piece]))]);
        assert_eq!(run(&merged).changes, vec![fade(5, 3, Opacity::Times(0.3))]);
        merged.layers[0].read.pieces = BTreeMap::from([(0, (piece.matrix, vec![piece, Src { depth: 4, ..piece }]))]);
        let p = run(&merged);
        assert!(p.changes.is_empty() && p.written.is_empty() && p.not_written.len() == 1 && p.not_written[0].contains("the opacity of 1 picture"), "{p:?}");
    }

    #[test]
    fn a_layer_made_a_mask_masks_the_layers_drawn_through_it_and_no_other() {
        // three layers of one clip frame: depths 2, 4 and 6
        let src = |depth, clips| Some(Stack { clip: 5, frame: 0, depth, clips });
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = |clips: Option<u16>| Images { layers: ["A", "B", "C"].iter().zip([2u16, 4, 6]).map(|(l, d)| Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: Some(d as usize), alpha: vec![],
            read: LayerRead { layer: l.to_string(), stack: vec![src(d, if d == 2 { clips } else { None })], ..Default::default() }, was: vec![Some(("a".into(), was))] }).collect(), painters: BTreeMap::new() };
        let entity = |roles: [Value; 3]| {
            let mut e = json!({ "animations": [{ "name": "stand", "layers": ["A", "B", "C"] }], "layers": [], "keyframes": [], "symbols": [] });
            for (i, (l, r)) in ["A", "B", "C"].iter().zip(roles).enumerate() {
                e["layers"].as_array_mut().unwrap().push(json!({ "$id": l, "type": "IMAGE", "keyframes": [format!("k{i}")], "pluginMetadata": { META: r } }));
                e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("k{i}"), "length": 1, "symbol": format!("s{i}"), "tweened": false }));
                e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("s{i}"), "imageAsset": "a", "x": 0.0, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0, "alpha": 1.0, "pivotX": 0.0, "pivotY": 0.0 }));
            }
            e
        };
        let d = |s: &Slot| match s { Slot::Depth(d) => *d, Slot::Chain(_) => 0 };
        let clips = |p: &Plan| p.changes.iter().filter_map(|c| match c { Change::Clip { at, to, .. } => Some((d(at), to.as_ref().map(d))), _ => None }).collect::<Vec<_>>();
        // A made a mask over B: it masks depth 4 and not 6
        let p = plan(&kept(None), &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A" }), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert_eq!(clips(&p), vec![(2, Some(4))]);
        // over C as well: through 6
        let p = plan(&kept(None), &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A" }), json!({ "maskedBy": "A" })]))], &HashMap::new(), &[]).unwrap();
        assert_eq!(clips(&p), vec![(2, Some(6))]);
        // over C and not B: B sits between, so it is said, not written
        let p = plan(&kept(None), &[("e".into(), entity([json!({ "mask": true }), json!({}), json!({ "maskedBy": "A" })]))], &HashMap::new(), &[]).unwrap();
        assert!(clips(&p).is_empty() && p.not_written.len() == 1, "{:?}", p.not_written);
        // the package's own mask, as it was: nothing to write; no longer a mask: masks nothing
        let p = plan(&kept(Some(4)), &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A" }), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert!(p.changes.is_empty(), "{:?}", p.changes);
        let p = plan(&kept(Some(4)), &[("e".into(), entity([json!({}), json!({}), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert_eq!(clips(&p), vec![(2, None)]);
        // C put in A's group over B, as the editor stacks a group: the frame is stacked again, A masking C
        let mut e = entity([json!({ "mask": true }), json!({}), json!({ "maskedBy": "A" })]);
        e["animations"][0]["layers"] = json!(["A", "C", "B"]);
        let p = plan(&kept(None), &[("e".into(), e)], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert!(p.changes.contains(&Change::Order { clip: 5, frame: 0, slots: vec![Slot::Depth(6), Slot::Depth(4)] }), "{:?}", p.changes);
        assert_eq!(clips(&p), vec![(2, Some(6))]);
    }

    #[test]
    fn a_mask_inside_a_clip_the_animation_places_is_written_into_that_clip() {
        // three layers of clip 9, which the animation's clip 5 places at depth 3: its depths 1, 2 and 3
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = |clips: Option<u16>| Images { layers: ["A", "B", "C"].iter().zip([1u16, 2, 3]).map(|(l, d)| Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: Some(d as usize), alpha: vec![],
            read: LayerRead { layer: l.to_string(), stack: vec![Some(Stack { clip: 5, frame: 0, depth: 3, clips: None })],
                nest: vec![Some(Stack { clip: 9, frame: 0, depth: d, clips: if d == 1 { clips } else { None } })], ..Default::default() }, was: vec![Some(("a".into(), was))] }).collect(), painters: BTreeMap::new() };
        let entity = |roles: [Value; 3]| {
            let mut e = json!({ "animations": [{ "name": "stand", "layers": ["A", "B", "C"] }], "layers": [], "keyframes": [], "symbols": [] });
            for (i, (l, r)) in ["A", "B", "C"].iter().zip(roles).enumerate() {
                e["layers"].as_array_mut().unwrap().push(json!({ "$id": l, "type": "IMAGE", "keyframes": [format!("k{i}")], "pluginMetadata": { META: r } }));
                e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("k{i}"), "length": 1, "symbol": format!("s{i}"), "tweened": false }));
                e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("s{i}"), "imageAsset": "a", "x": 0.0, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0, "alpha": 1.0, "pivotX": 0.0, "pivotY": 0.0 }));
            }
            e
        };
        let clips = |p: &Plan| p.changes.iter().filter_map(|c| match c { Change::Clip { clip, at: Slot::Depth(d), to, .. } => Some((*clip, *d, to.as_ref().map(|t| match t { Slot::Depth(d) => *d, Slot::Chain(_) => 0 }))), _ => None }).collect::<Vec<_>>();
        // A made a mask over B: clip 9's depth 1 masks through its depth 2, and clip 5 is left alone
        let p = plan(&kept(None), &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A" }), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(clips(&p), vec![(9, 1, Some(2))]);
        // clip 9's own mask, as it was: nothing to write; no longer a mask: masks nothing
        let p = plan(&kept(Some(2)), &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A" }), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert!(p.changes.is_empty(), "{:?}", p.changes);
        let p = plan(&kept(Some(2)), &[("e".into(), entity([json!({}), json!({}), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert_eq!(clips(&p), vec![(9, 1, None)]);
    }

    #[test]
    fn a_piece_of_a_clip_the_animation_places_moves_inside_that_clip() {
        // clip 9's depth 2 places shape 7 at x 4; clip 5 places clip 9 at x 10, so the editor drew it at 14
        let plain = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let src = Some(Src { clip: 9, frame: 0, depth: 2, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 4.0, 0.0], fill: plain });
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: "L".into(), frames: vec![src], stack: vec![Some(Stack { clip: 5, frame: 0, depth: 3, clips: None })],
                nest: vec![Some(Stack { clip: 9, frame: 0, depth: 2, clips: None })], ..Default::default() },
            was: vec![Some(("a".into(), [14.0, 0.0, 1.0, 1.0, 0.0]))] }], painters: BTreeMap::new() };
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", [20.0, 0.0, 1.0, 1.0, 0.0]))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Move { clip: 9, depth: 2, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 0.0] }]);
        assert!(p.written.iter().any(|w| w.contains("clip 9 inside it changed")), "{:?}", p.written);
    }

    #[test]
    fn a_picture_drawn_from_several_pieces_moves_every_piece_alike() {
        // layer P is one placement of clip 5 (depth 2), which gives the frame's space; M is a picture
        // the import drew from the pieces at depths 3 and 4
        let plain = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let piece = |depth, x| Src { clip: 5, frame: 0, depth, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, x, 0.0], fill: plain };
        let pose: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        // (the picture's pixels are the clip's: drawn where it was imported, by `pose`)
        let kept = Images { layers: vec![
            Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![], was: vec![Some(("m".into(), pose))],
                read: LayerRead { layer: "M".into(), frames: vec![None], merged: vec![0], pieces: BTreeMap::from([(0, (plain, vec![piece(3, 5.0), piece(4, 9.0)]))]), ..Default::default() } },
            Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![], was: vec![Some(("p".into(), pose))],
                read: LayerRead { layer: "P".into(), frames: vec![Some(piece(2, 0.0))], ..Default::default() } },
        ], painters: BTreeMap::new() };
        let e = |mx: f64| json!({ "animations": [{ "name": "stand", "layers": ["P", "M"] }],
            "layers": [{ "$id": "P", "type": "IMAGE", "keyframes": ["kp"] }, { "$id": "M", "type": "IMAGE", "keyframes": ["km"] }],
            "keyframes": [{ "$id": "kp", "length": 1, "symbol": "sp", "tweened": false }, { "$id": "km", "length": 1, "symbol": "sm", "tweened": false }],
            "symbols": [{ "$id": "sp", "imageAsset": "p", "x": 0.0, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0 },
                        { "$id": "sm", "imageAsset": "m", "x": mx, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0 }] });
        let p = plan(&kept, &[("e".into(), e(10.0))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        let moves: Vec<(u16, f64)> = p.changes.iter().filter_map(|c| match c { Change::Move { depth, matrix, .. } => Some((*depth, matrix[4])), _ => None }).collect();
        assert_eq!(moves.len(), 2, "{:?}", p.changes);
        assert!(moves.iter().any(|(d, x)| *d == 3 && (x - 15.0).abs() < 1e-6) && moves.iter().any(|(d, x)| *d == 4 && (x - 19.0).abs() < 1e-6), "{moves:?}");
        assert!(plan(&kept, &[("e".into(), e(0.0))], &HashMap::new(), &[]).unwrap().changes.is_empty());
        // drawn as another picture: the first piece's placement shows it where the picture is, the other goes
        let mut j = e(0.0);
        j["symbols"][1]["imageAsset"] = json!("x");
        let p = plan(&kept, &[("e".into(), j)], &HashMap::from([("x".to_string(), (9u16, plain))]), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Swap { clip: 5, depth: 3, frame: 0, shape: 9, matrix: plain }, Change::Gone { clip: 5, depth: 4, frame: 0 }]);
    }

    #[test]
    fn a_skewed_picture_the_import_redrew_moves_the_placement_it_was_drawn_from() {
        // clip 5's depth 3 places shape 7 skewed; the import drew it anew, unskewed, at (3, 4), so its
        // pixels go to the shape's space through the skew undone
        let skew = [1.0, 0.0, 0.5, 1.0, 0.0, 0.0];
        let fill = then(&inverse(&skew).unwrap(), &[1.0, 0.0, 0.0, 1.0, 3.0, 4.0]);
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: "L".into(), frames: vec![Some(Src { clip: 5, frame: 0, depth: 3, shape: 7, matrix: skew, fill })], ..Default::default() },
            was: vec![Some(("a".into(), [3.0, 4.0, 1.0, 1.0, 0.0]))] }], painters: BTreeMap::new() };
        assert!(plan(&kept, &[("e".into(), entity(&[Some(("a", [3.0, 4.0, 1.0, 1.0, 0.0]))]))], &HashMap::new(), &[]).unwrap().changes.is_empty());
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", [13.0, 4.0, 1.0, 1.0, 0.0]))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        let [Change::Move { clip: 5, depth: 3, matrix, .. }] = p.changes.as_slice() else { panic!("{:?}", p.changes) };
        assert!(matrix.iter().zip([1.0, 0.0, 0.5, 1.0, 10.0, 0.0]).all(|(a, b)| (a - b).abs() < 1e-9), "{matrix:?}");
    }

    #[test]
    fn a_picture_drawn_from_pieces_in_two_clips_moves_each_in_its_own_clip() {
        // the import drew picture L from clip 5's depth 3 and clip 9's depth 1, the second at twice the scale
        let plain = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let piece = |clip, depth| Src { clip, frame: 0, depth, shape: 7, matrix: plain, fill: plain };
        let pose: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![], was: vec![Some(("m".into(), pose))],
            read: LayerRead { layer: "L".into(), frames: vec![None], merged: vec![0], pieces: BTreeMap::from([(0, (plain, vec![piece(5, 3), piece(9, 1)]))]),
                piece_at: BTreeMap::from([(0, vec![plain, [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]])]), ..Default::default() } }], painters: BTreeMap::new() };
        let p = plan(&kept, &[("e".into(), entity(&[Some(("m", [10.0, 0.0, 1.0, 1.0, 0.0]))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        let moves: Vec<(u16, f64)> = p.changes.iter().filter_map(|c| match c { Change::Move { clip, matrix, .. } => Some((*clip, matrix[4])), _ => None }).collect();
        assert_eq!(moves, vec![(5, 10.0), (9, 20.0)]);
    }

    #[test]
    fn a_clip_placed_twice_masks_inside_each_placement_apart() {
        // clip 5 places clip 9 at depths 3 and 8; clip 9's depth 1 masks its depth 2. each placement is
        // shown on layers of its own: A1 B1 C1 and A2 B2 C2 (clip 9's depths 1, 2 and 3)
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let names = ["A1", "B1", "C1", "A2", "B2", "C2"];
        let kept = Images { layers: names.iter().enumerate().map(|(i, l)| { let d = (i % 3) as u16 + 1; Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: Some(i), alpha: vec![],
            read: LayerRead { layer: l.to_string(), stack: vec![Some(Stack { clip: 5, frame: 0, depth: if i < 3 { 3 } else { 8 }, clips: None })],
                nest: vec![Some(Stack { clip: 9, frame: 0, depth: d, clips: (d == 1).then_some(2) })], ..Default::default() }, was: vec![Some(("a".into(), was))] } }).collect(), painters: BTreeMap::new() };
        let entity = |roles: [Value; 6]| {
            let mut e = json!({ "animations": [{ "name": "stand", "layers": names }], "layers": [], "keyframes": [], "symbols": [] });
            for (i, (l, r)) in names.iter().zip(roles).enumerate() {
                e["layers"].as_array_mut().unwrap().push(json!({ "$id": l, "type": "IMAGE", "keyframes": [format!("k{i}")], "pluginMetadata": { META: r } }));
                e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("k{i}"), "length": 1, "symbol": format!("s{i}"), "tweened": false }));
                e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("s{i}"), "imageAsset": "a", "x": 0.0, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0, "alpha": 1.0, "pivotX": 0.0, "pivotY": 0.0 }));
            }
            e
        };
        let p = plan(&kept, &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A1" }), json!({}), json!({ "mask": true }), json!({ "maskedBy": "A2" }), json!({})]))], &HashMap::new(), &[]).unwrap();
        assert!(p.changes.is_empty() && p.not_written.is_empty(), "{:?} {:?}", p.changes, p.not_written);
        // both placements' masks over clip 9's depths 2 and 3
        let p = plan(&kept, &[("e".into(), entity([json!({ "mask": true }), json!({ "maskedBy": "A1" }), json!({ "maskedBy": "A1" }), json!({ "mask": true }), json!({ "maskedBy": "A2" }), json!({ "maskedBy": "A2" })]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert!(p.changes.contains(&Change::Clip { clip: 9, at: Slot::Depth(1), frame: 0, to: Some(Slot::Depth(3)) }), "{:?}", p.changes);
        assert!(p.written.iter().any(|w| w.contains("clip 9 inside it changed")), "{:?}", p.written);
    }

    #[test]
    fn a_clip_frame_two_placements_show_set_two_ways_gives_the_second_a_copy() {
        // clip 9's depth 2 places shape 7 at x 4. layer G shows it through clip 5 (the ground move,
        // placing clip 9 at depth 3), layer A through clip 6 (the air move, at depth 1)
        let plain = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let src = Some(Src { clip: 9, frame: 0, depth: 2, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 4.0, 0.0], fill: plain });
        let layer = |l: &str, anim: &str, at: (u16, u16)| Kept { entity: "e".into(), anims: vec![anim.into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: l.into(), frames: vec![src], stack: vec![Some(Stack { clip: at.0, frame: 0, depth: at.1, clips: None })],
                nest: vec![Some(Stack { clip: 9, frame: 0, depth: 2, clips: None })], via: vec![Some(Stack { clip: at.0, frame: 0, depth: at.1, clips: None })], ..Default::default() },
            was: vec![Some(("a".into(), [4.0, 0.0, 1.0, 1.0, 0.0]))] };
        let kept = Images { layers: vec![layer("G", "ground", (5, 3)), layer("A", "air", (6, 1))], painters: BTreeMap::new() };
        let e = |g: f64, a: f64| json!({ "animations": [{ "name": "ground", "layers": ["G"] }, { "name": "air", "layers": ["A"] }],
            "layers": [{ "$id": "G", "type": "IMAGE", "keyframes": ["kg"] }, { "$id": "A", "type": "IMAGE", "keyframes": ["ka"] }],
            "keyframes": [{ "$id": "kg", "length": 1, "symbol": "sg", "tweened": false }, { "$id": "ka", "length": 1, "symbol": "sa", "tweened": false }],
            "symbols": [{ "$id": "sg", "imageAsset": "a", "x": g, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0 },
                        { "$id": "sa", "imageAsset": "a", "x": a, "y": 0.0, "scaleX": 1.0, "scaleY": 1.0, "rotation": 0.0 }] });
        // one edited: written into clip 9, which the other shows as well
        let p = plan(&kept, &[("e".into(), e(10.0, 4.0))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Move { clip: 9, depth: 2, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 0.0] }]);
        // both, two ways: clip 6 places a copy of clip 9, which takes the air move's edit
        let p = plan(&kept, &[("e".into(), e(10.0, 20.0))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        let copy = u16::MAX;
        for c in [Change::Move { clip: 9, depth: 2, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 0.0] }, Change::Move { clip: copy, depth: 2, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 20.0, 0.0] },
                  Change::Copy { of: 9, id: copy, class: None }, Change::Point { clip: 6, depth: 1, from: 9, to: copy, frame: None }] {
            assert!(p.changes.contains(&c), "{c:?} not in {:?}", p.changes);
        }
        assert!(p.written.iter().any(|w| w == "e air: clip 9 copied where clip 6 places it at depth 1, and the copy changed"), "{:?}", p.written);
        assert!(!p.written.iter().any(|w| w.contains(&copy.to_string())), "{:?}", p.written);
        // through one placement of the clip (one clip 5 places on two of its frames): the package draws it once for both
        let mut one = kept.clone();
        one.layers[1].read.via = vec![Some(Stack { clip: 5, frame: 4, depth: 3, clips: None })];
        let p = plan(&one, &[("e".into(), e(10.0, 20.0))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.iter().any(|w| w.contains("through one placement of it")), "{:?}", p.not_written);
        assert!(!p.changes.iter().any(|c| matches!(c, Change::Copy { .. })), "{:?}", p.changes);
    }

    #[test]
    fn a_clip_inside_an_animation_mirrored_whole_has_its_placement_mirrored() {
        // clip 5 places a picture of its own at depth 1, and clip 9 at depth 3, at x 10 on its first frame and
        // x 30 on its second. clip 9 has one frame, of two pictures: at x 4 and x 8
        let at = |x| [1.0, 0.0, 0.0, 1.0, x, 0.0];
        let src = |clip, frame, depth, x| Some(Src { clip, frame, depth, shape: 7, matrix: at(x), fill: at(0.0) });
        let via = |frame| Some(Stack { clip: 5, frame, depth: 3, clips: None });
        let layer = |l: &str, frames: Vec<Option<Src>>, inside: bool, xs: [f64; 2]| Kept { entity: "e".into(), anims: vec!["win".into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: l.into(), via: if inside { vec![via(0), via(1)] } else { vec![] }, nest: if inside { frames.iter().map(|s| s.map(|s| Stack { clip: 9, frame: 0, depth: s.depth, clips: None })).collect() } else { vec![] }, frames, ..Default::default() },
            was: xs.iter().map(|x| Some(("a".into(), [*x, 0.0, 1.0, 1.0, 0.0]))).collect() };
        let kept = Images { layers: vec![layer("O", vec![src(5, 0, 1, 0.0), None], false, [0.0, 0.0]),
            layer("A", vec![src(9, 0, 1, 4.0); 2], true, [14.0, 34.0]), layer("B", vec![src(9, 0, 2, 8.0); 2], true, [18.0, 38.0])], painters: BTreeMap::new() };
        let e = |poses: [[(f64, f64); 2]; 3]| {
            let mut e = json!({ "animations": [{ "name": "win", "layers": ["O", "A", "B"] }], "layers": [], "keyframes": [], "symbols": [] });
            for (l, ps) in ["O", "A", "B"].iter().zip(poses) {
                e["layers"].as_array_mut().unwrap().push(json!({ "$id": l, "type": "IMAGE", "keyframes": [format!("{l}0"), format!("{l}1")] }));
                for (i, (x, sx)) in ps.iter().enumerate() {
                    e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("{l}{i}"), "length": 1, "symbol": format!("s{l}{i}"), "tweened": false }));
                    e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("s{l}{i}"), "imageAsset": "a", "x": x, "y": 0.0, "scaleX": sx, "scaleY": 1.0, "rotation": 0.0 }));
                }
            }
            e
        };
        let own = [(0.0, 1.0); 2];
        let p = plan(&kept, &[("e".into(), e([own, [(-14.0, -1.0), (-34.0, -1.0)], [(-18.0, -1.0), (-38.0, -1.0)]]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        let mirrored = |frame, x| Change::Move { clip: 5, depth: 3, frame, matrix: [-1.0, 0.0, 0.0, 1.0, x, 0.0] };
        assert!(p.changes.iter().all(|c| c.alike(&mirrored(0, -10.0)) || c.alike(&mirrored(1, -30.0))) && [mirrored(0, -10.0), mirrored(1, -30.0)].iter().all(|m| p.changes.iter().any(|c| c.alike(m))), "{:?}", p.changes);
        // one of the two moved: the clip's own picture moves, and no placement of the clip
        let p = plan(&kept, &[("e".into(), e([own, [(24.0, 1.0), (44.0, 1.0)], [(18.0, 1.0), (38.0, 1.0)]]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Move { clip: 9, depth: 1, frame: 0, matrix: at(14.0) }]);
    }

    #[test]
    fn an_edit_to_a_frame_held_past_the_clip_s_last_is_written_on_that_frame() {
        // clip 5 shows its depth 3 on frame 0 and its tags end there; frame 1 holds it
        let at = |frame| Some(Src { clip: 5, frame, depth: 3, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: "L".into(), frames: vec![at(0), at(1)], held: vec![1], ..Default::default() }, was: vec![Some(("a".into(), was)), Some(("a".into(), was))] }], painters: BTreeMap::new() };
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", was)), Some(("a", [6.0, 0.0, 1.0, 1.0, 0.0]))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Move { clip: 5, depth: 3, frame: 1, matrix: [1.0, 0.0, 0.0, 1.0, 6.0, 0.0] }]);
    }

    #[test]
    fn an_edit_on_the_second_engine_frame_of_a_package_frame_is_written_there() {
        // one clip frame shown over two engine frames
        let src = Some(Src { clip: 5, frame: 0, depth: 3, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 2, sits: None, alpha: vec![],
            read: LayerRead { layer: "L".into(), frames: vec![src], ..Default::default() }, was: vec![Some(("a".into(), was)), Some(("a".into(), was))] }], painters: BTreeMap::new() };
        let moved = |x: f64| -> Pose { [x, 0.0, 1.0, 1.0, 0.0] };
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", was)), Some(("a", moved(6.0)))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Move { clip: 5, depth: 3, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 6.0, 0.0] }]);
        // both, two ways: the package has one frame for them
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", moved(3.0))), Some(("a", moved(6.0)))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.iter().any(|w| w.contains("30 frames a second")), "{:?}", p.not_written);
    }

    #[test]
    fn a_part_of_a_projectile_s_clip_is_read_as_the_placements_it_goes_through() {
        use crate::image_extractor::{Level, Masking, Part};
        let plain = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        // clip 5's depth 3 places clip 9, whose depth 1 is a mask over its depths 2 to 4 and places shape 7
        let path = vec![Level { clip: 5, frame: 2, depth: 3, matrix: plain, clips: None }, Level { clip: 9, frame: 0, depth: 1, matrix: [2.0, 0.0, 0.0, 2.0, 1.0, 0.0], clips: Some(4) }];
        let part = |whole, mask, level| Part { sym: "s".into(), mat: Default::default(), path: path.clone(), shape: 7, fill: plain, whole, mask, masked_by: None, level };
        let r = LayerRead::of_parts("L".into(), &[Some(part(true, Masking::Mask, 1)), None, Some(part(false, Masking::None, 0))]);
        assert_eq!(r.frames, vec![Some(Src { clip: 9, frame: 0, depth: 1, shape: 7, matrix: [2.0, 0.0, 0.0, 2.0, 1.0, 0.0], fill: plain }), None, None]);
        assert_eq!(r.merged, vec![2]);
        assert_eq!(r.stack[0], Some(Stack { clip: 5, frame: 2, depth: 3, clips: None }));
        assert_eq!(r.nest[0], Some(Stack { clip: 9, frame: 0, depth: 1, clips: Some(4) }));
        assert_eq!(r.nest[1], None);
    }

    #[test]
    fn frames_of_one_clip_frame_take_the_edit_and_two_edits_set_differently_are_said_not_written() {
        let src = Some(Src { clip: 5, frame: 0, depth: 3, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1, sits: None, alpha: vec![],
            read: LayerRead { layer: "L".into(), frames: vec![src, src, src], ..Default::default() }, was: vec![Some(("a".into(), was)); 3] }], painters: BTreeMap::new() };
        // one frame moved, the others as imported: the move is written, wherever the clip frame shows
        let moved = |x: f64| [x, 0.0, 1.0, 1.0, 0.0];
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", was)), Some(("a", moved(5.0))), Some(("a", was))]))], &HashMap::new(), &[]).unwrap();
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
        assert_eq!(p.changes, vec![Change::Move { clip: 5, depth: 3, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 5.0, 0.0] }]);
        // two frames moved apart: the first is written, the other said
        let p = plan(&kept, &[("e".into(), entity(&[Some(("a", was)), Some(("a", moved(5.0))), Some(("a", moved(9.0)))]))], &HashMap::new(), &[]).unwrap();
        assert_eq!(p.changes.len(), 1);
        assert_eq!(p.not_written.len(), 1, "{:?}", p.not_written);
    }
}

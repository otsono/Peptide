//! which placement in a package each converted collision box was read from, and the way back. a
//! project native to SSF2 keeps this from its import (`Kept`, in `source/boxes.json`), and when it is
//! published its boxes are compared with that, frame by frame: a box moved or resized goes back into
//! the placement it came from, one taken off a frame is taken off the clip there, and one put on a
//! frame is placed on the clip there. a change made in the editor's space is carried back through
//! everything the import did to the box (the clip's own placement, the animation's shift, a turned
//! throw's mirror). a conversion records while `record` is held.

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;

/// a 2d affine map as a SWF matrix holds one, in pixels: `x' = a x + c y + tx`, `y' = b x + d y + ty`
pub type Affine = [f64; 6];

/// a box as FrayTools keeps it: x, y, width, height, rotation, pivot x, pivot y
pub type BoxValues = [f64; 7];

const SAME: f64 = 0.005;
#[cfg(test)]
const PLAIN: Affine =[1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// one placement a box was read from: the clip, the depth, the clip frame (0-based), the shape
/// placed, its matrix there, and where the clip itself is placed
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct BoxSrc {
    pub clip: u16,
    pub depth: u16,
    pub frame: u16,
    pub shape: u16,
    pub placed: Affine,
    pub clip_at: Affine,
}

/// a box layer as the conversion made it: the instance it shows (its name, and which of that name
/// on a frame), the clip and where it is placed, the shift its animation was given, and for each of
/// its frames the clip frame shown there and the placement of the box on it, if it has one
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LayerRead {
    pub layer: String,
    pub name: String,
    pub occurrence: usize,
    pub clip: u16,
    pub clip_at: Affine,
    pub shift: [f64; 2],
    pub frames: Vec<FrameRead>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct FrameRead {
    pub frame: u16,
    #[serde(default)]
    pub placed: Option<Placed>,
}

/// a box's placement on a clip frame
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub depth: u16,
    pub shape: u16,
    pub matrix: Affine,
}

/// a box layer of a project as it was imported: as recorded, plus what it was in the project then
/// (its kind, the animations it is on, whether it was mirrored, the engine frames to one of its
/// frames, and its box on each of its frames)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Kept {
    pub entity: String,
    pub kind: String,
    pub anims: Vec<String>,
    #[serde(default)]
    pub flip: bool,
    pub step: u64,
    pub read: LayerRead,
    pub was: Vec<Option<BoxValues>>,
}

#[derive(Default)]
struct Seen { layers: Vec<LayerRead>, flipped: BTreeSet<String> }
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

/// what was recorded so far, emptied: the layers, and which of them were mirrored
pub fn take() -> (Vec<LayerRead>, BTreeSet<String>) {
    SEEN.lock().ok().and_then(|mut s| s.as_mut().map(|s| (std::mem::take(&mut s.layers), std::mem::take(&mut s.flipped)))).unwrap_or_default()
}

pub(crate) fn recording() -> bool { SEEN.lock().map(|s| s.is_some()).unwrap_or(false) }

pub(crate) fn seen(read: LayerRead) {
    if let Ok(mut s) = SEEN.lock() { if let Some(v) = s.as_mut() { v.layers.push(read); } }
}

/// a layer cut out of a recorded one: its frames `start..end` (a projectile label's own animation)
pub(crate) fn seen_cut(from: &str, layer: &str, start: u32, end: u32) {
    if let Ok(mut s) = SEEN.lock() {
        if let Some(v) = s.as_mut() {
            let Some(was) = v.layers.iter().find(|l| l.layer == from) else { return };
            let frames: Vec<FrameRead> = was.frames.iter().skip(start as usize).take(end.saturating_sub(start) as usize).copied().collect();
            if frames.is_empty() { return }
            let cut = LayerRead { layer: layer.to_string(), frames, ..was.clone() };
            v.layers.push(cut);
        }
    }
}

/// layers mirrored after they were made (a turned throw's)
pub(crate) fn seen_flipped(layers: impl IntoIterator<Item = String>) {
    if let Ok(mut s) = SEEN.lock() { if let Some(v) = s.as_mut() { v.flipped.extend(layers); } }
}

pub fn affine_of(m: &swf::Matrix) -> Affine {
    [m.a.to_f64(), m.b.to_f64(), m.c.to_f64(), m.d.to_f64(), m.tx.get() as f64 / 20.0, m.ty.get() as f64 / 20.0]
}

pub fn affine_of_xform(x: &crate::sprite_parser::XframeTransform) -> Affine { [x.a, x.b, x.c, x.d, x.tx, x.ty] }

pub(crate) fn matrix_of(m: &Affine) -> swf::Matrix {
    swf::Matrix {
        a: swf::Fixed16::from_f64(m[0]),
        b: swf::Fixed16::from_f64(m[1]),
        c: swf::Fixed16::from_f64(m[2]),
        d: swf::Fixed16::from_f64(m[3]),
        tx: swf::Twips::new((m[4] * 20.0).round() as i32),
        ty: swf::Twips::new((m[5] * 20.0).round() as i32),
    }
}

/// `p` after `q`
pub fn then(p: &Affine, q: &Affine) -> Affine {
    [
        p[0] * q[0] + p[2] * q[1],
        p[1] * q[0] + p[3] * q[1],
        p[0] * q[2] + p[2] * q[3],
        p[1] * q[2] + p[3] * q[3],
        p[0] * q[4] + p[2] * q[5] + p[4],
        p[1] * q[4] + p[3] * q[5] + p[5],
    ]
}

pub fn inverse(m: &Affine) -> Option<Affine> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 { return None }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// the unit square onto a box as FrayTools draws it: `width` by `height` from (x, y), turned
/// `rotation` degrees (clockwise, y down) about (x, y). the pivot is a point of the box and turns with it
fn frame_of(b: &BoxValues) -> Affine {
    let (sin, cos) = b[4].to_radians().sin_cos();
    then(&[cos, sin, -sin, cos, b[0], b[1]], &[b[2], 0.0, 0.0, b[3], 0.0, 0.0])
}

fn same(a: &BoxValues, b: &BoxValues) -> bool { a.iter().zip(b).all(|(x, y)| (x - y).abs() < SAME) }

/// the symbol the `i`th of a layer's keyframes shows on its frame `j`, as the editor shows it: its own,
/// or part of a tween's way to the next keyframe's (the layer's first, after its last)
pub(crate) fn symbol_on<'a>(kfs: &[&'a Value], syms: &HashMap<&str, &'a Value>, i: usize, j: u64, kind: &str) -> Option<Cow<'a, Value>> {
    let sym = |k: &Value| k["symbol"].as_str().and_then(|s| syms.get(s).copied());
    let k = kfs[i];
    let from = sym(k)?;
    let to = if k["tweened"] == true && j > 0 { kfs.get(i + 1).or(kfs.first()).and_then(|n| sym(n)) } else { None };
    Some(match to {
        Some(to) => Cow::Owned(fra_pack::tween_frame(from, to, kind, k["tweenType"].as_str().unwrap_or("LINEAR"), j, k["length"].as_u64().unwrap_or(1), fra_pack::tween_step(k))),
        None => Cow::Borrowed(from),
    })
}

/// the layers some animation has: one left in the file by an animation it was taken off shows nothing
pub(crate) fn layers_on<'a>(json: &Value, mut all: HashMap<&'a str, &'a Value>) -> HashMap<&'a str, &'a Value> {
    let anims = json["animations"].as_array().map(Vec::as_slice).unwrap_or_default();
    if anims.is_empty() { return all }
    let on: BTreeSet<&str> = anims.iter().flat_map(|a| a["layers"].as_array().into_iter().flatten()).filter_map(Value::as_str).collect();
    all.retain(|id, _| on.contains(id));
    all
}

/// how many frames the animation a kept layer was imported on runs now. none once the animation is taken out
pub(crate) fn runs_now(entity: &Value, layers: &HashMap<&str, &Value>, kfs: &HashMap<&str, &Value>, layer: &str, anims: &[String], beside: impl Iterator<Item = String>) -> Option<usize> {
    if anims.is_empty() { return Some(usize::MAX) }
    anims_now(entity, layer, anims, beside).into_iter().map(|a| total_of(a, |id| layers.get(id).copied(), |id| kfs.get(id).copied())).max()
}

/// an animation's frames, as its layers' keyframes add up
pub(crate) fn total_of<'a>(anim: &Value, layer: impl Fn(&str) -> Option<&'a Value>, kf: impl Fn(&str) -> Option<&'a Value>) -> usize {
    anim["layers"].as_array().into_iter().flatten().filter_map(|l| layer(l.as_str()?))
        .map(|l| l["keyframes"].as_array().into_iter().flatten().filter_map(|k| kf(k.as_str()?)).map(|k| k["length"].as_u64().unwrap_or(1) as usize).sum()).max().unwrap_or(0)
}

/// the animations a kept layer was imported on: the one it is on, else the one of that name, else
/// (renamed) one with another of its layers
pub(crate) fn anims_now<'a>(entity: &'a Value, layer: &str, anims: &[String], beside: impl Iterator<Item = String>) -> Vec<&'a Value> {
    let all: Vec<&Value> = entity["animations"].as_array().into_iter().flatten().collect();
    let has = |a: &Value, id: &str| a["layers"].as_array().is_some_and(|ls| ls.iter().any(|l| l == id));
    let mut mine: Vec<&Value> = all.iter().copied().filter(|a| has(a, layer)).collect();
    if mine.is_empty() { mine = all.iter().copied().filter(|a| anims.iter().any(|n| a["name"] == n.as_str())).collect(); }
    if mine.is_empty() { let ids: Vec<String> = beside.collect(); mine = all.into_iter().filter(|a| ids.iter().any(|id| has(a, id))).collect(); }
    mine
}

/// the entity file each kept layer's entity is in now, found by its layers' ids where the file was
/// renamed or moved: by the path it was kept under, only the ones that changed. none where no file
/// holds it any more
pub fn entities_moved<'a>(kept: impl Iterator<Item = (&'a str, &'a str)>, entities: &[(String, Value)]) -> BTreeMap<String, Option<String>> {
    let mut layers: BTreeMap<&str, HashSet<&str>> = BTreeMap::new();
    for (path, layer) in kept { layers.entry(path).or_default().insert(layer); }
    let held: Vec<(&str, HashSet<&str>)> = entities.iter().map(|(p, j)| (p.as_str(), j["layers"].as_array().into_iter().flatten().filter_map(|l| l["$id"].as_str()).collect())).collect();
    layers.iter().filter_map(|(path, ids)| {
        let own = held.iter().find(|h| h.0 == *path);
        if own.is_some_and(|h| !h.1.is_disjoint(ids)) { return None }
        let at = held.iter().map(|h| (h.1.intersection(ids).count(), h.0)).filter(|h| h.0 > 0).max_by_key(|h| h.0).map(|h| h.1.to_string());
        // (its own file with none of them left: every layer taken out of it)
        if at.is_none() && own.is_some() { None } else { Some((path.to_string(), at)) }
    }).collect()
}

/// an entity with its layers and keyframes found by id
struct Ent<'a> { json: &'a Value, layers: HashMap<&'a str, &'a Value>, kfs: HashMap<&'a str, &'a Value>, syms: HashMap<&'a str, &'a Value> }

/// the box a point is in the package: a small one, held where the game reads it (a held foe's by the middle of
/// its bottom edge, any other by its middle)
const POINT: f64 = 4.0;
pub const HOLD: &str = "GRAB_HOLD_POINT";
fn point_box(x: f64, y: f64, turn: f64, kind: &str) -> BoxValues {
    // (a held foe is not turned with it)
    let (down, turn) = if kind == HOLD { (POINT, 0.0) } else { (POINT / 2.0, turn) };
    let (s, c) = turn.to_radians().sin_cos();
    [x - (POINT / 2.0 * c - down * s), y - (POINT / 2.0 * s + down * c), POINT, POINT, turn, POINT / 2.0, down]
}

/// the kind of a layer that is a box only SSF2 has (`sprite_parser::OWN_BOXES`), which its Fraymakers kind doesn't say
pub fn own_kind(layer: &Value) -> Option<&str> { layer["pluginMetadata"][crate::image_map::META]["box"].as_str() }

/// the same in a project imported before layers said it: by the name the import gave a box Fraymakers has no kind for
pub fn own_kind_named(layer: &Value) -> Option<&str> {
    let plain = || layer["pluginMetadata"].as_object().is_some_and(|m| m.values().any(|v| v["collisionBoxType"] == "NONE"));
    own_kind(layer).or_else(|| layer["name"].as_str().filter(|_| plain()).and_then(crate::sprite_parser::own_box))
}

/// the names each clip of the package gives what it places
pub fn names_placed(swf_bytes: &[u8]) -> Result<BTreeMap<u16, BTreeSet<String>>> {
    let buf = swf::decompress_swf(swf_bytes)?;
    Ok(swf::parse_swf(&buf)?.tags.iter().filter_map(|t| {
        let swf::Tag::DefineSprite(s) = t else { return None };
        let names = s.tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => p.name.map(|n| n.to_string_lossy(swf::UTF_8)), _ => None });
        Some((s.id, names.collect()))
    }).collect())
}

/// what a package calls a box of a kind, where it has none to go by. a point the game has no box for is a custom
/// box, which the package's code can read
fn name_of(kind: &str) -> Option<&'static str> {
    if let Some(own) = crate::sprite_parser::OWN_BOXES.iter().find(|b| b.0 == kind) { return Some(own.1) }
    Some(match kind {
        HOLD => "touchBox",
        "HIT_BOX" => "attackBox",
        "HURT_BOX" => "hitBox",
        "GRAB_BOX" => "grabBox",
        "REFLECT_BOX" => "reverseBox",
        "ABSORB_BOX" => "absorbBox",
        "COUNTER_BOX" => "counterBox",
        "LEDGE_GRAB_BOX" => "hand",
        "CUSTOM_BOX_A" => "customBoxA",
        "CUSTOM_BOX_C" => "customBoxC",
        _ if kind == "CUSTOM_BOX_B" || kind.ends_with("_POINT") => "customBox",
        _ => return None,
    })
}

impl<'a> Ent<'a> {
    fn of(json: &'a Value) -> Ent<'a> {
        let by_id = |key: &str| -> HashMap<&'a str, &'a Value> { json[key].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
        Ent { json, layers: layers_on(json, by_id("layers")), kfs: by_id("keyframes"), syms: by_id("symbols") }
    }

    /// the box a layer (or the point one is for) shows on each engine frame, as long as the layer runs (a tween's frames where it puts them)
    fn timeline(&self, layer: &str) -> Vec<Option<BoxValues>> {
        let mut out = Vec::new();
        let Some(l) = self.layers.get(layer) else { return out };
        let num = |s: &Value, k: &str| s[k].as_f64().unwrap_or(0.0);
        let kfs: Vec<&Value> = l["keyframes"].as_array().into_iter().flatten().filter_map(|k| self.kfs.get(k.as_str()?).copied()).collect();
        let (point, kind) = (l["type"] == "POINT", self.kind_of(layer));
        for (i, k) in kfs.iter().enumerate() {
            for j in 0..k["length"].as_u64().unwrap_or(1) {
                out.push(symbol_on(&kfs, &self.syms, i, j, if point { "POINT" } else { "COLLISION_BOX" })
                    .map(|s| if point { point_box(num(&s, "x"), num(&s, "y"), num(&s, "rotation"), &kind) } else { [num(&s, "x"), num(&s, "y"), num(&s, "scaleX"), num(&s, "scaleY"), num(&s, "rotation"), num(&s, "pivotX"), num(&s, "pivotY")] }));
            }
        }
        out
    }

    /// whether anything on a layer is turned
    fn turned(&self, layer: &str) -> bool {
        self.layers.get(layer).is_some_and(|l| l["keyframes"].as_array().into_iter().flatten()
            .filter_map(|k| self.syms.get(self.kfs.get(k.as_str()?)?["symbol"].as_str()?)).any(|s| s["rotation"].as_f64().unwrap_or(0.0) != 0.0))
    }

    /// the animations a layer is on
    fn anims_of(&self, layer: &str) -> Vec<String> {
        self.json["animations"].as_array().into_iter().flatten()
            .filter(|a| a["layers"].as_array().is_some_and(|ls| ls.iter().any(|l| l == layer)))
            .filter_map(|a| a["name"].as_str().map(str::to_string)).collect()
    }

    fn kind_of(&self, layer: &str) -> String {
        self.layers.get(layer).and_then(|l| { let m = &l["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]; m["collisionBoxType"].as_str().or(m["pointType"].as_str()).or((l["type"] == "POINT").then_some("OTHER_POINT")) }).unwrap_or("").to_string()
    }
}

/// what a project keeps of its import's boxes: each layer the conversion recorded, with its box on
/// each of its frames as the project has it. `entities` are the project's entity files (path
/// within the project, contents) as the import leaves them.
pub fn keep(reads: &[LayerRead], flipped: &BTreeSet<String>, entities: &[(String, Value)]) -> Vec<Kept> {
    let by_layer: HashMap<&str, &LayerRead> = reads.iter().map(|r| (r.layer.as_str(), r)).collect();
    let mut out = Vec::new();
    for (path, json) in entities {
        let e = Ent::of(json);
        for id in e.layers.keys() {
            let line = e.timeline(id);
            let Some(r) = by_layer.get(id) else {
                // a box layer the package has no box for (one the conversion added): kept as it
                // was, so only an edit to it is said
                if (e.layers[id]["type"] == "COLLISION_BOX" || e.layers[id]["type"] == "POINT") && line.iter().any(Option::is_some) {
                    out.push(Kept { entity: path.clone(), kind: e.kind_of(id), anims: e.anims_of(id), flip: false, step: 1,
                        read: LayerRead { layer: id.to_string(), ..Default::default() }, was: line });
                }
                continue
            };
            if r.frames.is_empty() || !line.len().is_multiple_of(r.frames.len()) { continue }
            let step = (line.len() / r.frames.len()) as u64;
            let was = (0..r.frames.len()).map(|f| line[f * step as usize]).collect();
            out.push(Kept { entity: path.clone(), kind: e.kind_of(id), anims: e.anims_of(id), flip: flipped.contains(*id), step, read: (*r).clone(), was });
        }
    }
    out.sort_by(|a, b| (&a.entity, &a.read.layer).cmp(&(&b.entity, &b.read.layer)));
    out
}

/// what `kept` says of the points of `now`, the project's entities by the path each was imported at, where it was kept
/// before points were: from `fresh`, the same package imported again, with `rate` of the project's frames to one of its. a
/// point goes by the clip frames a box beside it is on, as the project's animation can be laid out another way than a fresh one
pub fn points_from(kept: &mut Vec<Kept>, fresh: &[Kept], now: &[(String, &Value)], rate: u64) {
    let had: BTreeSet<(String, String)> = kept.iter().map(|k| (k.entity.clone(), k.read.layer.clone())).collect();
    for (path, json) in now {
        let e = Ent::of(json);
        for f in fresh.iter().filter(|f| f.entity == *path && f.kind.ends_with("_POINT") && !had.contains(&(path.clone(), f.read.layer.clone()))) {
            // (one of the conversion's own that the project has none of: an older import did not make it)
            if f.read.frames.is_empty() && !e.layers.contains_key(f.read.layer.as_str()) { continue }
            let mut k = f.clone();
            let beside = kept.iter().find(|o| o.entity == *path && o.read.clip == f.read.clip && !o.read.frames.is_empty() && o.anims.iter().any(|a| k.anims.contains(a)));
            if f.read.frames.is_empty() {
                k.was = f.was.iter().flat_map(|w| std::iter::repeat_n(*w, rate as usize)).collect();
            } else if let Some(o) = beside {
                let at = |frame: u16| f.read.frames.iter().position(|r| r.frame == frame);
                k.was = o.read.frames.iter().map(|r| at(r.frame).and_then(|i| f.was[i])).collect();
                k.read.frames = o.read.frames.iter().map(|r| FrameRead { frame: r.frame, placed: at(r.frame).and_then(|i| f.read.frames[i].placed) }).collect();
                k.step = o.step;
            } else { k.step = f.step * rate; }
            kept.push(k);
        }
    }
    kept.sort_by(|a, b| (&a.entity, &a.read.layer).cmp(&(&b.entity, &b.read.layer)));
}

/// a point the import is not known to have made or not: kept as it is, so nothing is written of it
pub fn points_left(kept: &mut Vec<Kept>, now: &[(String, Value)]) {
    for (path, json) in now {
        let e = Ent::of(json);
        for (id, _) in e.layers.iter().filter(|(_, l)| l["type"] == "POINT") {
            if kept.iter().any(|k| k.entity == *path && k.read.layer == *id) { continue }
            kept.push(Kept { entity: path.clone(), kind: e.kind_of(id), anims: e.anims_of(id), flip: false, step: 1, read: LayerRead { layer: id.to_string(), ..Default::default() }, was: e.timeline(id) });
        }
    }
}

/// a change to one placement on one clip frame
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// the placement at `depth` takes `matrix`
    Move { clip: u16, depth: u16, frame: u16, matrix: Affine },
    /// the placement at `depth` shows `shape` instead, at `matrix`
    Swap { clip: u16, depth: u16, frame: u16, shape: u16, matrix: Affine },
    /// the placement at `depth` is not on the frame
    Gone { clip: u16, depth: u16, frame: u16 },
    /// `shape` is placed as `name` on the frame; one `chain` is one placement kept across frames
    Add { clip: u16, chain: String, frame: u16, shape: u16, name: String, matrix: Affine },
    /// the placement at `at` masks the placements up to `to` (none: it is no mask)
    Clip { clip: u16, at: Slot, frame: u16, to: Option<Slot> },
    /// the placements on a clip frame, bottom to top, as they are wanted stacked
    Order { clip: u16, frame: u16, slots: Vec<Slot> },
    /// the placement at `at` is drawn at this opacity on the frame
    Fade { clip: u16, at: Slot, frame: u16, to: Opacity },
    /// the clip plays `frames` frames: cut there, or its last frame held on to there
    Length { clip: u16, frames: u16 },
    /// a copy of clip `of`, as clip `id` (an id the plan gives it, made one the package has free as it
    /// is written), defined right after it, and linked to `class`, or else to what its clip is
    Copy { of: u16, id: u16, class: Option<String> },
    /// every placement at `depth` of clip `clip` that places `from` (on `frame`, where one is said)
    /// places `to` instead
    Point { clip: u16, depth: u16, from: u16, to: u16, frame: Option<u16> },
}

/// where an animation is in the package, read off its pictures: on its frames, the clip, that clip's frame and
/// the editor's space to the clip's
/// (with the picture layers it is read off)
pub struct Spot { pub entity: String, pub anim: String, pub layers: Vec<String>, pub step: usize, pub at: BTreeMap<usize, (u16, u16, Affine)> }

/// an animation the import did not make, on a clip made for it (`clip_write::add_label`) or on frames put
/// after a clip's own (`clip_write::add_range`): the clip, the frame it starts on there, how many it has, the
/// editor's to each, and the editor's space to the clip's
#[derive(Debug, Clone)]
pub struct Fresh { pub entity: String, pub anim: String, pub clip: u16, pub from: u16, pub frames: usize, pub step: usize, pub space: Affine }

impl Change {
    /// the same but for what rounding leaves between two editor spaces, and the layer a new placement is for
    pub fn alike(&self, o: &Change) -> bool {
        let near = |a: &Affine, b: &Affine| a.iter().zip(b).enumerate().all(|(i, (x, y))| (x - y).abs() <= if i < 4 { 2e-3 } else { 2e-2 });
        let slot = |s: &Slot| match s { Slot::Depth(d) => Some(*d), Slot::Chain(_) => None };
        match (self, o) {
            (Change::Move { clip, depth, frame, matrix }, Change::Move { clip: c, depth: d, frame: f, matrix: m }) => (clip, depth, frame) == (c, d, f) && near(matrix, m),
            (Change::Swap { clip, depth, frame, shape, matrix }, Change::Swap { clip: c, depth: d, frame: f, shape: s, matrix: m }) => (clip, depth, frame, shape) == (c, d, f, s) && near(matrix, m),
            (Change::Add { clip, frame, shape, name, matrix, .. }, Change::Add { clip: c, frame: f, shape: s, name: n, matrix: m, .. }) => (clip, frame, shape, name) == (c, f, s, n) && near(matrix, m),
            (Change::Fade { clip, at, frame, to }, Change::Fade { clip: c, at: a, frame: f, to: t }) => (clip, slot(at), frame) == (c, slot(a), f) && match (to, t) { (Opacity::To(x), Opacity::To(y)) | (Opacity::Times(x), Opacity::Times(y)) => (x - y).abs() < 5e-3, _ => false },
            (Change::Clip { clip, at, frame, to }, Change::Clip { clip: c, at: a, frame: f, to: t }) => (clip, slot(at), frame, to.as_ref().map(slot)) == (c, slot(a), f, t.as_ref().map(slot)),
            (Change::Order { clip, frame, slots }, Change::Order { clip: c, frame: f, slots: s }) => (clip, frame) == (c, f) && slots.iter().map(slot).eq(s.iter().map(slot)),
            _ => self == o,
        }
    }
}

/// how opaque a placement is wanted: as said, or so many times what the package draws it at (a piece
/// of a clip that is faded itself)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opacity { To(f64), Times(f64) }

impl Opacity {
    /// the clip's own colours on a placement, its alpha brought to this opacity. none where the package draws
    /// it at none, which nothing multiplies, and whether it is wanted more opaque than whole
    fn on(self, own: swf::ColorTransform) -> Option<(swf::ColorTransform, bool)> {
        let (m, a) = (f64::from(own.a_multiply), own.a_add as f64 / 255.0);
        let now = m + a;
        let want = match self { Opacity::To(t) => t, Opacity::Times(by) => now.min(1.0) * by };
        let to = want.clamp(0.0, 1.0);
        let (m, a) = if now > 0.002 { (m * to / now, a * to / now) } else if matches!(self, Opacity::To(_)) { (to, 0.0) } else { return None };
        Some((swf::ColorTransform { a_multiply: swf::Fixed8::from_f64(m), a_add: (a * 255.0).round() as i16, ..own }, want > 1.005))
    }
}

/// a placement on a clip frame: one of the package's, by its depth, or a new one, by its chain
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Slot { Depth(u16), Chain(String) }

/// what publishing a project's boxes does
#[derive(Default, Debug)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// each box layer put back, said as what changed on it
    pub written: Vec<String>,
    /// box edits that have no place in the package to go to, said as what they are
    pub not_written: Vec<String>,
}

/// from a clip's space to the editor's: the clip's placement, the shift, the mirror
/// the editor's space to the clip's, on the layer's animation
pub fn clip_space(k: &Kept) -> Option<Affine> { inverse(&to_editor(&k.read.clip_at, k.read.shift, k.flip)) }

fn to_editor(clip_at: &Affine, shift: [f64; 2], flip: bool) -> Affine {
    let shifted = then(&[1.0, 0.0, 0.0, 1.0, shift[0], shift[1]], clip_at);
    if flip { then(&[-1.0, 0.0, 0.0, 1.0, 0.0, 0.0], &shifted) } else { shifted }
}

/// the unit square onto the placed shape's own space, as the import drew the box of this layer:
/// read off a frame where it has both a placement and a box
/// (from a placement that is not turned where there is one: a turned box was read as the square
/// around it, which says less about the shape than an upright one)
fn shape_frame(k: &Kept, to_ed: &Affine) -> Option<Affine> {
    let upright = |m: &Affine| m[1].abs() < 1e-6 && m[2].abs() < 1e-6;
    let mut pairs: Vec<(Placed, BoxValues)> = k.read.frames.iter().zip(&k.was).filter_map(|(f, w)| Some((f.placed?, (*w)?))).collect();
    pairs.sort_by_key(|(p, _)| !upright(&then(to_ed, &p.matrix)));
    pairs.into_iter().find_map(|(p, w)| Some(then(&inverse(&then(to_ed, &p.matrix))?, &frame_of(&w))))
}

/// each box of the project that differs from how it was imported, frame by frame, as the changes
/// to the placements it goes back to. of two that go back to one placement on one frame and differ, the
/// first is written and the second said. `spots` are where the animations with no box of the package are, and
/// `placed` the names on each clip (`names_placed`), which no new box takes.
pub fn plan(kept: &[Kept], entities: &[(String, Value)], fresh: &[Fresh], spots: &[Spot], placed: &BTreeMap<u16, BTreeSet<String>>) -> Result<Plan> {
    let mut plan = Plan::default();
    let mut at: BTreeMap<(u16, u16, u16), (Change, String)> = BTreeMap::new();
    let mut put = |key: (u16, u16, u16), want: Option<Affine>, by: &str, plan: &mut Plan| {
        let want = match want {
            Some(matrix) => Change::Move { clip: key.0, depth: key.1, frame: key.2, matrix },
            None => Change::Gone { clip: key.0, depth: key.1, frame: key.2 },
        };
        match at.get(&key) {
            Some((other, who)) => if !other.alike(&want) { plan.not_written.push(format!("{by}: one box of the package with {who} on its frame {}, changed differently, so {who}'s is the one written", key.2 + 1)); },
            None => { plan.changes.push(want.clone()); at.insert(key, (want, by.to_string())); }
        }
    };
    let ents: HashMap<&str, Ent> = entities.iter().map(|(p, j)| (p.as_str(), Ent::of(j))).collect();
    let mut shorter: BTreeMap<String, usize> = BTreeMap::new();
    // (points of the conversion's own, edited: put in as new ones are)
    let mut remade: BTreeSet<(&str, &str)> = BTreeSet::new();
    for k in kept {
        let Some(e) = ents.get(k.entity.as_str()) else { continue };
        // (on no animation as it was imported, nor now)
        if k.anims.is_empty() && !e.layers.contains_key(k.read.layer.as_str()) { continue }
        let label = format!("{} {}", k.entity, k.anims.first().map(String::as_str).unwrap_or(&k.read.layer));
        let line = e.timeline(&k.read.layer);
        let beside = kept.iter().filter(|o| o.entity == k.entity && o.anims.iter().any(|a| k.anims.contains(a))).map(|o| o.read.layer.clone());
        // (a layer the package has nothing of was the conversion's own)
        let Some(runs) = runs_now(e.json, &e.layers, &e.kfs, &k.read.layer, &k.anims, beside) else {
            let said = format!("{label}: the animation taken out, and its boxes stay in the package");
            if !k.read.frames.is_empty() && !plan.not_written.contains(&said) { plan.not_written.push(said); }
            continue
        };
        if k.kind == HOLD && e.turned(&k.read.layer) { plan.not_written.push(format!("{label}: its rotation is not written, which a grab hold point has none of in SSF2")); }
        if k.read.frames.is_empty() {
            // (held longer, or cut with its animation, it is as it was)
            let end = k.was.len().min(runs / k.step.max(1) as usize);
            if line.len() < end || line.iter().enumerate().any(|(i, b)| k.was.get(i).or(k.was.last()) != Some(b)) {
                if k.kind.ends_with("_POINT") { remade.insert((&k.entity, &k.read.layer)); } else { plan.not_written.push(format!("{label}: a box layer the package has no box for")); }
            }
            continue
        }
        let to_ed = to_editor(&k.read.clip_at, k.read.shift, k.flip);
        let Some(back) = inverse(&to_ed) else { continue };
        let mut changed = 0;
        for (i, f) in k.read.frames.iter().enumerate() {
            let now = line.get(i * k.step as usize).copied().flatten();
            let was = k.was[i];
            // (the animation ends before this frame, and the package's clip does not)
            if now.is_none() && i * k.step as usize >= runs {
                if was.is_some() { shorter.entry(label.clone()).or_insert(runs); }
                continue
            }
            match (was, now, f.placed) {
                (Some(w), Some(n), Some(p)) if !same(&w, &n) => {
                    let Some(undo) = inverse(&frame_of(&w)) else { plan.not_written.push(format!("{label}: a box imported with no size")); continue };
                    let m = then(&back, &then(&then(&frame_of(&n), &undo), &then(&to_ed, &p.matrix)));
                    put((k.read.clip, p.depth, f.frame), Some(m), &label, &mut plan);
                    changed += 1;
                }
                (Some(_), None, Some(p)) => { put((k.read.clip, p.depth, f.frame), None, &label, &mut plan); changed += 1; }
                (None, Some(n), _) => {
                    let Some((shape, unit)) = k.read.frames.iter().find_map(|f| f.placed.map(|p| p.shape)).zip(shape_frame(k, &to_ed)) else {
                        plan.not_written.push(format!("{label}: a box put on frame {} of a layer with no box of the package to copy", i + 1));
                        continue
                    };
                    let Some(unit_back) = inverse(&unit) else { continue };
                    let matrix = then(&back, &then(&frame_of(&n), &unit_back));
                    plan.changes.push(Change::Add { clip: k.read.clip, chain: k.read.layer.clone(), frame: f.frame, shape, name: k.read.name.clone(), matrix });
                    changed += 1;
                }
                (Some(_), _, None) if was != now => { plan.not_written.push(format!("{label}: a box with no placement of its own, frame {}", i + 1)); }
                _ => {}
            }
        }
        // (frames past what the import made have no clip frame to go to)
        let past = (k.read.frames.len() * k.step as usize..line.len()).step_by(k.step.max(1) as usize).filter(|&t| line[t].is_some()).count();
        if past > 0 { plan.not_written.push(format!("{label}: {past} box frame(s) past the end of the clip it shows")); }
        if changed > 0 { plan.written.push(format!("{label}: {changed} frame(s)")); }
    }
    for (label, runs) in shorter { plan.not_written.push(format!("{label}: now {runs} frame(s), but the package's clip is longer, with its boxes past them as they were")); }
    // layers the import did not make: placed as a new instance named the way the package names
    // that kind, on the clip the animation shows
    let known: BTreeSet<(&str, &str)> = kept.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str())).filter(|k| !remade.contains(k)).collect();
    let mut named: BTreeSet<(u16, String)> = BTreeSet::new();
    // (each layer put in: what it is, the clip and frame of each box, and where, and the animations it is on)
    type PutIn = (String, Vec<(u16, u16, Affine)>, Vec<String>);
    let mut put_in: Vec<PutIn> = Vec::new();
    // (a layer is found by where it is now, as its animation can have another name)
    let mut now_on: HashMap<(&str, &str), Vec<&str>> = HashMap::new();
    for k in kept {
        let Some(e) = ents.get(k.entity.as_str()) else { continue };
        let beside = kept.iter().filter(|o| o.entity == k.entity && o.anims.iter().any(|a| k.anims.contains(a))).map(|o| o.read.layer.clone());
        now_on.insert((&k.entity, &k.read.layer), anims_now(e.json, &k.read.layer, &k.anims, beside).into_iter().filter_map(|a| a["name"].as_str()).collect());
    }
    let shares = |k: &Kept, anims: &[String]| now_on.get(&(k.entity.as_str(), k.read.layer.as_str())).is_some_and(|on| on.iter().any(|a| anims.iter().any(|b| a == b)));
    for (path, e) in &ents {
        // (in the order its animations stack them, which is the order boxes of one kind are named in)
        let mut on: Vec<&str> = e.json["animations"].as_array().into_iter().flatten().flat_map(|a| a["layers"].as_array().into_iter().flatten()).filter_map(Value::as_str).collect();
        on.extend(e.layers.keys().filter(|id| !on.contains(id)).copied().collect::<BTreeSet<_>>());
        let mut seen = BTreeSet::new();
        for (id, l) in on.into_iter().filter(|id| seen.insert(*id)).filter_map(|id| Some((id, e.layers.get(id)?))) {
            if (l["type"] != "COLLISION_BOX" && l["type"] != "POINT") || known.contains(&(*path, id)) { continue }
            let line = e.timeline(id);
            if line.iter().all(Option::is_none) { continue }
            let kind = e.kind_of(id);
            // (one copied before its layer said which box only SSF2 has it is: the one of the import it has the boxes of)
            let from = || {
                let mut had = kept.iter().filter(|k| k.entity == *path && k.kind == kind && !k.read.frames.is_empty() && k.was.iter().any(Option::is_some)
                    && line.iter().step_by(k.step.max(1) as usize).eq(k.was.iter())).map(|k| crate::sprite_parser::own_box(&k.read.name));
                let first = had.next()?;
                first.filter(|_| had.all(|o| o == first))
            };
            let own = own_kind_named(l).or_else(from);
            let anims = e.anims_of(id);
            let label = format!("{path} {} {}", anims.first().map(String::as_str).unwrap_or(""), l["name"].as_str().unwrap_or(id));
            // (a copy of one the conversion makes by itself, which it makes again where the box it makes it from was copied too)
            let copied = |k: &Kept| e.layers.keys().any(|o| *o != k.read.layer && e.kind_of(o) == k.kind && e.anims_of(o).iter().any(|a| anims.contains(a))
                && e.timeline(o).iter().step_by(k.step.max(1) as usize).eq(k.was.iter()));
            if kept.iter().any(|k| k.entity == *path && k.read.frames.is_empty() && k.kind == kind && k.was == line && !shares(k, &anims)
                && kept.iter().any(|b| b.entity == *path && b.kind == "NONE" && !b.read.frames.is_empty() && b.anims.iter().any(|a| k.anims.contains(a)) && copied(b))) { continue }
            if kind == HOLD && !remade.contains(&(*path, id)) && e.turned(id) {
                plan.not_written.push(format!("{label}: put in with no rotation, which a grab hold point has none of in SSF2"));
            }
            // (every box the game has goes by its name, and no name is that of a box of no kind)
            if own.is_none() && kind == "NONE" {
                plan.not_written.push(format!("{label}: a box with no kind, which SSF2 has none of"));
                continue
            }
            // where its frames are: the clip made for it, or the animation's, from a box of the import's on it, or else a picture
            let (step, at): (usize, BTreeMap<usize, (u16, u16, Affine)>) = if let Some(f) = fresh.iter().find(|f| f.entity == *path && anims.contains(&f.anim)) {
                (f.step, (0..f.frames).map(|i| (i * f.step, (f.clip, f.from + i as u16, f.space))).collect())
            } else if let Some(k) = kept.iter().find(|k| k.entity == *path && !k.read.frames.is_empty() && shares(k, &anims)) {
                let Some(space) = clip_space(k) else { continue };
                (k.step as usize, k.read.frames.iter().enumerate().map(|(i, f)| (i * k.step as usize, (k.read.clip, f.frame, space))).collect())
            } else {
                spots.iter().find(|s| s.entity == *path && s.layers.iter().any(|l| e.anims_of(l).iter().any(|a| anims.contains(a)))).or(spots.iter().find(|s| s.entity == *path && anims.contains(&s.anim) && !s.layers.iter().any(|l| !e.anims_of(l).is_empty()))).map(|s| (s.step, s.at.clone())).unwrap_or_default()
            };
            let Some(clip) = at.values().next().map(|a| a.0) else {
                plan.not_written.push(format!("{label}: a box layer on an animation with no clip of the package"));
                continue
            };
            // its shape, from a box of that kind the package has (on this clip first), or else of any
            let base = name_of(own.unwrap_or(&kind));
            let alike = |k: &Kept| crate::sprite_parser::own_box(&k.read.name) == own && (own.is_some() || k.kind == kind) && (!kind.starts_with("CUSTOM_BOX") || base.is_some_and(|b| k.read.name.starts_with(b)));
            let shaped = |k: &Kept| k.read.frames.iter().find_map(|f| f.placed.map(|p| p.shape)).zip(shape_frame(k, &to_editor(&k.read.clip_at, k.read.shift, k.flip)).and_then(|u| inverse(&u)));
            let mut likes: Vec<&Kept> = kept.iter().filter(|k| alike(k) || base.is_some()).collect();
            likes.sort_by_key(|k| (!alike(k), k.kind == HOLD || crate::sprite_parser::own_box(&k.read.name) == Some("ITEM_BOX"), k.read.clip != clip, k.entity != *path));
            let Some((like, (shape, unit_back))) = likes.into_iter().find_map(|k| Some((k, shaped(k)?))) else {
                plan.not_written.push(format!("{label}: the package has no box to shape a new one after"));
                continue
            };
            // (an item is held where its box is placed, at the foot of the shape, and any other box's shape is placed by its middle)
            if own == Some("ITEM_BOX") && !alike(like) {
                plan.not_written.push(format!("{label}: the package has no item box to shape a new one after"));
                continue
            }
            // (the same boxes on another animation that shows the clip are on it already)
            let set: Vec<(u16, u16, Affine)> = at.iter().filter_map(|(i, (clip, frame, back))| Some((*clip, *frame, then(back, &frame_of(&line.get(*i).copied().flatten()?))))).collect();
            let put_as = own.unwrap_or(&kind);
            if let Some((_, _, on)) = put_in.iter_mut().find(|(k, s, on)| *k == put_as && !on.iter().any(|a| anims.contains(a)) && s.len() == set.len() && s.iter().zip(&set).all(|(a, b)| (a.0, a.1) == (b.0, b.1) && a.2.iter().zip(&b.2).all(|(x, y)| (x - y).abs() < SAME))) { on.extend(anims); continue }
            put_in.push((put_as.to_string(), set, anims.clone()));
            // its name: one the package gives this kind, the most used first, that nothing on the clip has
            let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
            for k in kept.iter().filter(|k| k.entity == *path && alike(k) && k.read.frames.iter().any(|f| f.placed.is_some())) { *uses.entry(&k.read.name).or_default() += 1; }
            let mut names: Vec<(&str, usize)> = uses.into_iter().collect();
            names.sort_by_key(|n| std::cmp::Reverse(n.1));
            // (one taken out leaves its name)
            let gone = |k: &Kept| k.entity == *path && !e.layers.contains_key(k.read.layer.as_str()) && now_on.get(&(k.entity.as_str(), k.read.layer.as_str())).is_some_and(|on| !on.is_empty());
            let taken: BTreeSet<&str> = kept.iter().filter(|k| k.read.clip == clip && !gone(k)).map(|k| k.read.name.as_str()).chain(named.iter().filter(|n| n.0 == clip).map(|n| n.1.as_str()))
                // (and what the import made no layer of)
                .chain(placed.get(&clip).into_iter().flatten().map(String::as_str).filter(|n| !kept.iter().any(|k| k.read.clip == clip && k.read.name == *n))).collect();
            let first = if alike(like) { like.read.name.as_str() } else { base.unwrap_or_default() };
            let name = names.iter().map(|n| n.0).chain([first]).find(|n| !taken.contains(n)).map(String::from).unwrap_or_else(|| fresh_name(first, taken.iter().copied()));
            let mut added = 0;
            let no_frame = (0..line.len()).step_by(step.max(1)).filter(|i| line[*i].is_some() && !at.contains_key(i)).count();
            if no_frame > 0 { plan.not_written.push(format!("{label}: {no_frame} frame(s) of it the package has no clip frame for")); }
            for (i, (clip, frame, back)) in at {
                let Some(n) = line.get(i).copied().flatten() else { continue };
                plan.changes.push(Change::Add { clip, chain: id.to_string(), frame, shape, name: name.clone(), matrix: then(&back, &then(&frame_of(&n), &unit_back)) });
                added += 1;
            }
            named.insert((clip, name.clone()));
            if added > 0 { plan.written.push(format!("{label}: added as {name}, {added} frame(s)")); }
        }
    }
    // (a removed layer is its boxes gone on every frame, which the kept layers above already said)
    plan.written.sort();
    Ok(plan)
}

/// a name like `like` (its letters, numbered on) that none of `taken` has
fn fresh_name<'a>(like: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let base = like.trim_end_matches(|c: char| c.is_ascii_digit());
    let taken: BTreeSet<&str> = taken.collect();
    (2..).map(|n| format!("{base}{n}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
}

/// the package with each change made: on its frame a placement takes its new matrix, leaves, or is
/// placed; on the frames after it, each depth has again what the clip had there. nothing else in the
/// package changes. says what came of it that no change asked for, and what could not be written.
pub fn write(swf_bytes: &[u8], changes: &[Change]) -> Result<(Vec<u8>, Vec<String>, Vec<String>)> {
    if changes.is_empty() { return Ok((swf_bytes.to_vec(), Vec::new(), Vec::new())) }
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let version = buf.header.version();
    let ranges = as3c::tags::tag_ranges(&buf.data)?;
    if ranges.len() != parsed.tags.len() { bail!("the package's tags read as {} and {}", ranges.len(), parsed.tags.len()); }
    // (each copy's id made one the package has free)
    let mut ids: HashMap<u16, u16> = HashMap::new();
    let mut free = crate::clip_write::next_id(&buf.data, &ranges)?;
    for c in changes {
        let Change::Copy { id, .. } = c else { continue };
        if ids.contains_key(id) { continue }
        if *id < free { bail!("a copy of a clip is named {id}, which the package uses") }
        ids.insert(*id, free);
        free = free.checked_add(1).ok_or_else(|| anyhow!("the package has no character id left for a copy of a clip"))?;
    }
    let real = |c: &u16| ids.get(c).copied().unwrap_or(*c);
    // (a copy is as long as its clip is made)
    let long = changes.iter().filter_map(|c| { let Change::Copy { of, id, .. } = c else { return None }; let len = |clip: u16| changes.iter().find_map(|c| match c { Change::Length { clip: x, frames } if *x == clip => Some(*frames), _ => None }); len(*of).filter(|_| len(*id).is_none()).map(|frames| Change::Length { clip: *id, frames }) });
    let changes: Vec<Change> = changes.iter().cloned().chain(long).map(|c| {
        let mut c = c;
        match &mut c {
            Change::Move { clip, .. } | Change::Swap { clip, .. } | Change::Gone { clip, .. } | Change::Add { clip, .. } | Change::Clip { clip, .. } | Change::Order { clip, .. } | Change::Fade { clip, .. } | Change::Length { clip, .. } => *clip = real(clip),
            Change::Copy { id, .. } => *id = real(id),
            Change::Point { clip, to, .. } => { *clip = real(clip); *to = real(to); }
        }
        c
    }).collect();
    let mut by_clip: HashMap<u16, Vec<&Change>> = HashMap::new();
    let mut copies: HashMap<u16, Vec<u16>> = HashMap::new();
    for c in &changes {
        match c {
            Change::Move { clip, .. } | Change::Swap { clip, .. } | Change::Gone { clip, .. } | Change::Add { clip, .. } | Change::Clip { clip, .. } | Change::Order { clip, .. } | Change::Fade { clip, .. } | Change::Length { clip, .. } | Change::Point { clip, .. } => by_clip.entry(*clip).or_default().push(c),
            Change::Copy { of, id, .. } => { let l = copies.entry(*of).or_default(); if !l.contains(id) { l.push(*id); } }
        }
    }
    let bitmaps: HashSet<u16> = parsed.tags.iter().filter_map(|t| match t {
        swf::Tag::DefineBits { id, .. } | swf::Tag::DefineBitsJpeg2 { id, .. } => Some(*id),
        swf::Tag::DefineBitsJpeg3(j) => Some(j.id),
        swf::Tag::DefineBitsLossless(l) => Some(l.id),
        _ => None,
    }).collect();
    let sprites: HashSet<u16> = parsed.tags.iter().filter_map(|t| match t { swf::Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
    let (mut notes, mut not) = (Vec::new(), Vec::new());
    let mut out = Vec::with_capacity(buf.data.len() + 1024);
    let (mut done, mut links_at) = (0, 0);
    let none: Vec<&Change> = Vec::new();
    for (t, &(a, b)) in parsed.tags.iter().zip(&ranges) {
        match t {
            swf::Tag::DefineSprite(s) if by_clip.contains_key(&s.id) || copies.contains_key(&s.id) => {
                let head = u16::from_le_bytes([buf.data[a], buf.data[a + 1]]);
                let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
                let raw = &buf.data[body + 4..b];
                let inner = as3c::tags::tag_ranges(raw)?;
                let tags: Vec<&swf::Tag> = s.tags.iter().filter(|t| !matches!(t, swf::Tag::End)).collect();
                if inner.len() != tags.len() { bail!("clip {}'s tags read as {} and {}", s.id, inner.len(), tags.len()); }
                // (the clip, then each copy of it, each with its own changes)
                for id in std::iter::once(s.id).chain(copies.get(&s.id).into_iter().flatten().copied()) {
                    let Some(mine) = by_clip.get(&id) else {
                        if id == s.id { out.extend_from_slice(&buf.data[a..b]); } else { out.extend(crate::clip_write::sprite_tag(id, s.num_frames, raw)); }
                        continue
                    };
                    let (mut said, mut failed) = (Vec::new(), Vec::new());
                    let tags = rewrite(&tags, raw, &inner, if mine.is_empty() { &none } else { mine }, version, &sprites, &bitmaps, &mut said, &mut failed).map_err(|e| anyhow!("clip {id}: {e}"))?;
                    said.dedup();
                    notes.extend(said.into_iter().map(|n| format!("clip {id} {n}")));
                    not.extend(failed.into_iter().map(|n| format!("clip {id} {n}")));
                    let long = mine.iter().find_map(|c| match c { Change::Length { frames, .. } => Some(*frames), _ => None });
                    out.extend(crate::clip_write::sprite_tag(id, long.unwrap_or(s.num_frames), &tags));
                    done += 1;
                }
            }
            _ => out.extend_from_slice(&buf.data[a..b]),
        }
        if matches!(t, swf::Tag::SymbolClass(_)) { links_at = out.len(); }
    }
    if done != by_clip.len() { bail!("the package has no clip {}", by_clip.keys().map(|c| c.to_string()).collect::<Vec<_>>().join(", ")) }
    // (a copy is linked to its class as its clip is)
    let mut links: Vec<(u16, String)> = Vec::new();
    for c in &changes {
        let Change::Copy { of, id, class } = c else { continue };
        let own = || parsed.tags.iter().find_map(|t| match t { swf::Tag::SymbolClass(l) => l.iter().find(|l| l.id == *of).map(|l| l.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string()), _ => None });
        if let Some(class) = class.clone().or_else(own).filter(|_| !links.iter().any(|l| l.0 == *id)) { links.push((*id, class)); }
    }
    if !links.is_empty() {
        let links: Vec<swf::SymbolClassLink> = links.iter().map(|(id, c)| swf::SymbolClassLink { id: *id, class_name: swf::SwfStr::from_utf8_str(c) }).collect();
        let mut tag = Vec::new();
        swf::write::write_tag(&swf::Tag::SymbolClass(links), version, &mut tag).map_err(|e| anyhow!("linking a copy: {e}"))?;
        out.splice(links_at..links_at, tag);
    }
    if let Some(of) = copies.keys().find(|of| !sprites.contains(of)) { bail!("the package has no clip {of} to copy") }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, notes, not))
}

fn plain_place<'a>(action: swf::PlaceObjectAction, depth: u16, matrix: swf::Matrix, name: Option<&'a swf::SwfStr>) -> swf::PlaceObject<'a> {
    swf::PlaceObject {
        version: 2, action, depth, matrix: Some(matrix), color_transform: None, ratio: None, name, clip_depth: None,
        class_name: None, filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false,
        is_bitmap_cached: None, is_visible: None, amf_data: None,
    }
}

/// one clip's tags with its changes: each depth ends each frame as it is wanted there (its matrix,
/// or not there), and as the clip has it where nothing is wanted; a placement that sets a matrix
/// sets the wanted one in place. new placements take depths past every depth the clip uses.
#[allow(clippy::too_many_arguments)]
fn rewrite(tags: &[&swf::Tag], raw: &[u8], inner: &[(usize, usize)], changes: &[&Change], version: u8, sprites: &HashSet<u16>, bitmaps: &HashSet<u16>, notes: &mut Vec<String>, not: &mut Vec<String>) -> Result<Vec<u8>> {
    // (a change on a frame past the clip's last frame end, where its frame count runs on with nothing
    // new placed: that frame's end and the ones before it are written in)
    const SHOW: swf::Tag<'static> = swf::Tag::ShowFrame;
    let long = changes.iter().find_map(|c| match c { Change::Length { frames, .. } => Some(*frames), _ => None });
    let cut = long.and_then(|n| tags.iter().enumerate().filter(|(_, t)| matches!(t, swf::Tag::ShowFrame)).nth(n as usize - 1)).map_or(tags.len(), |(i, _)| i + 1);
    let (tags, inner) = (&tags[..cut], &inner[..cut]);
    let shown = tags.iter().filter(|t| matches!(t, swf::Tag::ShowFrame)).count() as u16;
    let last = changes.iter().filter_map(|c| match c {
        Change::Length { frames, .. } => frames.checked_sub(1),
        Change::Move { frame, .. } | Change::Swap { frame, .. } | Change::Gone { frame, .. } | Change::Add { frame, .. } | Change::Clip { frame, .. } | Change::Order { frame, .. } | Change::Fade { frame, .. } => Some(*frame),
        Change::Copy { .. } | Change::Point { .. } => None,
    }).max();
    let more = last.map_or(0, |l| (l + 1).saturating_sub(shown)) as usize;
    let (tags_more, raw_more, inner_more);
    let (tags, raw, inner): (&[&swf::Tag], &[u8], &[(usize, usize)]) = if more == 0 { (tags, raw, inner) } else {
        tags_more = tags.iter().copied().chain(std::iter::repeat_n(&SHOW, more)).collect::<Vec<_>>();
        raw_more = raw.iter().copied().chain(std::iter::repeat_n([0x40u8, 0], more).flatten()).collect::<Vec<u8>>();
        inner_more = inner.iter().copied().chain((0..more).map(|k| (raw.len() + 2 * k, raw.len() + 2 * k + 2))).collect::<Vec<_>>();
        (&tags_more, &raw_more, &inner_more)
    };
    let encode = |tag: &swf::Tag| -> Result<Vec<u8>> {
        let mut out = Vec::new();
        // (a picture placed itself is placed as one, and nothing else is: a swap can change which)
        let kind;
        let tag = match tag {
            swf::Tag::PlaceObject(p) => match p.action {
                swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) if p.has_image != bitmaps.contains(&c) => {
                    let mut p = crate::clip_write::copy(p);
                    p.has_image = !p.has_image;
                    if p.has_image { p.version = p.version.max(3); }
                    kind = swf::Tag::PlaceObject(Box::new(p));
                    &kind
                }
                _ => tag,
            },
            _ => tag,
        };
        swf::write::write_tag(tag, version, &mut out).map_err(|e| anyhow!("writing a clip: {e}"))?;
        Ok(out)
    };
    // what each depth is wanted to be on a frame: Some(matrix, and the character where it is not the
    // clip's), or None for not there
    let mut want: HashMap<(u16, u16), Option<(swf::Matrix, Option<u16>)>> = HashMap::new();
    // new placements: by frame, (chain, shape, name, matrix)
    let mut adds: BTreeMap<u16, Vec<(&str, u16, &str, swf::Matrix)>> = BTreeMap::new();
    for c in changes {
        match c {
            Change::Move { depth, frame, matrix, .. } => { want.insert((*depth, *frame), Some((matrix_of(matrix), None))); }
            Change::Swap { depth, frame, shape, matrix, .. } => { want.insert((*depth, *frame), Some((matrix_of(matrix), Some(*shape)))); }
            Change::Gone { depth, frame, .. } => { want.insert((*depth, *frame), None); }
            Change::Add { chain, frame, shape, name, matrix, .. } => adds.entry(*frame).or_default().push((chain.as_str(), *shape, name.as_str(), matrix_of(matrix))),
            Change::Clip { .. } | Change::Order { .. } | Change::Fade { .. } | Change::Length { .. } | Change::Copy { .. } | Change::Point { .. } => {}
        }
    }
    // (a placement pointed at another clip: what it places, by depth and the clip it placed)
    let points: HashMap<(u16, u16, Option<u16>), u16> = changes.iter().filter_map(|c| match c { Change::Point { depth, from, to, frame, .. } => Some(((*depth, *from, *frame), *to)), _ => None }).collect();
    let used: BTreeSet<u16> = tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => Some(p.depth), _ => None }).collect();
    let deepest = used.iter().next_back().copied().unwrap_or(0);
    let mut chains: BTreeMap<&str, u16> = BTreeMap::new();
    for list in adds.values() { for (chain, ..) in list { let n = chains.len() as u16; chains.entry(chain).or_insert(deepest + 1 + n); } }
    let depth_of = |s: &Slot| match s { Slot::Depth(d) => Some(*d), Slot::Chain(c) => chains.get(c.as_str()).copied() };
    // the depth each placement is written at: the clip's own, unless the stacking wanted puts it elsewhere. the
    // depths keep to the numbers the clip has, handed out bottom to top in the order wanted, where nothing
    // wanted says otherwise in the order they had. a stretch of frames shares one order; the next stretch
    // starts at the first frame that wants its placements the other way round
    let mut numbers: Vec<u16> = used.iter().copied().chain(chains.values().copied()).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let numbering = |pairs: &BTreeSet<(u16, u16)>| -> Option<HashMap<u16, u16>> {
        let mut over: HashMap<u16, Vec<u16>> = HashMap::new();
        let mut under_n: HashMap<u16, usize> = numbers.iter().map(|d| (*d, 0)).collect();
        for (a, b) in pairs { over.entry(*a).or_default().push(*b); *under_n.entry(*b).or_default() += 1; }
        let mut ready: BTreeSet<u16> = under_n.iter().filter(|(_, n)| **n == 0).map(|(d, _)| *d).collect();
        let mut stacked = Vec::with_capacity(under_n.len());
        while let Some(d) = ready.pop_first() {
            stacked.push(d);
            for o in over.get(&d).into_iter().flatten() {
                let n = under_n.get_mut(o)?;
                *n -= 1;
                if *n == 0 { ready.insert(*o); }
            }
        }
        (stacked.len() == under_n.len()).then(|| stacked.iter().zip(&numbers).map(|(d, n)| (*d, *n)).collect())
    };
    let mut wanted_at: BTreeMap<u16, BTreeSet<(u16, u16)>> = BTreeMap::new();
    for c in changes {
        let Change::Order { frame, slots, .. } = c else { continue };
        let ds: Vec<u16> = slots.iter().filter_map(&depth_of).collect();
        for w in ds.windows(2) { if w[0] != w[1] { wanted_at.entry(*frame).or_default().insert((w[0], w[1])); } }
    }
    // (the frame each stretch starts on, and its depths as written)
    let mut stretches: Vec<(u16, HashMap<u16, u16>)> = Vec::new();
    let mut now: BTreeSet<(u16, u16)> = BTreeSet::new();
    let mut from = 0;
    for (f, pairs) in &wanted_at {
        let both: BTreeSet<(u16, u16)> = now.union(pairs).copied().collect();
        if numbering(&both).is_some() { now = both; continue }
        stretches.push((from, numbering(&now).expect("a stretch that stacked")));
        if numbering(pairs).is_none() { bail!("its layers are wanted stacked in an order that goes round on frame {}", f + 1) }
        (now, from) = (pairs.clone(), *f);
    }
    stretches.push((from, numbering(&now).expect("a stretch that stacked")));
    let stretch_of = |f: u16| stretches.iter().rposition(|(s, _)| *s <= f).unwrap_or(0);
    let fin = |f: u16, d: u16| stretches[stretch_of(f)].1.get(&d).copied().unwrap_or(d);
    // a mask of the clip's own masks what it did: the depths up to its last, wherever they are written
    let fin_clip = |f: u16, d: u16, c: Option<u16>| c.map(|c| {
        if stretches[stretch_of(f)].1.iter().all(|(d, n)| d == n) { c }
        else if c <= d { fin(f, d) }
        else { used.range(d + 1..=c).map(|x| fin(f, *x)).max().unwrap_or(fin(f, d)).max(fin(f, d)) }
    });
    // the depths a placement is wanted to mask on a frame, as written. a mask is set as a shape is placed, so
    // one whose masking changes is placed again
    let mut clips: HashMap<(u16, u16), Option<u16>> = HashMap::new();
    for c in changes {
        let Change::Clip { at, frame, to, .. } = c else { continue };
        let Some(d) = depth_of(at) else { continue };
        clips.insert((d, *frame), to.as_ref().map(|t| fin(*frame, depth_of(t).unwrap_or(d))));
    }
    // the opacity a placement is wanted at on a frame. it is set by a tag of its own at the frame's end, where
    // what is written differs from what is wanted, so a frame that wants none has the clip's own again
    let fades: HashMap<(u16, u16), Opacity> = changes.iter().filter_map(|c| match c { Change::Fade { at, frame, to, .. } => Some(((depth_of(at)?, *frame), *to)), _ => None }).collect();
    let plain = swf::ColorTransform::IDENTITY;
    let mut has_look: BTreeMap<u16, swf::ColorTransform> = BTreeMap::new();
    let names: Vec<Vec<u8>> = adds.values().flatten().map(|(_, _, name, _)| name.as_bytes().to_vec()).collect();
    let mut name_at: HashMap<&str, &swf::SwfStr> = HashMap::new();
    for ((_, _, name, _), bytes) in adds.values().flatten().zip(&names) { name_at.entry(name).or_insert(swf::SwfStr::from_bytes(bytes)); }

    // each depth as the clip has it (the whole placement, so one taken off can be put back), and as written
    let mut had: BTreeMap<u16, swf::PlaceObject> = BTreeMap::new();
    let mut has: BTreeMap<u16, (swf::Matrix, u16)> = BTreeMap::new();
    let mut has_clip: BTreeMap<u16, Option<u16>> = BTreeMap::new();
    let char_of = |p: &swf::PlaceObject| match p.action { swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) => c, _ => 0 };
    let mut added: BTreeMap<u16, (swf::Matrix, Option<u16>)> = BTreeMap::new();
    let mut placed_as: HashMap<u16, (u16, String)> = HashMap::new();
    let frames_n = tags.iter().filter(|t| matches!(t, swf::Tag::ShowFrame)).count() as u16;
    let mut frame: u16 = 0;
    let mut out = Vec::with_capacity(raw.len() + 256);
    for (t, &(a, b)) in tags.iter().zip(inner) {
        match t {
            swf::Tag::PlaceObject(po) => {
                let pointed = match po.action {
                    swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) => points.get(&(po.depth, c, Some(frame))).or_else(|| points.get(&(po.depth, c, None))).map(|to| {
                        let mut p = crate::clip_write::copy(po);
                        p.action = if matches!(po.action, swf::PlaceObjectAction::Place(_)) { swf::PlaceObjectAction::Place(*to) } else { swf::PlaceObjectAction::Replace(*to) };
                        p
                    }),
                    _ => None,
                };
                let po: &swf::PlaceObject = pointed.as_ref().unwrap_or(po);
                let d = po.depth;
                // the clip's own state, whatever is written: each depth as a whole placement of what is there now
                match po.action {
                    swf::PlaceObjectAction::Place(_) => { let mut p = crate::clip_write::copy(po); p.matrix = Some(po.matrix.unwrap_or(swf::Matrix::IDENTITY)); had.insert(d, p); }
                    swf::PlaceObjectAction::Replace(c) => match had.get_mut(&d) {
                        Some(was) => { crate::clip_write::merge(was, po); was.action = swf::PlaceObjectAction::Place(c); }
                        None => { let mut p = crate::clip_write::copy(po); p.action = swf::PlaceObjectAction::Place(c); p.matrix = Some(po.matrix.unwrap_or(swf::Matrix::IDENTITY)); had.insert(d, p); }
                    },
                    swf::PlaceObjectAction::Modify => if let Some(was) = had.get_mut(&d) { crate::clip_write::merge(was, po); },
                    swf::PlaceObjectAction::None => {}
                }
                let wanted = want.get(&(d, frame)).copied();
                let is_place = matches!(po.action, swf::PlaceObjectAction::Place(_));
                // (not there this frame, or taken off before: the frame's end settles it)
                if wanted == Some(None) || (!has.contains_key(&d) && !is_place) { continue }
                let own_clip = fin_clip(frame, d, po.clip_depth);
                let places = matches!(po.action, swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_));
                let sets = is_place || po.matrix.is_some() || places;
                let m = had.get(&d).and_then(|p| p.matrix).unwrap_or(swf::Matrix::IDENTITY);
                let own = had.get(&d).map(char_of).unwrap_or(0);
                let (target, shown) = wanted.flatten().map(|(m, c)| (m, c.unwrap_or(own))).unwrap_or((m, own));
                // (a placement that only moves leaves a swapped character for the frame's end to settle)
                let shown = if places { shown } else { has.get(&d).map(|h| h.1).unwrap_or(own) };
                // (a fresh placement is placed masking what it is wanted to; any other leaves that to the frame's end)
                let clip = if is_place { clips.get(&(d, frame)).copied().unwrap_or(own_clip) } else { own_clip.or(has_clip.get(&d).copied().flatten()) };
                let reclip = is_place && clip != own_clip;
                if (sets && (target != po.matrix.unwrap_or(swf::Matrix::IDENTITY) || (places && shown != char_of(po)))) || reclip {
                    let mut p = crate::clip_write::copy(po);
                    p.matrix = Some(target);
                    p.action = match po.action {
                        swf::PlaceObjectAction::Place(_) => swf::PlaceObjectAction::Place(shown),
                        swf::PlaceObjectAction::Replace(_) => swf::PlaceObjectAction::Replace(shown),
                        a => a,
                    };
                    p.depth = fin(frame, d);
                    p.clip_depth = if is_place { clip } else { own_clip };
                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(p)))?);
                } else if fin(frame, d) != d || own_clip != po.clip_depth {
                    let mut p = crate::clip_write::copy(po);
                    p.depth = fin(frame, d);
                    p.clip_depth = own_clip;
                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(p)))?);
                } else if pointed.is_some() {
                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(crate::clip_write::copy(po))))?);
                } else {
                    out.extend_from_slice(&raw[a..b]);
                }
                if sets { has.insert(d, (target, shown)); }
                if sets || po.clip_depth.is_some() { has_clip.insert(d, clip); }
                if is_place || po.color_transform.is_some() { has_look.insert(d, po.color_transform.unwrap_or(plain)); }
            }
            swf::Tag::RemoveObject(ro) => {
                had.remove(&ro.depth);
                has_clip.remove(&ro.depth);
                if has.remove(&ro.depth).is_some() {
                    if fin(frame, ro.depth) == ro.depth { out.extend_from_slice(&raw[a..b]); } else { out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: fin(frame, ro.depth), character_id: ro.character_id }))?); }
                }
            }
            swf::Tag::ShowFrame => {
                // each depth the clip has, as it is wanted at this frame's end
                for (d, p) in &had {
                    let m = p.matrix.unwrap_or(swf::Matrix::IDENTITY);
                    let own = char_of(p);
                    match want.get(&(*d, frame)).copied() {
                        Some(None) => if has.remove(d).is_some() {
                            out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: fin(frame, *d), character_id: None }))?);
                        },
                        wanted => {
                            let target = wanted.flatten().map(|(m, c)| (m, c.unwrap_or(own))).unwrap_or((m, own));
                            match has.get(d) {
                                Some(now) if *now == target => {}
                                Some(now) if now.1 == target.1 => {
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Modify, fin(frame, *d), target.0, None))))?);
                                    has.insert(*d, target);
                                }
                                Some(_) => {
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Replace(target.1), fin(frame, *d), target.0, None))))?);
                                    has.insert(*d, target);
                                }
                                None => {
                                    let mut back = crate::clip_write::copy(p);
                                    back.matrix = Some(target.0);
                                    back.action = swf::PlaceObjectAction::Place(target.1);
                                    back.depth = fin(frame, *d);
                                    back.clip_depth = clips.get(&(*d, frame)).copied().unwrap_or(fin_clip(frame, *d, p.clip_depth));
                                    has_clip.insert(*d, back.clip_depth);
                                    has_look.insert(*d, p.color_transform.unwrap_or(plain));
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(back)))?);
                                    has.insert(*d, target);
                                }
                            }
                            // (masking other depths than it does: taken off and placed again, masking those.
                            // a frame that wants nothing of it has it mask what the package has it mask there,
                            // not what a frame before was set to)
                            let to = clips.get(&(*d, frame)).copied().unwrap_or_else(|| fin_clip(frame, *d, p.clip_depth));
                            if let (to, Some(&(m, c))) = (&to, has.get(d)) {
                                if has_clip.get(d).copied().flatten() != *to {
                                    out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: fin(frame, *d), character_id: None }))?);
                                    let mut back = crate::clip_write::copy(p);
                                    back.depth = fin(frame, *d);
                                    back.matrix = Some(m);
                                    back.action = swf::PlaceObjectAction::Place(c);
                                    back.clip_depth = *to;
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(back)))?);
                                    has_clip.insert(*d, *to);
                                    has_look.insert(*d, p.color_transform.unwrap_or(plain));
                                }
                            }
                            let own = p.color_transform.unwrap_or(plain);
                            let look = match fades.get(&(*d, frame)).map(|to| to.on(own)) {
                                Some(Some((look, over))) => { if over { not.push(format!("frame {}: a picture wanted more opaque than the clip it is in is drawn, so it is as opaque as that lets it be", frame + 1)); } look }
                                Some(None) => { not.push(format!("frame {}: the opacity of a picture its clip draws at none", frame + 1)); own }
                                None => own,
                            };
                            if has_look.get(d).copied().unwrap_or(plain) != look {
                                let mut set = plain_place(swf::PlaceObjectAction::Modify, fin(frame, *d), swf::Matrix::IDENTITY, None);
                                (set.matrix, set.color_transform) = (None, Some(look));
                                out.extend(encode(&swf::Tag::PlaceObject(Box::new(set)))?);
                                has_look.insert(*d, look);
                            }
                        }
                    }
                }
                // the new placements: on where wanted, moved where they change, off where not
                let here: BTreeMap<u16, (u16, &str, swf::Matrix)> = adds.get(&frame).into_iter().flatten()
                    .map(|(chain, shape, name, m)| (chains[chain], (*shape, *name, *m))).collect();
                for (d, (shape, name, m)) in &here {
                    let clip = clips.get(&(*d, frame)).copied().flatten();
                    let look = fades.get(&(*d, frame)).and_then(|to| to.on(plain)).map(|l| l.0);
                    let place = || { let mut p = plain_place(swf::PlaceObjectAction::Place(*shape), fin(frame, *d), *m, name_at.get(name).copied().filter(|_| !name.is_empty())); (p.clip_depth, p.color_transform) = (clip, look); p };
                    let faded = has_look.get(d).copied().unwrap_or(plain) != look.unwrap_or(plain);
                    match added.get(d) {
                        Some(now) if now.1 != clip || placed_as.get(d).is_some_and(|p| p.0 != *shape) => {
                            out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: fin(frame, *d), character_id: None }))?);
                            out.extend(encode(&swf::Tag::PlaceObject(Box::new(place())))?);
                        }
                        Some(now) if now.0 == *m && !faded => {}
                        Some(_) => {
                            let mut set = plain_place(swf::PlaceObjectAction::Modify, fin(frame, *d), *m, None);
                            if faded { set.color_transform = Some(look.unwrap_or(plain)); }
                            out.extend(encode(&swf::Tag::PlaceObject(Box::new(set)))?);
                        }
                        None => out.extend(encode(&swf::Tag::PlaceObject(Box::new(place())))?),
                    }
                    added.insert(*d, (*m, clip));
                    has_look.insert(*d, look.unwrap_or(plain));
                    placed_as.insert(*d, (*shape, name.to_string()));
                }
                let off: Vec<u16> = added.keys().filter(|d| !here.contains_key(d)).copied().collect();
                for d in off {
                    out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: fin(frame, d), character_id: None }))?);
                    added.remove(&d);
                    has_look.remove(&d);
                }
                out.extend_from_slice(&raw[a..b]);
                frame += 1;
                // a new stretch: what it stacks elsewhere is taken off and placed again where it goes, the
                // masks with it (a clip placed again plays from its start)
                if frame < frames_n && stretch_of(frame) != stretch_of(frame - 1) {
                    let was = frame - 1;
                    let mine: Vec<u16> = has.keys().copied().filter(|d| fin(was, *d) != fin(frame, *d) || has_clip.get(d).copied().flatten().is_some()).collect();
                    let new: Vec<u16> = added.iter().filter(|(d, (_, c))| fin(was, **d) != fin(frame, **d) || c.is_some()).map(|(d, _)| *d).collect();
                    for d in mine.iter().chain(&new) { out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: fin(was, *d), character_id: None }))?); }
                    for d in &mine {
                        let (Some(p), Some(&(m, c))) = (had.get(d), has.get(d)) else { continue };
                        if sprites.contains(&c) && fin(was, *d) != fin(frame, *d) { notes.push(format!("frame {}: a clip inside it restacked, playing from its start", frame + 1)); }
                        let mut back = crate::clip_write::copy(p);
                        back.depth = fin(frame, *d);
                        back.matrix = Some(m);
                        back.action = swf::PlaceObjectAction::Place(c);
                        back.clip_depth = clips.get(&(*d, frame)).copied().unwrap_or(fin_clip(frame, *d, p.clip_depth)).filter(|_| has_clip.get(d).copied().flatten().is_some());
                        has_clip.insert(*d, back.clip_depth);
                        has_look.insert(*d, p.color_transform.unwrap_or(plain));
                        out.extend(encode(&swf::Tag::PlaceObject(Box::new(back)))?);
                    }
                    for d in &new {
                        let Some(&(m, c)) = added.get(d) else { continue };
                        let Some((shape, name)) = placed_as.get(d) else { continue };
                        let clip = clips.get(&(*d, frame)).copied().unwrap_or(c);
                        let mut p = plain_place(swf::PlaceObjectAction::Place(*shape), fin(frame, *d), m, name_at.get(name.as_str()).copied().filter(|_| !name.is_empty()));
                        p.clip_depth = clip;
                        out.extend(encode(&swf::Tag::PlaceObject(Box::new(p)))?);
                        added.insert(*d, (m, clip));
                        has_look.insert(*d, plain);
                    }
                }
            }
            _ => out.extend_from_slice(&raw[a..b]),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Affine, b: &Affine) -> bool { a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6) }

    /// a project's entity with one box layer, its keyframes one engine frame each
    fn entity(boxes: &[Option<BoxValues>]) -> Value {
        let mut syms = Vec::new();
        let mut kfs = Vec::new();
        for (i, b) in boxes.iter().enumerate() {
            let sym = b.map(|b| {
                syms.push(serde_json::json!({ "$id": format!("s{i}"), "x": b[0], "y": b[1], "scaleX": b[2], "scaleY": b[3], "rotation": b[4], "pivotX": b[5], "pivotY": b[6] }));
                format!("s{i}")
            });
            kfs.push(serde_json::json!({ "$id": format!("k{i}"), "type": "COLLISION_BOX", "length": 1, "symbol": sym }));
        }
        let ids: Vec<String> = (0..boxes.len()).map(|i| format!("k{i}")).collect();
        serde_json::json!({ "symbols": syms, "keyframes": kfs, "animations": [{ "name": "a", "layers": ["L"] }],
            "layers": [{ "$id": "L", "type": "COLLISION_BOX", "keyframes": ids, "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "collisionBoxType": "HIT_BOX" } } }] })
    }

    /// a layer of a 10x10 box at (5,5) on two clip frames, in a clip placed at 2x and moved by
    /// (100, 0), shifted and mirrored after
    fn layer() -> (Kept, Affine) {
        let placed = Placed { depth: 3, shape: 9, matrix: [10.0, 0.0, 0.0, 10.0, 5.0, 5.0] };
        let read = LayerRead {
            layer: "L".into(), name: "attackBox".into(), occurrence: 0, clip: 1, clip_at: [2.0, 0.0, 0.0, 2.0, 100.0, 0.0], shift: [1.0, -1.0],
            frames: vec![FrameRead { frame: 0, placed: Some(placed) }, FrameRead { frame: 1, placed: Some(placed) }, FrameRead { frame: 2, placed: None }],
        };
        let to_ed = to_editor(&read.clip_at, read.shift, true);
        (Kept { entity: "e".into(), kind: "HIT_BOX".into(), anims: vec!["a".into()], flip: true, step: 1, read, was: vec![] }, to_ed)
    }

    /// the box the unit square makes through `m`, as FrayTools keeps an upright one
    fn rect(m: &Affine) -> BoxValues {
        let pts: Vec<(f64, f64)> = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().map(|&(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])).collect();
        let (x0, x1) = pts.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.0), h.max(p.0)));
        let (y0, y1) = pts.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.1), h.max(p.1)));
        [x0, y0, x1 - x0, y1 - y0, 0.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0]
    }

    #[test]
    fn a_picture_placed_itself_says_so_and_a_shape_swapped_in_for_one_does_not() {
        use crate::package_build::{Clip, Parts, Place, What};
        let place = |what| Place { depth: 1, what, matrix: PLAIN, name: None, alpha: 1.0 };
        let mut parts = Parts::default();
        for key in ["a", "b"] { parts.pictures.insert(key.into(), image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))); }
        parts.clips.push(Clip { frames: vec![vec![place(What::Picture("a".into()))], vec![place(What::Rect([0.0, 0.0, 4.0, 4.0], [9, 9, 9, 255]))]], ..Default::default() });
        // (pictures 1 and 2, shape 3, clip 4)
        let swf = crate::package_build::swf(&parts, 10, 30.0).unwrap();
        let swap = |frame, shape| Change::Swap { clip: 4, depth: 1, frame, shape, matrix: PLAIN };
        let add = Change::Add { clip: 4, chain: "new".into(), frame: 0, shape: 2, name: String::new(), matrix: PLAIN };
        let (out, ..) = write(&swf, &[swap(0, 3), swap(1, 2), add]).unwrap();
        let buf = swf::decompress_swf(&out[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let clip = parsed.tags.iter().find_map(|t| match t { swf::Tag::DefineSprite(s) => Some(s), _ => None }).unwrap();
        let mut said: Vec<(u16, bool)> = clip.tags.iter().filter_map(|t| match t {
            swf::Tag::PlaceObject(p) => match p.action { swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) => Some((c, p.has_image)), _ => None },
            _ => None,
        }).collect();
        said.sort();
        assert_eq!(said, [(2, true), (2, true), (3, false)]);
    }

    #[test]
    fn a_moved_box_a_taken_box_and_a_put_box_each_go_back_to_their_frame() {
        let (mut k, to_ed) = layer();
        let was = rect(&then(&to_ed, &k.read.frames[0].placed.unwrap().matrix));
        k.was = vec![Some(was), Some(was), None];
        // frame 1 twice as wide and 4 down, frame 2 taken off, frame 3 given a box at the origin
        let mut wide = was;
        wide[1] += 4.0;
        wide[2] *= 2.0;
        wide[5] *= 2.0;
        let new = [0.0, 0.0, 6.0, 6.0, 0.0, 3.0, 3.0];
        let p = plan(&[k.clone()], &[("e".into(), entity(&[Some(wide), None, Some(new)]))], &[], &[], &BTreeMap::new()).unwrap();
        assert_eq!(p.changes.len(), 3, "{:?}", p.changes);
        let Change::Move { frame: 0, depth: 3, matrix, .. } = &p.changes[0] else { panic!("{:?}", p.changes[0]) };
        assert!(close(&{ let r = rect(&then(&to_ed, matrix)); [r[0], r[1], r[2], r[3], 0.0, 0.0] }, &[wide[0], wide[1], wide[2], wide[3], 0.0, 0.0]));
        assert_eq!(p.changes[1], Change::Gone { clip: 1, depth: 3, frame: 1 });
        let Change::Add { frame: 2, shape: 9, name, matrix, .. } = &p.changes[2] else { panic!("{:?}", p.changes[2]) };
        assert_eq!(name, "attackBox");
        // (the new box drawn the way the layer's other boxes are: the shape's unit through its matrix)
        let unit = shape_frame(&k, &to_ed).unwrap();
        assert!(close(&then(&then(&to_ed, matrix), &unit), &frame_of(&new)));
        // untouched, nothing to write
        assert!(plan(&[k], &[("e".into(), entity(&[Some(was), Some(was), None]))], &[], &[], &BTreeMap::new()).unwrap().changes.is_empty());
    }

    /// an animation of one layer (`L`) with these keyframes: length, box x, and its tween if it has one
    fn tweening(kfs: &[(u64, f64, Option<&str>)]) -> Value {
        let mut e = entity(&kfs.iter().map(|k| Some([k.1, 0.0, 10.0, 10.0, 0.0, 5.0, 5.0])).collect::<Vec<_>>());
        for (i, (len, _, tween)) in kfs.iter().enumerate() {
            e["keyframes"][i]["length"] = serde_json::json!(len);
            e["keyframes"][i]["tweened"] = serde_json::json!(tween.is_some());
            e["keyframes"][i]["tweenType"] = serde_json::json!(tween.unwrap_or("LINEAR"));
        }
        e
    }

    /// layer L, its box at x 0 on each of `n` frames of clip 1
    fn still(n: u16) -> Kept {
        let placed = Placed { depth: 3, shape: 9, matrix: frame_of(&[0.0, 0.0, 10.0, 10.0, 0.0, 5.0, 5.0]) };
        Kept { entity: "e".into(), kind: "HIT_BOX".into(), anims: vec!["a".into()], flip: false, step: 1, was: vec![Some([0.0, 0.0, 10.0, 10.0, 0.0, 5.0, 5.0]); n as usize],
            read: LayerRead { layer: "L".into(), name: "attackBox".into(), clip: 1, clip_at: PLAIN, frames: (0..n).map(|frame| FrameRead { frame, placed: Some(placed) }).collect(), ..Default::default() } }
    }

    #[test]
    fn a_tweened_box_is_written_where_the_editor_shows_it_on_each_frame() {
        let xs = |e: Value| -> Vec<(u16, f64)> {
            let p = plan(&[still(5)], &[("e".into(), e)], &[], &[], &BTreeMap::new()).unwrap();
            assert!(p.not_written.is_empty(), "{:?}", p.not_written);
            p.changes.iter().map(|c| match c { Change::Move { frame, matrix, .. } => (*frame, (matrix[4] * 1000.0).round() / 1000.0), c => panic!("{c:?}") }).collect()
        };
        assert_eq!(xs(tweening(&[(4, 0.0, Some("LINEAR")), (1, 8.0, None)])), vec![(1, 2.0), (2, 4.0), (3, 6.0), (4, 8.0)]);
        assert_eq!(xs(tweening(&[(4, 0.0, Some("EASE_IN_QUAD")), (1, 8.0, None)])), vec![(1, 0.5), (2, 2.0), (3, 4.5), (4, 8.0)]);
        // the last keyframe goes toward the first, each step held for two frames
        let mut e = tweening(&[(1, 0.0, None), (4, 8.0, Some("LINEAR"))]);
        e["keyframes"][1]["pluginMetadata"] = serde_json::json!({ crate::image_map::META: { "tweenStep": 2 } });
        assert_eq!(xs(e), vec![(1, 8.0), (2, 8.0), (3, 4.0), (4, 4.0)]);
    }

    #[test]
    fn an_animation_cut_short_or_taken_out_leaves_the_rest_of_its_clip_and_says_so() {
        let run = |e: Value| plan(&[still(4)], &[("e".into(), e)], &[], &[], &BTreeMap::new()).unwrap();
        let p = run(tweening(&[(2, 0.0, None)]));
        assert!(p.changes.is_empty() && p.not_written.len() == 1 && p.not_written[0].contains("now 2 frame(s)"), "{p:?}");
        // the animation runs on without this layer: its boxes go
        let mut e = tweening(&[(2, 0.0, None)]);
        e["animations"][0]["layers"] = serde_json::json!(["L", "M"]);
        e["layers"].as_array_mut().unwrap().push(serde_json::json!({ "$id": "M", "type": "IMAGE", "keyframes": ["m"] }));
        e["keyframes"].as_array_mut().unwrap().push(serde_json::json!({ "$id": "m", "length": 4 }));
        let p = run(e.clone());
        assert!(p.changes.len() == 2 && p.not_written.is_empty(), "{p:?}");
        // the layer taken off an animation that is still there, renamed or not: its boxes go
        e["animations"][0]["layers"] = serde_json::json!(["M"]);
        e["layers"].as_array_mut().unwrap().remove(0);
        assert_eq!(run(e.clone()).changes.len(), 4);
        // the animation itself
        e["animations"] = serde_json::json!([]);
        let p = run(e);
        assert!(p.changes.is_empty() && p.not_written.len() == 1 && p.not_written[0].contains("taken out"), "{p:?}");
    }

    #[test]
    fn an_entity_is_found_by_its_layers_where_its_file_went() {
        let e = |l: &str| serde_json::json!({ "layers": [{ "$id": l }] });
        let kept = [("a", "1"), ("a", "2"), ("b", "3"), ("c", "4"), ("d", "5")];
        // a renamed to b's name and b to a's, c gone, d with its layer taken out of it
        let moved = entities_moved(kept.into_iter(), &[("a".into(), e("3")), ("b".into(), e("1")), ("d".into(), e("9"))]);
        assert_eq!(moved, BTreeMap::from([("a".into(), Some("b".into())), ("b".into(), Some("a".into())), ("c".into(), None)]));
    }

    #[test]
    fn a_turned_box_turns_back_in_its_own_frame() {
        let was = [3.0, 4.0, 10.0, 6.0, 30.0, 5.0, 3.0];
        let placed = Placed { depth: 2, shape: 1, matrix: frame_of(&was) };
        let read = LayerRead { layer: "L".into(), name: "customBox".into(), occurrence: 0, clip: 1, clip_at: PLAIN, shift: [0.0; 2], frames: vec![FrameRead { frame: 0, placed: Some(placed) }] };
        let k = Kept { entity: "e".into(), kind: "CUSTOM_BOX_A".into(), anims: vec!["a".into()], flip: false, step: 1, read, was: vec![Some(was)] };
        let now = [3.0, 4.0, 20.0, 6.0, 75.0, 10.0, 3.0];
        let p = plan(&[k], &[("e".into(), entity(&[Some(now)]))], &[], &[], &BTreeMap::new()).unwrap();
        let Change::Move { matrix, .. } = &p.changes[0] else { panic!() };
        assert!(close(matrix, &frame_of(&now)), "{matrix:?}");
    }

    #[test]
    fn two_animations_changing_one_box_differently_is_said() {
        let placed = Placed { depth: 3, shape: 1, matrix: PLAIN };
        let read = |l: &str| LayerRead { layer: l.into(), name: "attackBox".into(), occurrence: 0, clip: 1, clip_at: PLAIN, shift: [0.0; 2], frames: vec![FrameRead { frame: 0, placed: Some(placed) }] };
        let was = [0.0, 0.0, 10.0, 10.0, 0.0, 5.0, 5.0];
        let k = |l: &str| Kept { entity: l.into(), kind: "HIT_BOX".into(), anims: vec!["a".into()], flip: false, step: 1, read: read("L"), was: vec![Some(was)] };
        let moved = |x: f64| { let mut b = was; b[0] = x; entity(&[Some(b)]) };
        for (second, said) in [(2.0, 1), (1.0, 0)] {
            let p = plan(&[k("e1"), k("e2")], &[("e1".into(), moved(1.0)), ("e2".into(), moved(second))], &[], &[], &BTreeMap::new()).unwrap();
            assert!(matches!(&p.changes[..], [Change::Move { matrix, .. }] if matrix[4] == 1.0) && p.not_written.len() == said, "{:?} {:?}", p.changes, p.not_written);
        }
    }

    #[test]
    fn a_new_layer_is_named_and_shaped_after_the_package_s_own() {
        assert_eq!(fresh_name("attackBox", ["attackBox", "attackBox2", "hitBox"].into_iter()), "attackBox3");
        assert_eq!(fresh_name("hitBox4", ["hitBox"].into_iter()), "hitBox2");
    }

    /// a package of one clip (id 2) placing a shape (id 1) at depth 1 over four frames: placed with
    /// `m0` on the first, moved to `m2` on the third
    fn one_clip(m0: swf::Matrix, m2: swf::Matrix) -> Vec<u8> {
        let place = |action, m| swf::Tag::PlaceObject(Box::new(plain_place(action, 1, m, None)));
        let inner = vec![
            place(swf::PlaceObjectAction::Place(1), m0), swf::Tag::ShowFrame, swf::Tag::ShowFrame,
            place(swf::PlaceObjectAction::Modify, m2), swf::Tag::ShowFrame, swf::Tag::ShowFrame,
        ];
        let header = swf::Header {
            compression: swf::Compression::None, version: 10,
            stage_size: swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(100.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(100.0) },
            frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1,
        };
        let tags = vec![swf::Tag::DefineSprite(swf::Sprite { id: 2, num_frames: 4, tags: inner }), swf::Tag::ShowFrame];
        let mut out = Vec::new();
        swf::write_swf(&header, &tags, &mut out).unwrap();
        out
    }

    /// each depth's matrix on each frame of clip 2, by playing its tags
    fn shown(bytes: &[u8]) -> Vec<BTreeMap<u16, swf::Matrix>> {
        let buf = swf::decompress_swf(bytes).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let Some(swf::Tag::DefineSprite(s)) = parsed.tags.iter().find(|t| matches!(t, swf::Tag::DefineSprite(_))) else { panic!("no clip") };
        let (mut now, mut out) = (BTreeMap::new(), Vec::new());
        for t in &s.tags {
            match t {
                swf::Tag::PlaceObject(p) => match p.action {
                    swf::PlaceObjectAction::Place(_) => { now.insert(p.depth, p.matrix.unwrap_or(swf::Matrix::IDENTITY)); }
                    _ => if let (Some(m), true) = (p.matrix, now.contains_key(&p.depth)) { now.insert(p.depth, m); },
                },
                swf::Tag::RemoveObject(r) => { now.remove(&r.depth); }
                swf::Tag::ShowFrame => out.push(now.clone()),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn the_writer_changes_the_frames_it_is_told_and_the_clip_goes_on_as_it_was() {
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let at = |list: &[(u16, f64)]| -> BTreeMap<u16, swf::Matrix> { list.iter().map(|&(d, x)| (d, m(x))).collect() };
        let package = one_clip(m(5.0), m(9.0));
        assert_eq!(shown(&package), vec![at(&[(1, 5.0)]), at(&[(1, 5.0)]), at(&[(1, 9.0)]), at(&[(1, 9.0)])]);
        let mv = |frame, x| Change::Move { clip: 2, depth: 1, frame, matrix: [1.0, 0.0, 0.0, 1.0, x, 0.0] };
        // moved on a frame that has no tag of its own, and on one that does
        assert_eq!(shown(&write(&package, &[mv(1, 7.0)]).unwrap().0), vec![at(&[(1, 5.0)]), at(&[(1, 7.0)]), at(&[(1, 9.0)]), at(&[(1, 9.0)])]);
        assert_eq!(shown(&write(&package, &[mv(2, 1.0)]).unwrap().0), vec![at(&[(1, 5.0)]), at(&[(1, 5.0)]), at(&[(1, 1.0)]), at(&[(1, 9.0)])]);
        // taken off the first two frames, then back as the clip has it; and off the third, where the clip moves it
        let gone = |frame| Change::Gone { clip: 2, depth: 1, frame };
        assert_eq!(shown(&write(&package, &[gone(0), gone(1)]).unwrap().0), vec![at(&[]), at(&[]), at(&[(1, 9.0)]), at(&[(1, 9.0)])]);
        assert_eq!(shown(&write(&package, &[gone(2)]).unwrap().0), vec![at(&[(1, 5.0)]), at(&[(1, 5.0)]), at(&[]), at(&[(1, 9.0)])]);
        // a new placement over two frames, moving between them, past every depth the clip uses
        let add = |frame, x| Change::Add { clip: 2, chain: "n".into(), frame, shape: 1, name: "attackBox2".into(), matrix: [1.0, 0.0, 0.0, 1.0, x, 0.0] };
        assert_eq!(shown(&write(&package, &[add(1, 3.0), add(2, 4.0)]).unwrap().0),
            vec![at(&[(1, 5.0)]), at(&[(1, 5.0), (2, 3.0)]), at(&[(1, 9.0), (2, 4.0)]), at(&[(1, 9.0)])]);
        // nothing to change, the package as it came
        assert_eq!(write(&package, &[]).unwrap().0, package);
    }

    #[test]
    fn an_opacity_is_on_the_frames_it_is_wanted_on_and_leaves_the_clip_s_colours() {
        let write = |changes: &[Change]| super::write(&one_clip(matrix_of(&PLAIN), matrix_of(&PLAIN)), changes).unwrap();
        let read = |bytes: &[u8]| -> Vec<Vec<(f64, [f64; 3], [f64; 3])>> {
            let buf = swf::decompress_swf(bytes).unwrap();
            let parsed = swf::parse_swf(&buf).unwrap();
            let Some(swf::Tag::DefineSprite(s)) = parsed.tags.iter().find(|t| matches!(t, swf::Tag::DefineSprite(_))) else { panic!("no clip") };
            crate::swf_timeline::frames(&s.tags).iter().map(|f| f.iter().map(|p| { let t = p.tint.unwrap_or(crate::swf_timeline::Tint::ID); ((p.alpha * 100.0).round() / 100.0, [t.mul[0], t.mul[1], t.mul[2]], [t.add[0], t.add[1], t.add[2]]) }).collect()).collect()
        };
        let whole = |a: f64| vec![(a, [1.0; 3], [0.0; 3])];
        let fade = |frame, to| Change::Fade { clip: 2, at: Slot::Depth(1), frame, to };
        // one frame of four, which has no placement of its own: whole again after it
        assert_eq!(read(&write(&[fade(1, Opacity::To(0.5))]).0), [whole(1.0), whole(0.5), whole(1.0), whole(1.0)]);
        // a new placement: placed faded, then whole, then gone
        let add = |frame| Change::Add { clip: 2, chain: "n".into(), frame, shape: 1, name: String::new(), matrix: PLAIN };
        let both = |a: f64| vec![whole(1.0)[0], whole(a)[0]];
        assert_eq!(read(&write(&[add(0), add(1), add(2), Change::Fade { clip: 2, at: Slot::Chain("n".into()), frame: 0, to: Opacity::To(0.25) }]).0), [both(0.25), both(1.0), both(1.0), whole(1.0)]);
        // a placement the clip draws tinted and at half by its offset: half that, its colours kept
        let tint = swf::ColorTransform { r_multiply: swf::Fixed8::from_f64(0.5), g_add: 40, a_add: -128, ..swf::ColorTransform::IDENTITY };
        let package = {
            let first = one_clip(matrix_of(&PLAIN), matrix_of(&PLAIN));
            let buf = swf::decompress_swf(&first[..]).unwrap();
            let mut parsed = swf::parse_swf(&buf).unwrap();
            for t in &mut parsed.tags { if let swf::Tag::DefineSprite(s) = t { if let swf::Tag::PlaceObject(p) = &mut s.tags[0] { p.color_transform = Some(tint); } } }
            let h = &buf.header;
            let mut out = Vec::new();
            swf::write_swf(&swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() }, &parsed.tags, &mut out).unwrap();
            out
        };
        let red = |a: f64| vec![(a, [0.5, 1.0, 1.0], [0.0, 40.0, 0.0])];
        for to in [Opacity::Times(0.5), Opacity::To(0.25)] {
            assert_eq!(read(&super::write(&package, &[fade(0, to), fade(2, to)]).unwrap().0), [red(0.25), red(0.5), red(0.25), red(0.5)]);
        }
        // taken off the frame before, it is placed again with its colours, then faded
        assert_eq!(read(&super::write(&package, &[Change::Gone { clip: 2, depth: 1, frame: 0 }, fade(1, Opacity::To(0.25))]).unwrap().0), [vec![], red(0.25), red(0.5), red(0.5)]);
        // more than whole is whole, and said
        let (bytes, _, not) = super::write(&package, &[fade(0, Opacity::Times(3.0))]).unwrap();
        assert_eq!((read(&bytes)[0].clone(), not.len()), (red(1.0), 1), "{not:?}");
    }

    #[test]
    fn a_frame_past_the_clip_s_last_frame_end_is_written_in() {
        // clip 2 runs six frames, its tags ending after four: the last two hold what the fourth shows
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let first = one_clip(m(5.0), m(9.0));
        let buf = swf::decompress_swf(&first[..]).unwrap();
        let mut parsed = swf::parse_swf(&buf).unwrap();
        for t in &mut parsed.tags { if let swf::Tag::DefineSprite(s) = t { s.num_frames = 6; } }
        let mut package = Vec::new();
        let h = &buf.header;
        let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
        swf::write_swf(&header, &parsed.tags, &mut package).unwrap();
        let mv = Change::Move { clip: 2, depth: 1, frame: 5, matrix: [1.0, 0.0, 0.0, 1.0, 3.0, 0.0] };
        let out = write(&package, &[mv]).unwrap().0;
        let at = |x: f64| BTreeMap::from([(1u16, m(x))]);
        assert_eq!(shown(&out), vec![at(5.0), at(5.0), at(9.0), at(9.0), at(9.0), at(3.0)]);
        let read = swf::decompress_swf(&out[..]).unwrap();
        let parsed = swf::parse_swf(&read).unwrap();
        assert!(parsed.tags.iter().any(|t| matches!(t, swf::Tag::DefineSprite(s) if s.id == 2 && s.num_frames == 6)));
    }

    #[test]
    fn a_copy_of_a_clip_is_placed_where_it_is_pointed_and_takes_its_own_changes() {
        // clip 2 places shape 1; clip 3 places clip 2 at depths 1 and 2
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let place = |action, d, x| swf::Tag::PlaceObject(Box::new(plain_place(action, d, m(x), None)));
        let header = swf::Header {
            compression: swf::Compression::None, version: 10,
            stage_size: swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(100.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(100.0) },
            frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1,
        };
        let tags = vec![
            swf::Tag::DefineSprite(swf::Sprite { id: 2, num_frames: 1, tags: vec![place(swf::PlaceObjectAction::Place(1), 1, 5.0), swf::Tag::ShowFrame] }),
            swf::Tag::DefineSprite(swf::Sprite { id: 3, num_frames: 1, tags: vec![place(swf::PlaceObjectAction::Place(2), 1, 0.0), place(swf::PlaceObjectAction::Place(2), 2, 50.0), swf::Tag::ShowFrame] }),
            swf::Tag::SymbolClass(vec![swf::SymbolClassLink { id: 2, class_name: "Move".into() }]),
            swf::Tag::ShowFrame,
        ];
        let mut package = Vec::new();
        swf::write_swf(&header, &tags, &mut package).unwrap();
        let copy = u16::MAX;
        // (the copy is what its clip is, or a class of its own)
        for (class, named) in [(None, "Move"), (Some("Move_2".to_string()), "Move_2")] {
            let out = write(&package, &[Change::Copy { of: 2, id: copy, class }, Change::Point { clip: 3, depth: 2, from: 2, to: copy, frame: Some(0) }]).unwrap().0;
            let read = swf::decompress_swf(&out[..]).unwrap();
            let links: Vec<(u16, String)> = swf::parse_swf(&read).unwrap().tags.iter().filter_map(|t| match t { swf::Tag::SymbolClass(l) => Some(l.iter().map(|l| (l.id, l.class_name.to_string_lossy(swf::UTF_8))).collect::<Vec<_>>()), _ => None }).flatten().collect();
            assert_eq!(links, [(2, "Move".to_string()), (4, named.to_string())]);
        }
        let out = write(&package, &[
            Change::Copy { of: 2, id: copy, class: None },
            Change::Point { clip: 3, depth: 2, from: 2, to: copy, frame: None },
            Change::Move { clip: copy, depth: 1, frame: 0, matrix: [1.0, 0.0, 0.0, 1.0, 7.0, 0.0] },
        ]).unwrap().0;
        let read = swf::decompress_swf(&out[..]).unwrap();
        let parsed = swf::parse_swf(&read).unwrap();
        let clips: BTreeMap<u16, &swf::Sprite> = parsed.tags.iter().filter_map(|t| match t { swf::Tag::DefineSprite(s) => Some((s.id, s)), _ => None }).collect();
        assert_eq!(clips.keys().copied().collect::<Vec<_>>(), vec![2, 3, 4]);
        let placed = |s: &swf::Sprite| s.tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => Some((p.depth, p.action, p.matrix.map(|m| m.tx.to_pixels()))), _ => None }).collect::<Vec<_>>();
        assert_eq!(placed(clips[&2]), vec![(1, swf::PlaceObjectAction::Place(1), Some(5.0))]);
        assert_eq!(placed(clips[&4]), vec![(1, swf::PlaceObjectAction::Place(1), Some(7.0))]);
        assert_eq!(placed(clips[&3]), vec![(1, swf::PlaceObjectAction::Place(2), Some(0.0)), (2, swf::PlaceObjectAction::Place(4), Some(50.0))]);
        // (the copy is defined before the clip that places it)
        let order: Vec<u16> = parsed.tags.iter().filter_map(|t| match t { swf::Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
        assert_eq!(order, vec![2, 4, 3]);
    }

    /// each depth's mask on each frame of clip 2 (the last depth it masks), by playing its tags
    fn masks(bytes: &[u8]) -> Vec<BTreeMap<u16, Option<u16>>> {
        let buf = swf::decompress_swf(bytes).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let Some(swf::Tag::DefineSprite(s)) = parsed.tags.iter().find(|t| matches!(t, swf::Tag::DefineSprite(_))) else { panic!("no clip") };
        let (mut now, mut out) = (BTreeMap::new(), Vec::new());
        for t in &s.tags {
            match t {
                swf::Tag::PlaceObject(p) if matches!(p.action, swf::PlaceObjectAction::Place(_)) => { now.insert(p.depth, p.clip_depth); }
                swf::Tag::RemoveObject(r) => { now.remove(&r.depth); }
                swf::Tag::ShowFrame => out.push(now.clone()),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn a_frame_stacked_again_takes_the_depths_in_the_order_wanted_and_its_mask_masks_its_group() {
        // a mask at depth 1 over pictures at 2 and 3, on two frames; 3 is wanted in the mask's group, 2 over it
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let place = |d: u16, x: f64| swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Place(1), d, m(x), None)));
        let inner = vec![place(1, 1.0), place(2, 2.0), place(3, 3.0), swf::Tag::ShowFrame, swf::Tag::ShowFrame];
        let header = swf::Header {
            compression: swf::Compression::None, version: 10,
            stage_size: swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(100.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(100.0) },
            frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1,
        };
        let mut package = Vec::new();
        swf::write_swf(&header, &[swf::Tag::DefineSprite(swf::Sprite { id: 2, num_frames: 2, tags: inner }), swf::Tag::ShowFrame], &mut package).unwrap();
        let slots = vec![Slot::Depth(1), Slot::Depth(3), Slot::Depth(2)];
        let changes: Vec<Change> = (0..2).flat_map(|f| [Change::Order { clip: 2, frame: f, slots: slots.clone() }, Change::Clip { clip: 2, at: Slot::Depth(1), frame: f, to: Some(Slot::Depth(3)) }]).collect();
        let out = write(&package, &changes).unwrap().0;
        let want = BTreeMap::from([(1u16, m(1.0)), (2, m(3.0)), (3, m(2.0))]);
        assert_eq!(shown(&out), vec![want.clone(), want]);
        assert_eq!(masks(&out)[0], BTreeMap::from([(1u16, Some(2)), (2, None), (3, None)]));
        // nothing wanted otherwise: the package as it was
        let same = write(&package, &[Change::Order { clip: 2, frame: 0, slots: vec![Slot::Depth(1), Slot::Depth(2), Slot::Depth(3)] }]).unwrap().0;
        assert_eq!((shown(&same), masks(&same)), (shown(&package), masks(&package)));
    }

    #[test]
    fn frames_stacked_two_ways_take_their_depths_in_stretches() {
        // pictures at 1, 2 and 3 on four frames, 3 masking 4 (nothing); 2 is wanted over 3 on the first two
        // frames and under it again on the last two, a clip at 3 never moving
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let place = |d: u16, c: u16, x: f64| swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Place(c), d, m(x), None)));
        let clip = swf::Tag::DefineSprite(swf::Sprite { id: 7, num_frames: 1, tags: vec![swf::Tag::ShowFrame] });
        let inner = vec![place(1, 1, 1.0), place(2, 1, 2.0), place(3, 7, 3.0), swf::Tag::ShowFrame, swf::Tag::ShowFrame, swf::Tag::ShowFrame, swf::Tag::ShowFrame];
        let header = swf::Header {
            compression: swf::Compression::None, version: 10,
            stage_size: swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(100.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(100.0) },
            frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1,
        };
        let mut package = Vec::new();
        swf::write_swf(&header, &[swf::Tag::DefineSprite(swf::Sprite { id: 2, num_frames: 4, tags: inner }), clip, swf::Tag::ShowFrame], &mut package).unwrap();
        let order = |f: u16, a: u16, b: u16| Change::Order { clip: 2, frame: f, slots: vec![Slot::Depth(a), Slot::Depth(b)] };
        let changes = vec![order(0, 1, 2), order(0, 3, 2), order(1, 3, 2), order(2, 2, 3), order(3, 2, 3), order(3, 1, 2)];
        let (out, notes, _) = write(&package, &changes).unwrap();
        let swapped = BTreeMap::from([(1u16, m(1.0)), (2, m(3.0)), (3, m(2.0))]);
        let was = BTreeMap::from([(1u16, m(1.0)), (2, m(2.0)), (3, m(3.0))]);
        assert_eq!(shown(&out), vec![swapped.clone(), swapped, was.clone(), was]);
        // (the clip moved back to 3 on frame 3, and so plays from its start there)
        assert_eq!(notes, vec!["clip 2 frame 3: a clip inside it restacked, playing from its start".to_string()]);
    }

    #[test]
    fn a_new_layer_made_a_mask_is_placed_under_what_it_masks() {
        // the clip places depth 1 on every frame; a new layer goes under it and masks it
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let package = one_clip(m(5.0), m(9.0));
        let changes: Vec<Change> = (0..4).flat_map(|f| [
            Change::Add { clip: 2, chain: "n".into(), frame: f, shape: 1, name: String::new(), matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] },
            Change::Order { clip: 2, frame: f, slots: vec![Slot::Chain("n".into()), Slot::Depth(1)] },
            Change::Clip { clip: 2, at: Slot::Chain("n".into()), frame: f, to: Some(Slot::Depth(1)) },
        ]).collect();
        let out = write(&package, &changes).unwrap().0;
        assert_eq!(masks(&out), vec![BTreeMap::from([(1u16, Some(2)), (2, None)]); 4]);
        let was = shown(&package);
        assert_eq!(shown(&out).iter().map(|f| f[&2]).collect::<Vec<_>>(), was.iter().map(|f| f[&1]).collect::<Vec<_>>());
    }

    #[test]
    fn a_placement_made_a_mask_is_placed_again_masking_and_one_made_plain_masks_nothing() {
        let m = |x: f64| matrix_of(&[1.0, 0.0, 0.0, 1.0, x, 0.0]);
        let package = one_clip(m(5.0), m(9.0));
        let clip = |frame, to: Option<u16>| Change::Clip { clip: 2, at: Slot::Depth(1), frame, to: to.map(Slot::Depth) };
        let at = |to: Option<u16>| BTreeMap::from([(1u16, to)]);
        // a mask from its first frame on, where it is placed; from the second on, where it is placed again
        let made = write(&package, &(0..4).map(|f| clip(f, Some(4))).collect::<Vec<_>>()).unwrap().0;
        assert_eq!(masks(&made), vec![at(Some(4)); 4]);
        let later = write(&package, &(1..4).map(|f| clip(f, Some(4))).collect::<Vec<_>>()).unwrap().0;
        assert_eq!(masks(&later), vec![at(None), at(Some(4)), at(Some(4)), at(Some(4))]);
        // still where it was on every frame, and plain again from the third
        assert_eq!(shown(&later), shown(&package));
        // a mask on the first two frames only: the frames that want nothing of it have it as the package does
        let first = write(&package, &[clip(0, Some(4)), clip(1, Some(4))]).unwrap().0;
        assert_eq!(masks(&first), vec![at(Some(4)), at(Some(4)), at(None), at(None)]);
        assert_eq!(shown(&first), shown(&package));
        let plain = write(&made, &[clip(2, None), clip(3, None)]).unwrap().0;
        assert_eq!(masks(&plain), vec![at(Some(4)), at(Some(4)), at(None), at(None)]);
        assert_eq!(shown(&plain), shown(&package));
    }

    #[test]
    fn inverse_undoes() {
        let m = [2.0, 0.5, -0.25, 3.0, 7.0, -4.0];
        assert!(close(&then(&inverse(&m).unwrap(), &m), &PLAIN));
    }
}

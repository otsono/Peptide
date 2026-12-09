//! which placement in a package each frame of a converted animation's pictures was read from, and
//! the way back. a project native to SSF2 keeps this from its import (`Kept`, in `source/images.json`),
//! and when it is published each image layer is compared with that, frame by frame: a picture moved,
//! turned or scaled goes back into the placement it came from, one swapped for another picture has
//! that placement show a shape painting the new one, one taken off a frame is taken off the clip
//! there, and one put on a frame (or a whole new image layer) is placed on the clip there. a change
//! made in the editor's space is carried back through everything the import did to the picture on
//! that frame, read off the frame itself: the clip placement, the shape's fill, and the pose the
//! import gave it. a conversion records while `record` is held.

use crate::box_map::{inverse, then, Affine, Change, Plan};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

/// a picture's pose as an IMAGE keyframe gives it: x, y, scale x, scale y, rotation
pub type Pose = [f64; 5];

const SAME: f64 = 0.005;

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
        Ent { json, layers: by_id("layers"), kfs: by_id("keyframes"), syms: by_id("symbols") }
    }

    /// the picture an image layer shows on each engine frame, and where, as long as the layer runs
    /// (a tween's frames where it puts them)
    fn timeline(&self, layer: &str) -> Vec<Option<(String, Pose)>> {
        let mut out = Vec::new();
        let Some(l) = self.layers.get(layer) else { return out };
        let num = |s: &Value, k: &str| s[k].as_f64().unwrap_or(0.0);
        let full = |s: &Value| -> crate::flatten::Pose { [num(s, "x"), num(s, "y"), num(s, "scaleX"), num(s, "scaleY"), num(s, "rotation"), num(s, "alpha"), num(s, "pivotX"), num(s, "pivotY")] };
        let kfs: Vec<&Value> = l["keyframes"].as_array().into_iter().flatten().filter_map(|k| self.kfs.get(k.as_str()?).copied()).collect();
        for (i, k) in kfs.iter().enumerate() {
            let len = k["length"].as_u64().unwrap_or(1).max(1);
            let sym = k["symbol"].as_str().and_then(|s| self.syms.get(s));
            let next = kfs.get(i + 1).and_then(|n| n["symbol"].as_str()).and_then(|s| self.syms.get(s));
            for j in 0..len {
                out.push(sym.and_then(|s| {
                    let asset = s["imageAsset"].as_str()?.to_string();
                    let a = full(s);
                    let pose = match next {
                        Some(n) if k["tweened"] == true && j > 0 && n["imageAsset"] == s["imageAsset"] => {
                            let (b, t) = (full(n), j as f64 / len as f64);
                            let (x, y) = crate::flatten::tweened_corner(&a, &b, t);
                            let lerp = |i: usize| a[i] + (b[i] - a[i]) * t;
                            [x, y, lerp(2), lerp(3), lerp(4)]
                        }
                        _ => [a[0], a[1], a[2], a[3], a[4]],
                    };
                    Some((asset, pose))
                }));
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
            let was = e.timeline(id);
            let read = by_layer.get(id).map(|r| (*r).clone()).unwrap_or_else(|| LayerRead { layer: id.to_string(), ..Default::default() });
            // (a recorded frame is as many engine frames as the layer runs over the recorded ones)
            let step = if !read.frames.is_empty() && was.len().is_multiple_of(read.frames.len()) { was.len() / read.frames.len() } else { 1 };
            layers.push(Kept { entity: path.clone(), anims: e.anims_of(id), step, read, was });
        }
    }
    layers.sort_by(|a, b| (&a.entity, &a.read.layer).cmp(&(&b.entity, &b.read.layer)));
    Images { layers, painters: painters.clone() }
}

/// the editor's space to a clip's on a frame, and that frame: read off a frame of the layer (or
/// of another layer of its animation) where the import placed a picture of the package
fn clip_space(src: &Src, was: &(String, Pose)) -> Option<Affine> {
    Some(then(&then(&src.matrix, &src.fill), &inverse(&drawn(&was.1))?))
}

/// each picture of the project that differs from how it was imported, frame by frame, as the
/// changes to the placements it goes back to. `painters` gives the shape that paints each picture
/// the project uses (by its image file's guid), the package's own and any put in for it.
/// frames of the editor that show one frame of the package's clip have to agree.
pub fn plan(kept: &Images, entities: &[(String, Value)], painters: &HashMap<String, Painter>) -> Result<Plan> {
    let mut plan = Plan::default();
    // what each placement on each clip frame is set to, and by which layer's frame
    let mut set: BTreeMap<(u16, u16, String), (Option<Change>, String)> = BTreeMap::new();
    let ents: HashMap<&str, Ent> = entities.iter().map(|(p, j)| (p.as_str(), Ent::of(j))).collect();
    // each animation's frames: where the clip has a frame of its own, the clip, its frame and the
    // editor's space to the clip's there
    let mut spaces: HashMap<(&str, &str), BTreeMap<usize, (u16, u16, Affine)>> = HashMap::new();
    for k in &kept.layers {
        for (r, s) in k.read.frames.iter().enumerate() {
            let (Some(s), Some(w)) = (s, k.was.get(r * k.step).cloned().flatten()) else { continue };
            let Some(space) = clip_space(s, &w) else { continue };
            for a in &k.anims { spaces.entry((k.entity.as_str(), a.as_str())).or_default().entry(r * k.step).or_insert((s.clip, s.frame, space)); }
        }
    }
    let mut want = |key: (u16, u16, String), change: Option<Change>, by: String, plan: &mut Plan| {
        match set.get(&key) {
            Some((other, who)) if *other != change => plan.not_written.push(format!("{by}: shows one frame of the package's clip with {who}, set differently")),
            Some(_) => {}
            None => {
                if let Some(c) = &change { plan.changes.push(c.clone()); }
                set.insert(key, (change, by));
            }
        }
    };
    let mut layers_done = std::collections::BTreeSet::new();
    for k in &kept.layers {
        layers_done.insert((k.entity.as_str(), k.read.layer.as_str()));
        let Some(e) = ents.get(k.entity.as_str()) else { continue };
        let label = format!("{} {}", k.entity, k.anims.first().map(String::as_str).unwrap_or(&k.read.layer));
        let line = e.timeline(&k.read.layer);
        let mut changed = 0;
        let step = k.step.max(1);
        let edited_at = |i: usize| match (line.get(i).cloned().flatten(), k.was.get(i).cloned().flatten()) { (Some(n), Some(w)) => !same(&n, &w), (None, None) => false, _ => true };
        for i in 0..line.len().max(k.was.len()) {
            let (now, was) = (line.get(i).cloned().flatten(), k.was.get(i).cloned().flatten());
            let edited = edited_at(i);
            let by = format!("{label} frame {}", i + 1);
            // (an engine frame inside one recorded frame goes with the frame it starts on)
            if i % step != 0 {
                if edited && !edited_at(i - i % step) { plan.not_written.push(format!("{by}: falls inside one frame of the package's clip, whose first engine frame is unchanged")); }
                continue
            }
            let src = k.read.frames.get(i / step).copied().flatten();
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
                    if change.is_some() { changed += 1; }
                    want(key, change, by, &mut plan);
                }
                // nothing here before: a picture put on is placed on the clip, as this layer's own
                (None, None) if edited => {
                    let Some(n) = &now else { continue };
                    let Some(&(clip, frame, space)) = k.anims.iter().find_map(|a| spaces.get(&(k.entity.as_str(), a.as_str()))?.get(&i)) else {
                        plan.not_written.push(format!("{by}: a frame the package's clip has no frame of its own for"));
                        continue
                    };
                    let Some(&(shape, fill)) = painters.get(&n.0) else { plan.not_written.push(format!("{by}: a picture the package has no shape for")); continue };
                    let Some(unfill) = inverse(&fill) else { continue };
                    let matrix = then(&space, &then(&drawn(&n.1), &unfill));
                    want((clip, frame, k.read.layer.to_string()), Some(Change::Add { clip, chain: k.read.layer.clone(), frame, shape, name: String::new(), matrix }), by, &mut plan);
                    changed += 1;
                }
                (_, _) if edited && k.read.held.contains(&(i / step)) => plan.not_written.push(format!("{by}: held over from a frame before, where the package's clip places nothing new")),
                (_, _) if edited && k.read.merged.contains(&(i / step)) => plan.not_written.push(format!("{by}: a picture the import drew from several of the package's pieces")),
                (_, _) if edited => plan.not_written.push(format!("{by}: drawn by a clip inside the animation")),
                _ => {}
            }
        }
        if changed > 0 { plan.written.push(format!("{label}: {changed} picture frame(s)")); }
    }
    // image layers the import did not make: placed on the clip their animation shows
    for (path, e) in &ents {
        for (id, l) in &e.layers {
            if l["type"] != "IMAGE" || layers_done.contains(&(*path, *id)) { continue }
            let anims = e.anims_of(id);
            let label = format!("{path} {} {}", anims.first().map(String::as_str).unwrap_or(""), l["name"].as_str().unwrap_or(id));
            let mut added = 0;
            let line = e.timeline(id);
            for (i, n) in line.iter().enumerate() {
                let Some(n) = n else { continue };
                let by = format!("{label} frame {}", i + 1);
                let Some(&(clip, frame, space)) = anims.iter().find_map(|a| spaces.get(&(*path, a.as_str()))?.get(&i)) else {
                    // (an engine frame inside one of the clip's goes with the frame it starts on)
                    if (0..i).rev().find(|j| anims.iter().any(|a| spaces.get(&(*path, a.as_str())).is_some_and(|s| s.contains_key(j)))).is_some_and(|j| line.get(j) == Some(&Some(n.clone()))) { continue }
                    plan.not_written.push(format!("{by}: a frame the package's clip has no frame of its own for"));
                    continue
                };
                let Some(&(shape, fill)) = painters.get(&n.0) else { plan.not_written.push(format!("{by}: a picture the package has no shape for")); continue };
                let Some(unfill) = inverse(&fill) else { continue };
                let matrix = then(&space, &then(&drawn(&n.1), &unfill));
                want((clip, frame, id.to_string()), Some(Change::Add { clip, chain: id.to_string(), frame, shape, name: String::new(), matrix }), by, &mut plan);
                added += 1;
            }
            if added > 0 { plan.written.push(format!("{label}: added, {added} frame(s)")); }
        }
    }
    plan.written.sort();
    Ok(plan)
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
            let line = e.timeline(id);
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
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1,
            read: LayerRead { layer: "L".into(), frames: vec![src(0), src(1), src(2)], held: Vec::new(), merged: Vec::new() },
            was: vec![Some(("a".into(), was)); 3] }], painters: BTreeMap::new() };
        let moved = at(&[2.0, 0.0, 0.0, 2.0, 30.0, 20.0]);
        let now = entity(&[Some(("a", moved)), Some(("b", was)), None]);
        let painters = HashMap::from([("b".to_string(), (9u16, [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]))]);
        let p = plan(&kept, &[("e".into(), now)], &painters).unwrap();
        let close = |a: &Affine, b: &Affine| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        match &p.changes[0] { Change::Move { frame: 0, depth: 3, matrix, .. } => assert!(close(matrix, &[2.0, 0.0, 0.0, 2.0, 30.0, 20.0]), "{matrix:?}"), c => panic!("{c:?}") }
        // (shape 9 paints its picture at half size, so it is placed at twice the scale)
        match &p.changes[1] { Change::Swap { frame: 1, shape: 9, matrix, .. } => assert!(close(matrix, &[4.0, 0.0, 0.0, 4.0, 10.0, 20.0]), "{matrix:?}"), c => panic!("{c:?}") }
        assert!(matches!(p.changes[2], Change::Gone { frame: 2, depth: 3, .. }));
        assert!(p.not_written.is_empty(), "{:?}", p.not_written);
    }

    #[test]
    fn two_frames_of_one_clip_frame_set_differently_are_said_not_written() {
        let src = Some(Src { clip: 5, frame: 0, depth: 3, shape: 7, matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        let was: Pose = [0.0, 0.0, 1.0, 1.0, 0.0];
        let kept = Images { layers: vec![Kept { entity: "e".into(), anims: vec!["stand".into()], step: 1,
            read: LayerRead { layer: "L".into(), frames: vec![src, src], held: Vec::new(), merged: Vec::new() }, was: vec![Some(("a".into(), was)); 2] }], painters: BTreeMap::new() };
        let now = entity(&[Some(("a", was)), Some(("a", [5.0, 0.0, 1.0, 1.0, 0.0]))]);
        let p = plan(&kept, &[("e".into(), now)], &HashMap::new()).unwrap();
        assert!(p.changes.is_empty());
        assert_eq!(p.not_written.len(), 1);
    }
}

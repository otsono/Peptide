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
use std::collections::{BTreeMap, BTreeSet, HashMap};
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

fn matrix_of(m: &Affine) -> swf::Matrix {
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
pub(crate) fn then(p: &Affine, q: &Affine) -> Affine {
    [
        p[0] * q[0] + p[2] * q[1],
        p[1] * q[0] + p[3] * q[1],
        p[0] * q[2] + p[2] * q[3],
        p[1] * q[2] + p[3] * q[3],
        p[0] * q[4] + p[2] * q[5] + p[4],
        p[1] * q[4] + p[3] * q[5] + p[5],
    ]
}

pub(crate) fn inverse(m: &Affine) -> Option<Affine> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 { return None }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// the unit square onto a box as FrayTools draws it: `width` by `height` from (x, y), turned
/// `rotation` degrees (clockwise, y down) about (x + pivot x, y + pivot y)
fn frame_of(b: &BoxValues) -> Affine {
    let (sin, cos) = b[4].to_radians().sin_cos();
    let turn: Affine = [cos, sin, -sin, cos, 0.0, 0.0];
    let (px, py) = (b[5], b[6]);
    let sized: Affine = [b[2], 0.0, 0.0, b[3], -px, -py];
    then(&[1.0, 0.0, 0.0, 1.0, b[0] + px, b[1] + py], &then(&turn, &sized))
}

fn same(a: &BoxValues, b: &BoxValues) -> bool { a.iter().zip(b).all(|(x, y)| (x - y).abs() < SAME) }

/// an entity with its layers and keyframes found by id
struct Ent<'a> { json: &'a Value, layers: HashMap<&'a str, &'a Value>, kfs: HashMap<&'a str, &'a Value>, syms: HashMap<&'a str, &'a Value> }

impl<'a> Ent<'a> {
    fn of(json: &'a Value) -> Ent<'a> {
        let by_id = |key: &str| -> HashMap<&'a str, &'a Value> { json[key].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
        Ent { json, layers: by_id("layers"), kfs: by_id("keyframes"), syms: by_id("symbols") }
    }

    /// the box a layer shows on each engine frame, as long as the layer runs
    fn timeline(&self, layer: &str) -> Vec<Option<BoxValues>> {
        let mut out = Vec::new();
        let Some(l) = self.layers.get(layer) else { return out };
        let num = |s: &Value, k: &str| s[k].as_f64().unwrap_or(0.0);
        for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| self.kfs.get(k.as_str()?)) {
            let b = k["symbol"].as_str().and_then(|s| self.syms.get(s))
                .map(|s| [num(s, "x"), num(s, "y"), num(s, "scaleX"), num(s, "scaleY"), num(s, "rotation"), num(s, "pivotX"), num(s, "pivotY")]);
            for _ in 0..k["length"].as_u64().unwrap_or(1) { out.push(b); }
        }
        out
    }

    /// the animations a layer is on
    fn anims_of(&self, layer: &str) -> Vec<String> {
        self.json["animations"].as_array().into_iter().flatten()
            .filter(|a| a["layers"].as_array().is_some_and(|ls| ls.iter().any(|l| l == layer)))
            .filter_map(|a| a["name"].as_str().map(str::to_string)).collect()
    }

    fn kind_of(&self, layer: &str) -> String {
        self.layers.get(layer).and_then(|l| l["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["collisionBoxType"].as_str()).unwrap_or("").to_string()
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
                if e.layers[id]["type"] == "COLLISION_BOX" && line.iter().any(Option::is_some) {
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
}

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
/// to the placements it goes back to. two boxes that go back to one placement on one frame have to agree.
pub fn plan(kept: &[Kept], entities: &[(String, Value)]) -> Result<Plan> {
    let mut plan = Plan::default();
    let mut at: BTreeMap<(u16, u16, u16), (Option<Affine>, String)> = BTreeMap::new();
    let mut put = |key: (u16, u16, u16), want: Option<Affine>, by: &str, plan: &mut Plan| -> Result<()> {
        match at.get(&key) {
            Some((other, who)) if match (other, &want) { (Some(a), Some(b)) => a.iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-3), (None, None) => false, _ => true } => {
                bail!("{by} and {who} are one box of the package on its frame {}, changed differently: make them the same", key.2 + 1)
            }
            Some(_) => {}
            None => {
                at.insert(key, (want, by.to_string()));
                plan.changes.push(match want {
                    Some(matrix) => Change::Move { clip: key.0, depth: key.1, frame: key.2, matrix },
                    None => Change::Gone { clip: key.0, depth: key.1, frame: key.2 },
                });
            }
        }
        Ok(())
    };
    let ents: HashMap<&str, Ent> = entities.iter().map(|(p, j)| (p.as_str(), Ent::of(j))).collect();
    for k in kept {
        let Some(e) = ents.get(k.entity.as_str()) else { continue };
        let label = format!("{} {}", k.entity, k.anims.first().map(String::as_str).unwrap_or(&k.read.layer));
        let line = e.timeline(&k.read.layer);
        if k.read.frames.is_empty() {
            if line != k.was { plan.not_written.push(format!("{label}: a box layer the package has no box for")); }
            continue
        }
        let to_ed = to_editor(&k.read.clip_at, k.read.shift, k.flip);
        let Some(back) = inverse(&to_ed) else { continue };
        let mut changed = 0;
        for (i, f) in k.read.frames.iter().enumerate() {
            let now = line.get(i * k.step as usize).copied().flatten();
            let was = k.was[i];
            match (was, now, f.placed) {
                (Some(w), Some(n), Some(p)) if !same(&w, &n) => {
                    let Some(undo) = inverse(&frame_of(&w)) else { plan.not_written.push(format!("{label}: a box imported with no size")); continue };
                    let m = then(&back, &then(&then(&frame_of(&n), &undo), &then(&to_ed, &p.matrix)));
                    put((k.read.clip, p.depth, f.frame), Some(m), &label, &mut plan)?;
                    changed += 1;
                }
                (Some(_), None, Some(p)) => { put((k.read.clip, p.depth, f.frame), None, &label, &mut plan)?; changed += 1; }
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
    // layers the import did not make: placed as a new instance named the way the package names
    // that kind, on the clip the animation shows
    let known: BTreeSet<(&str, &str)> = kept.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str())).collect();
    for (path, e) in &ents {
        for (id, l) in &e.layers {
            if l["type"] != "COLLISION_BOX" || known.contains(&(*path, *id)) { continue }
            let line = e.timeline(id);
            if line.iter().all(Option::is_none) { continue }
            let kind = e.kind_of(id);
            let anims = e.anims_of(id);
            let label = format!("{path} {} {}", anims.first().map(String::as_str).unwrap_or(""), l["name"].as_str().unwrap_or(id));
            // the animation's clip, from a layer the import made on it
            let Some(host) = kept.iter().find(|k| k.entity == *path && !k.read.frames.is_empty() && k.anims.iter().any(|a| anims.contains(a))) else {
                plan.not_written.push(format!("{label}: a box layer on an animation with no box of the package"));
                continue
            };
            // the kind's name and shape, from a box of that kind the package has (on this clip first)
            let Some(like) = kept.iter().filter(|k| k.kind == kind && k.read.frames.iter().any(|f| f.placed.is_some()))
                .min_by_key(|k| (k.read.clip != host.read.clip, k.entity != *path)) else {
                plan.not_written.push(format!("{label}: the package has no box of this kind to name and shape a new one after"));
                continue
            };
            let like_ed = to_editor(&like.read.clip_at, like.read.shift, like.flip);
            let Some((shape, unit_back)) = like.read.frames.iter().find_map(|f| f.placed.map(|p| p.shape)).zip(shape_frame(like, &like_ed).and_then(|u| inverse(&u))) else { continue };
            let name = fresh_name(&like.read.name, kept.iter().filter(|k| k.read.clip == host.read.clip).map(|k| k.read.name.as_str()));
            let to_ed = to_editor(&host.read.clip_at, host.read.shift, host.flip);
            let Some(back) = inverse(&to_ed) else { continue };
            let mut added = 0;
            for (i, f) in host.read.frames.iter().enumerate() {
                let Some(n) = line.get(i * host.step as usize).copied().flatten() else { continue };
                plan.changes.push(Change::Add { clip: host.read.clip, chain: id.to_string(), frame: f.frame, shape, name: name.clone(), matrix: then(&back, &then(&frame_of(&n), &unit_back)) });
                added += 1;
            }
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
/// package changes.
pub fn write(swf_bytes: &[u8], changes: &[Change]) -> Result<Vec<u8>> {
    if changes.is_empty() { return Ok(swf_bytes.to_vec()) }
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let version = buf.header.version();
    let ranges = crate::clip_write::tag_ranges(&buf.data)?;
    if ranges.len() != parsed.tags.len() { bail!("the package's tags read as {} and {}", ranges.len(), parsed.tags.len()); }
    let mut by_clip: HashMap<u16, Vec<&Change>> = HashMap::new();
    for c in changes {
        let (Change::Move { clip, .. } | Change::Swap { clip, .. } | Change::Gone { clip, .. } | Change::Add { clip, .. }) = c;
        by_clip.entry(*clip).or_default().push(c);
    }
    let mut out = Vec::with_capacity(buf.data.len() + 1024);
    let mut done = 0;
    for (t, &(a, b)) in parsed.tags.iter().zip(&ranges) {
        match t {
            swf::Tag::DefineSprite(s) if by_clip.contains_key(&s.id) => {
                let head = u16::from_le_bytes([buf.data[a], buf.data[a + 1]]);
                let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
                let raw = &buf.data[body + 4..b];
                let inner = crate::clip_write::tag_ranges(raw)?;
                let tags: Vec<&swf::Tag> = s.tags.iter().filter(|t| !matches!(t, swf::Tag::End)).collect();
                if inner.len() != tags.len() { bail!("clip {}'s tags read as {} and {}", s.id, inner.len(), tags.len()); }
                let tags = rewrite(&tags, raw, &inner, &by_clip[&s.id], version)?;
                out.extend(crate::clip_write::sprite_tag(s.id, s.num_frames, &tags));
                done += 1;
            }
            _ => out.extend_from_slice(&buf.data[a..b]),
        }
    }
    if done != by_clip.len() { bail!("the package has no clip {}", by_clip.keys().map(|c| c.to_string()).collect::<Vec<_>>().join(", ")) }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok(swf_out)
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
fn rewrite(tags: &[&swf::Tag], raw: &[u8], inner: &[(usize, usize)], changes: &[&Change], version: u8) -> Result<Vec<u8>> {
    let encode = |tag: &swf::Tag| -> Result<Vec<u8>> {
        let mut out = Vec::new();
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
        }
    }
    let deepest = tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => Some(p.depth), _ => None }).max().unwrap_or(0);
    let mut chains: BTreeMap<&str, u16> = BTreeMap::new();
    for list in adds.values() { for (chain, ..) in list { let n = chains.len() as u16; chains.entry(chain).or_insert(deepest + 1 + n); } }
    let names: Vec<Vec<u8>> = adds.values().flatten().map(|(_, _, name, _)| name.as_bytes().to_vec()).collect();
    let mut name_at: HashMap<&str, &swf::SwfStr> = HashMap::new();
    for ((_, _, name, _), bytes) in adds.values().flatten().zip(&names) { name_at.entry(name).or_insert(swf::SwfStr::from_bytes(bytes)); }

    // each depth as the clip has it (the whole placement, so one taken off can be put back), and as written
    let mut had: BTreeMap<u16, swf::PlaceObject> = BTreeMap::new();
    let mut has: BTreeMap<u16, (swf::Matrix, u16)> = BTreeMap::new();
    let char_of = |p: &swf::PlaceObject| match p.action { swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) => c, _ => 0 };
    let mut added: BTreeMap<u16, swf::Matrix> = BTreeMap::new();
    let mut frame: u16 = 0;
    let mut out = Vec::with_capacity(raw.len() + 256);
    for (t, &(a, b)) in tags.iter().zip(inner) {
        match t {
            swf::Tag::PlaceObject(po) => {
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
                let places = matches!(po.action, swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_));
                let sets = is_place || po.matrix.is_some() || places;
                let m = had.get(&d).and_then(|p| p.matrix).unwrap_or(swf::Matrix::IDENTITY);
                let own = had.get(&d).map(char_of).unwrap_or(0);
                let (target, shown) = wanted.flatten().map(|(m, c)| (m, c.unwrap_or(own))).unwrap_or((m, own));
                // (a placement that only moves leaves a swapped character for the frame's end to settle)
                let shown = if places { shown } else { has.get(&d).map(|h| h.1).unwrap_or(own) };
                if sets && (target != po.matrix.unwrap_or(swf::Matrix::IDENTITY) || (places && shown != char_of(po))) {
                    let mut p = crate::clip_write::copy(po);
                    p.matrix = Some(target);
                    p.action = match po.action {
                        swf::PlaceObjectAction::Place(_) => swf::PlaceObjectAction::Place(shown),
                        swf::PlaceObjectAction::Replace(_) => swf::PlaceObjectAction::Replace(shown),
                        a => a,
                    };
                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(p)))?);
                } else {
                    out.extend_from_slice(&raw[a..b]);
                }
                if sets { has.insert(d, (target, shown)); }
            }
            swf::Tag::RemoveObject(ro) => {
                had.remove(&ro.depth);
                if has.remove(&ro.depth).is_some() { out.extend_from_slice(&raw[a..b]); }
            }
            swf::Tag::ShowFrame => {
                // each depth the clip has, as it is wanted at this frame's end
                for (d, p) in &had {
                    let m = p.matrix.unwrap_or(swf::Matrix::IDENTITY);
                    let own = char_of(p);
                    match want.get(&(*d, frame)).copied() {
                        Some(None) => if has.remove(d).is_some() {
                            out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: *d, character_id: None }))?);
                        },
                        wanted => {
                            let target = wanted.flatten().map(|(m, c)| (m, c.unwrap_or(own))).unwrap_or((m, own));
                            match has.get(d) {
                                Some(now) if *now == target => {}
                                Some(now) if now.1 == target.1 => {
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Modify, *d, target.0, None))))?);
                                    has.insert(*d, target);
                                }
                                Some(_) => {
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Replace(target.1), *d, target.0, None))))?);
                                    has.insert(*d, target);
                                }
                                None => {
                                    let mut back = crate::clip_write::copy(p);
                                    back.matrix = Some(target.0);
                                    back.action = swf::PlaceObjectAction::Place(target.1);
                                    out.extend(encode(&swf::Tag::PlaceObject(Box::new(back)))?);
                                    has.insert(*d, target);
                                }
                            }
                        }
                    }
                }
                // the new placements: on where wanted, moved where they change, off where not
                let here: BTreeMap<u16, (u16, &str, swf::Matrix)> = adds.get(&frame).into_iter().flatten()
                    .map(|(chain, shape, name, m)| (chains[chain], (*shape, *name, *m))).collect();
                for (d, (shape, name, m)) in &here {
                    match added.get(d) {
                        Some(now) if now == m => {}
                        Some(_) => out.extend(encode(&swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Modify, *d, *m, None))))?),
                        None => out.extend(encode(&swf::Tag::PlaceObject(Box::new(plain_place(swf::PlaceObjectAction::Place(*shape), *d, *m, name_at.get(name).copied().filter(|_| !name.is_empty())))))?),
                    }
                    added.insert(*d, *m);
                }
                let off: Vec<u16> = added.keys().filter(|d| !here.contains_key(d)).copied().collect();
                for d in off {
                    out.extend(encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: d, character_id: None }))?);
                    added.remove(&d);
                }
                out.extend_from_slice(&raw[a..b]);
                frame += 1;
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
        let p = plan(&[k.clone()], &[("e".into(), entity(&[Some(wide), None, Some(new)]))]).unwrap();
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
        assert!(plan(&[k], &[("e".into(), entity(&[Some(was), Some(was), None]))]).unwrap().changes.is_empty());
    }

    #[test]
    fn a_turned_box_turns_back_in_its_own_frame() {
        let was = [3.0, 4.0, 10.0, 6.0, 30.0, 5.0, 3.0];
        let placed = Placed { depth: 2, shape: 1, matrix: frame_of(&was) };
        let read = LayerRead { layer: "L".into(), name: "customBox".into(), occurrence: 0, clip: 1, clip_at: PLAIN, shift: [0.0; 2], frames: vec![FrameRead { frame: 0, placed: Some(placed) }] };
        let k = Kept { entity: "e".into(), kind: "CUSTOM_BOX_A".into(), anims: vec!["a".into()], flip: false, step: 1, read, was: vec![Some(was)] };
        let now = [3.0, 4.0, 20.0, 6.0, 75.0, 10.0, 3.0];
        let p = plan(&[k], &[("e".into(), entity(&[Some(now)]))]).unwrap();
        let Change::Move { matrix, .. } = &p.changes[0] else { panic!() };
        assert!(close(matrix, &frame_of(&now)), "{matrix:?}");
    }

    #[test]
    fn two_animations_changing_one_box_differently_is_refused() {
        let placed = Placed { depth: 3, shape: 1, matrix: PLAIN };
        let read = |l: &str| LayerRead { layer: l.into(), name: "attackBox".into(), occurrence: 0, clip: 1, clip_at: PLAIN, shift: [0.0; 2], frames: vec![FrameRead { frame: 0, placed: Some(placed) }] };
        let was = [0.0, 0.0, 10.0, 10.0, 0.0, 5.0, 5.0];
        let k = |l: &str| Kept { entity: l.into(), kind: "HIT_BOX".into(), anims: vec!["a".into()], flip: false, step: 1, read: read("L"), was: vec![Some(was)] };
        let moved = |x: f64| { let mut b = was; b[0] = x; entity(&[Some(b)]) };
        assert!(plan(&[k("e1"), k("e2")], &[("e1".into(), moved(1.0)), ("e2".into(), moved(2.0))]).is_err());
        assert!(plan(&[k("e1"), k("e2")], &[("e1".into(), moved(1.0)), ("e2".into(), moved(1.0))]).is_ok());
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
        assert_eq!(shown(&write(&package, &[mv(1, 7.0)]).unwrap()), vec![at(&[(1, 5.0)]), at(&[(1, 7.0)]), at(&[(1, 9.0)]), at(&[(1, 9.0)])]);
        assert_eq!(shown(&write(&package, &[mv(2, 1.0)]).unwrap()), vec![at(&[(1, 5.0)]), at(&[(1, 5.0)]), at(&[(1, 1.0)]), at(&[(1, 9.0)])]);
        // taken off the first two frames, then back as the clip has it; and off the third, where the clip moves it
        let gone = |frame| Change::Gone { clip: 2, depth: 1, frame };
        assert_eq!(shown(&write(&package, &[gone(0), gone(1)]).unwrap()), vec![at(&[]), at(&[]), at(&[(1, 9.0)]), at(&[(1, 9.0)])]);
        assert_eq!(shown(&write(&package, &[gone(2)]).unwrap()), vec![at(&[(1, 5.0)]), at(&[(1, 5.0)]), at(&[]), at(&[(1, 9.0)])]);
        // a new placement over two frames, moving between them, past every depth the clip uses
        let add = |frame, x| Change::Add { clip: 2, chain: "n".into(), frame, shape: 1, name: "attackBox2".into(), matrix: [1.0, 0.0, 0.0, 1.0, x, 0.0] };
        assert_eq!(shown(&write(&package, &[add(1, 3.0), add(2, 4.0)]).unwrap()),
            vec![at(&[(1, 5.0)]), at(&[(1, 5.0), (2, 3.0)]), at(&[(1, 9.0), (2, 4.0)]), at(&[(1, 9.0)])]);
        // nothing to change, the package as it came
        assert_eq!(write(&package, &[]).unwrap(), package);
    }

    #[test]
    fn inverse_undoes() {
        let m = [2.0, 0.5, -0.25, 3.0, 7.0, -4.0];
        assert!(close(&then(&inverse(&m).unwrap(), &m), &PLAIN));
    }
}

//! a stage's layout written back into its package: the other half of the stage view.
//!
//! each boundary, spawn point and floor the stage view shows is drawn from one shape the package
//! places, and that shape sits under a chain of placements. an import records, for each such layer,
//! the placement in that chain that moves it alone: the deepest one that places a clip and sits in a
//! clip placed only once, so moving it moves the piece whole (its art with it) and nothing else.
//! an export reads how each layer was moved or resized and puts the same move on that placement, on
//! every frame it is placed on, so a placement the stage animates keeps its animation.

use crate::stage_parser::{Placed, Site, StageModel};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

/// `a b c d tx ty`: x' = a x + c y + tx, y' = b x + d y + ty
pub type Affine = [f64; 6];
const ID: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// the layer's placement: the clip it is in (0 for the document), its depth there, where that clip
/// is in the world, and the layer's symbol as it was written
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Piece { pub clip: u16, pub depth: u16, pub parent: Affine, pub was: Value }

/// a stage view's layers that the package places, by layer name, and how its px are the package's
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Layout { pub origin: (f64, f64), pub scale: f64, pub layers: BTreeMap<String, Piece> }

static SEEN: Mutex<Option<Layout>> = Mutex::new(None);

/// recording stops when this is dropped
pub struct Guard;
impl Drop for Guard { fn drop(&mut self) { if let Ok(mut s) = SEEN.lock() { *s = None; } } }

/// records the layout of the next stage converted, until the guard is dropped
pub fn record() -> Guard {
    if let Ok(mut s) = SEEN.lock() { *s = Some(Layout::default()); }
    Guard
}

/// what was recorded
pub fn take() -> Option<Layout> { SEEN.lock().ok().and_then(|mut s| s.as_mut().map(std::mem::take)) }

fn mul(x: &Affine, y: &Affine) -> Affine {
    [x[0] * y[0] + x[2] * y[1], x[1] * y[0] + x[3] * y[1], x[0] * y[2] + x[2] * y[3], x[1] * y[2] + x[3] * y[3],
     x[0] * y[4] + x[2] * y[5] + x[4], x[1] * y[4] + x[3] * y[5] + x[5]]
}

fn inverse(m: &Affine) -> Option<Affine> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 { return None }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// the layer symbols of an entity, by layer name
fn symbols(entity: &Value) -> BTreeMap<String, Value> {
    let by = |k: &str| -> HashMap<String, &Value> {
        entity[k].as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?.to_string(), v))).collect()
    };
    let (frames, syms) = (by("keyframes"), by("symbols"));
    entity["layers"].as_array().into_iter().flatten().filter_map(|l| {
        let key = l["keyframes"].as_array()?.first()?.as_str()?;
        let sym = syms.get(frames.get(key)?["symbol"].as_str()?)?;
        Some((l["name"].as_str()?.to_string(), (*sym).clone()))
    }).collect()
}

/// the points a layer's symbol puts down (px), and whether it is a box (two corners)
fn points(sym: &Value) -> Option<(Vec<(f64, f64)>, bool)> {
    let f = |k: &str| sym[k].as_f64();
    match sym["type"].as_str()? {
        "COLLISION_BOX" => { let (x, y) = (f("x")?, f("y")?); Some((vec![(x, y), (x + f("scaleX")?, y + f("scaleY")?)], true)) }
        "POINT" => Some((vec![(f("x")?, f("y")?)], false)),
        "LINE_SEGMENT" => {
            let p: Vec<f64> = sym["points"].as_array()?.iter().filter_map(Value::as_f64).collect();
            Some((p.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect(), false))
        }
        _ => None,
    }
}

/// the layout of a stage view's entity, read against the stage it was made from: each layer whose
/// shape the package places, with the placement that moves it alone
pub fn read(model: &StageModel, entity: &Value) -> Layout {
    // (a clip is one that places others; how many times each is placed)
    let mut clips: HashSet<u16> = HashSet::new();
    let mut placed_as: HashMap<u16, HashSet<(u16, u16)>> = HashMap::new();
    for s in model.placed.iter().flat_map(|p| &p.sites) {
        clips.insert(s.clip);
        placed_as.entry(s.id).or_default().insert((s.clip, s.depth));
    }
    let chosen = |sites: &[Site]| -> Option<Site> {
        sites.iter().rev().find(|s| clips.contains(&s.id) && (s.clip == 0 || placed_as.get(&s.clip).is_some_and(|n| n.len() == 1))).copied()
    };
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    let mut layers = BTreeMap::new();
    for (name, sym) in symbols(entity) {
        let Some((pts, boxed)) = points(&sym) else { continue };
        if pts.is_empty() { continue }
        // (a box is the shape it is the bounds of; a point or a line, the smallest shape around it)
        let inside = |p: &Placed| pts.iter().all(|(x, y)| *x >= p.aabb.x - 0.5 && *x <= p.aabb.x + p.aabb.w + 0.5 && *y >= p.aabb.y - 0.5 && *y <= p.aabb.y + p.aabb.h + 0.5);
        let found = if boxed {
            model.placed.iter().find(|p| near(p.aabb.x, pts[0].0) && near(p.aabb.y, pts[0].1) && near(p.aabb.x + p.aabb.w, pts[1].0) && near(p.aabb.y + p.aabb.h, pts[1].1))
        } else {
            model.placed.iter().filter(|p| inside(p)).min_by(|a, b| (a.aabb.w * a.aabb.h).total_cmp(&(b.aabb.w * b.aabb.h)))
        };
        let Some(site) = found.and_then(|p| chosen(&p.sites)) else { continue };
        layers.insert(name, Piece { clip: site.clip, depth: site.depth, parent: site.parent, was: sym });
    }
    Layout { origin: model.origin, scale: model.scale, layers }
}

/// what the stage writer gives the recording
pub(crate) fn seen(model: &StageModel, entity: &Value) {
    if let Ok(mut s) = SEEN.lock() { if let Some(l) = s.as_mut() { *l = read(model, entity); } }
}

/// how a layer was moved, in its own px: the move that takes what it was to what it is, if one does
fn moved(was: &Value, now: &Value) -> Option<Affine> {
    let ((a, boxed), (b, _)) = (points(was)?, points(now)?);
    if a.len() != b.len() || a.is_empty() { return None }
    let (dx, dy) = (b[0].0 - a[0].0, b[0].1 - a[0].1);
    if a.iter().zip(&b).all(|(p, q)| (q.0 - p.0 - dx).abs() < 1e-6 && (q.1 - p.1 - dy).abs() < 1e-6) { return Some([1.0, 0.0, 0.0, 1.0, dx, dy]) }
    // (resized: a box by its corners, a level line by its ends)
    let level = a.len() == 2 && !boxed && (a[0].1 - a[1].1).abs() < 1e-6 && (b[0].1 - b[1].1).abs() < 1e-6;
    if !boxed && !level { return None }
    let w = a[1].0 - a[0].0;
    let h = a[1].1 - a[0].1;
    if w.abs() < 1e-9 || (boxed && h.abs() < 1e-9) { return None }
    let kx = (b[1].0 - b[0].0) / w;
    let ky = if boxed { (b[1].1 - b[0].1) / h } else { 1.0 };
    Some([kx, 0.0, 0.0, ky, b[0].0 - kx * a[0].0, b[0].1 - ky * a[0].1])
}

/// each layer's name, by its id
fn names_of(entity: &Value) -> HashMap<String, String> {
    entity["layers"].as_array().into_iter().flatten().filter_map(|l| Some((l["$id"].as_str()?.to_string(), l["name"].as_str()?.to_string()))).collect()
}

/// what each layer that shows something holds, ids aside, by the name it was imported under (`names`: one renamed since is the same layer)
fn held(entity: &Value, names: &HashMap<String, String>) -> BTreeMap<String, Value> {
    let by = |k: &str| -> HashMap<&str, &Value> { entity[k].as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?, v))).collect() };
    let (frames, syms) = (by("keyframes"), by("symbols"));
    entity["layers"].as_array().into_iter().flatten().filter_map(|l| {
        let name = l["$id"].as_str().and_then(|id| names.get(id)).cloned().or_else(|| l["name"].as_str().map(str::to_string))?;
        let list: Vec<Value> = l["keyframes"].as_array()?.iter().filter_map(|k| frames.get(k.as_str()?)).map(|k| {
            let mut symbol = k["symbol"].as_str().and_then(|s| syms.get(s)).map_or(Value::Null, |s| (*s).clone());
            if let Some(o) = symbol.as_object_mut() { o.remove("$id"); }
            serde_json::json!({ "length": k["length"], "tweened": k["tweened"], "tweenType": k["tweenType"], "settings": k["pluginMetadata"], "symbol": symbol })
        }).collect();
        list.iter().any(|k| k["symbol"].is_object()).then(|| (name, serde_json::json!({ "type": l["type"], "settings": l["pluginMetadata"], "frames": list })))
    }).collect()
}

/// a layer without what a move or a resize of its first piece changes, and without how the editor draws it
fn unplaced(layer: &Value) -> Value {
    let mut l = layer.clone();
    if let Some(s) = l["frames"].get_mut(0).and_then(|k| k["symbol"].as_object_mut()) {
        for k in ["x", "y", "scaleX", "scaleY", "pivotX", "pivotY", "points", "alpha", "color"] { s.remove(k); }
        if s.get("rotation").and_then(Value::as_f64) == Some(0.0) { s.remove("rotation"); }
    }
    l
}

/// whether two values say the same, a number by its worth and one left out as none
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64().zip(y.as_f64()).is_some_and(|(x, y)| (x - y).abs() < 1e-6),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys()).all(|k| same(&a[k.as_str()], &b[k.as_str()])),
        _ => a == b,
    }
}

/// the scripts or the labels of an entity, each with the frame it is on
fn marks(entity: &Value, kind: &str) -> Vec<(u64, String)> {
    let frames: HashMap<&str, &Value> = entity["keyframes"].as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?, v))).collect();
    let mut out = Vec::new();
    for l in entity["layers"].as_array().into_iter().flatten().filter(|l| l["type"] == kind) {
        let mut at = 0;
        for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| frames.get(k.as_str()?)) {
            let text = k[if kind == "LABEL" { "name" } else { "code" }].as_str().unwrap_or("").trim();
            if !text.is_empty() { out.push((at, text.to_string())); }
            at += k["length"].as_u64().unwrap_or(1);
        }
    }
    out.sort();
    out
}

/// what writing a layout does: each placement to move and how (in the package's px, the move of
/// the world), and what was and was not written, by layer
#[derive(Default, Debug)]
pub struct Plan { pub moves: Vec<(u16, u16, Affine, Affine)>, pub written: Vec<String>, pub not_written: Vec<String> }

/// the moves that put `entity` (the stage view as it is now) into the package, against `layout`;
/// `was` is the view as imported, so an edited layer the package does not place is said
pub fn plan(layout: &Layout, was: &Value, entity: &Value) -> Plan {
    let names = names_of(was);
    let (had, has) = (held(was, &names), held(entity, &names));
    let now: BTreeMap<String, &Value> = has.iter().filter_map(|(n, l)| Some((n.clone(), l["frames"].get(0)?.get("symbol").filter(|s| s.is_object())?))).collect();
    let mut plan = Plan::default();
    for (name, l) in &had {
        let mapped = layout.layers.contains_key(name);
        match has.get(name) {
            Some(n) if same(l, n) => {}
            Some(n) if mapped => if !same(&unplaced(l), &unplaced(n)) { plan.not_written.push(format!("{name}: only its place and size are written, not its other settings")) },
            Some(_) => plan.not_written.push(format!("{name}: drawn from the package's clips, not placed as one piece")),
            None => plan.not_written.push(format!("{name}: taken out, but the package still places it")),
        }
    }
    plan.not_written.extend(has.keys().filter(|n| !had.contains_key(*n)).map(|n| format!("{n}: added, but the package takes no new pieces")));
    for (kind, called) in [("FRAME_SCRIPT", "frame scripts"), ("LABEL", "labels")] {
        if marks(was, kind) != marks(entity, kind) { plan.not_written.push(format!("the stage's {called}: edited, but the package keeps its own")); }
    }
    // (one placement moves every layer it carries, so they all have to have been moved the same way)
    let mut by_piece: BTreeMap<(u16, u16), Vec<(&String, Option<Affine>)>> = BTreeMap::new();
    for (name, piece) in &layout.layers {
        let m = now.get(name).and_then(|n| moved(&piece.was, n));
        by_piece.entry((piece.clip, piece.depth)).or_default().push((name, m));
    }
    let (o, s) = (layout.origin, layout.scale);
    for ((clip, depth), list) in by_piece {
        let first = list[0].1;
        let same = |x: &Option<Affine>| match (x, &first) { (Some(x), Some(y)) => x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-6), _ => false };
        if list.iter().all(|(_, m)| m.is_some_and(|m| m == ID)) { continue }
        let Some(fm) = first.filter(|_| list.iter().all(|(_, m)| same(m))) else {
            // (one taken out is said already)
            plan.not_written.extend(list.iter().filter(|(n, m)| has.contains_key(*n) && m.is_none_or(|m| m != ID)).map(|(n, _)| format!("{n}: moved apart from the rest of its piece, which the package places as one")));
            continue
        };
        // (from the view's px to the package's: px / scale + origin)
        let to_view = [s, 0.0, 0.0, s, -o.0 * s, -o.1 * s];
        let from_view = [1.0 / s, 0.0, 0.0, 1.0 / s, o.0, o.1];
        let world = mul(&from_view, &mul(&fm, &to_view));
        let parent = layout.layers[list[0].0].parent;
        plan.moves.push((clip, depth, parent, world));
        plan.written.extend(list.iter().map(|(n, _)| (*n).clone()));
    }
    plan
}

/// the package's SWF with each placement moved: `(clip, depth, where the clip is, the world move)`.
/// every placement at that depth that sets a matrix takes the move, said in the clip's own space
pub fn write(swf_bytes: &[u8], moves: &[(u16, u16, Affine, Affine)]) -> Result<Vec<u8>> {
    if moves.is_empty() { return Ok(swf_bytes.to_vec()) }
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let version = buf.header.version();
    let ranges = as3c::tags::tag_ranges(&buf.data)?;
    if ranges.len() != parsed.tags.len() { bail!("the package's tags read as {} and {}", ranges.len(), parsed.tags.len()); }
    let mut local: HashMap<(u16, u16), Affine> = HashMap::new();
    for (clip, depth, parent, world) in moves {
        let inv = inverse(parent).ok_or_else(|| anyhow!("clip {clip} is placed flat, so nothing in it can be moved"))?;
        local.insert((*clip, *depth), mul(&inv, &mul(world, parent)));
    }
    let mut done: HashSet<(u16, u16)> = HashSet::new();
    let mut moved_tag = |clip: u16, t: &swf::Tag, raw: &[u8], out: &mut Vec<u8>| -> Result<()> {
        if let swf::Tag::PlaceObject(po) = t {
            if let Some(j) = local.get(&(clip, po.depth)) {
                let placed = matches!(po.action, swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_));
                if po.matrix.is_some() || placed {
                    let m = po.matrix.as_ref().map(crate::box_map::affine_of).unwrap_or(ID);
                    let n = mul(j, &m);
                    let mut p = crate::clip_write::copy(po);
                    p.matrix = Some(swf::Matrix {
                        a: swf::Fixed16::from_f64(n[0]), b: swf::Fixed16::from_f64(n[1]), c: swf::Fixed16::from_f64(n[2]), d: swf::Fixed16::from_f64(n[3]),
                        tx: swf::Twips::new((n[4] * 20.0).round() as i32), ty: swf::Twips::new((n[5] * 20.0).round() as i32),
                    });
                    swf::write::write_tag(&swf::Tag::PlaceObject(Box::new(p)), version, out).map_err(|e| anyhow!("writing a placement: {e}"))?;
                    done.insert((clip, po.depth));
                    return Ok(())
                }
            }
        }
        out.extend_from_slice(raw);
        Ok(())
    };
    let clips: HashSet<u16> = moves.iter().map(|m| m.0).collect();
    let mut out = Vec::with_capacity(buf.data.len() + 256);
    for (t, &(a, b)) in parsed.tags.iter().zip(&ranges) {
        match t {
            swf::Tag::DefineSprite(s) if clips.contains(&s.id) => {
                let head = u16::from_le_bytes([buf.data[a], buf.data[a + 1]]);
                let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
                let raw = &buf.data[body + 4..b];
                let inner = as3c::tags::tag_ranges(raw)?;
                let tags: Vec<&swf::Tag> = s.tags.iter().filter(|t| !matches!(t, swf::Tag::End)).collect();
                if inner.len() != tags.len() { bail!("clip {}'s tags read as {} and {}", s.id, inner.len(), tags.len()); }
                let mut body_out = Vec::with_capacity(raw.len() + 64);
                for (t, &(x, y)) in tags.iter().zip(&inner) { moved_tag(s.id, t, &raw[x..y], &mut body_out)?; }
                body_out.extend_from_slice(&[0, 0]);
                out.extend(crate::clip_write::sprite_tag(s.id, s.num_frames, &body_out));
            }
            _ => moved_tag(0, t, &buf.data[a..b], &mut out)?,
        }
    }
    let missed: Vec<String> = local.keys().filter(|k| !done.contains(k)).map(|(c, d)| format!("clip {c} depth {d}")).collect();
    if !missed.is_empty() { bail!("the package places nothing at {}", missed.join(", ")); }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok(swf_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_moved_or_resized_reads_as_the_move_that_made_it() {
        let point = |x: f64, y: f64| serde_json::json!({ "type": "POINT", "x": x, "y": y });
        assert_eq!(moved(&point(1.0, 2.0), &point(4.0, 6.0)), Some([1.0, 0.0, 0.0, 1.0, 3.0, 4.0]));
        let boxed = |x: f64, y: f64, w: f64, h: f64| serde_json::json!({ "type": "COLLISION_BOX", "x": x, "y": y, "scaleX": w, "scaleY": h });
        let m = moved(&boxed(0.0, 0.0, 10.0, 10.0), &boxed(5.0, 5.0, 20.0, 5.0)).unwrap();
        assert_eq!(m, [2.0, 0.0, 0.0, 0.5, 5.0, 5.0]);
        let line = |p: [f64; 4]| serde_json::json!({ "type": "LINE_SEGMENT", "points": p });
        assert_eq!(moved(&line([0.0, 0.0, 10.0, 0.0]), &line([0.0, 3.0, 20.0, 3.0])), Some([2.0, 0.0, 0.0, 1.0, 0.0, 3.0]));
        // (one end lifted: no move of the whole piece makes that)
        assert_eq!(moved(&line([0.0, 0.0, 10.0, 0.0]), &line([0.0, 0.0, 10.0, 3.0])), None);
    }

    #[test]
    fn what_a_layout_cannot_take_is_said() {
        let was = serde_json::json!({
            "layers": [
                { "$id": "f", "name": "Floor 0", "type": "LINE_SEGMENT", "keyframes": ["fk"], "pluginMetadata": { "p": { "structureType": "FLOOR" } } },
                { "$id": "s", "name": "Spawn 0", "type": "POINT", "keyframes": ["sk"] },
                { "$id": "m", "name": "Labels", "type": "LABEL", "keyframes": ["mk"] }],
            "keyframes": [{ "$id": "fk", "length": 1, "symbol": "fs" }, { "$id": "sk", "length": 1, "symbol": "ss" }, { "$id": "mk", "length": 1, "name": "start" }],
            "symbols": [{ "$id": "fs", "type": "LINE_SEGMENT", "points": [0.0, 0.0, 10.0, 0.0], "pluginMetadata": { "p": { "leftLedge": false } } }, { "$id": "ss", "type": "POINT", "x": 1.0, "y": 2.0 }] });
        let piece = |depth: u16, sym: usize| Piece { clip: 0, depth, parent: ID, was: was["symbols"][sym].clone() };
        let layout = Layout { origin: (0.0, 0.0), scale: 1.0, layers: BTreeMap::from([("Floor 0".to_string(), piece(1, 0)), ("Spawn 0".to_string(), piece(2, 1))]) };
        let with = |edit: &dyn Fn(&mut Value)| { let mut now = was.clone(); edit(&mut now); plan(&layout, &was, &now) };
        let said = |edit: &dyn Fn(&mut Value)| with(edit).not_written;
        // (untouched, moved, or a layer renamed: nothing to say. a whole number is the same however it is written)
        assert!(said(&|_| ()).is_empty());
        let moved = with(&|e| { e["symbols"][1]["x"] = 4.into(); e["symbols"][1]["y"] = 2.into(); e["layers"][1]["name"] = "Home".into(); });
        assert!(moved.not_written.is_empty() && moved.written == ["Spawn 0"], "{moved:?}");
        // (a layer added)
        let add = |e: &mut Value| {
            e["layers"].as_array_mut().unwrap().push(serde_json::json!({ "$id": "n", "name": "Platform 1", "type": "LINE_SEGMENT", "keyframes": ["nk"] }));
            e["keyframes"].as_array_mut().unwrap().push(serde_json::json!({ "$id": "nk", "length": 1, "symbol": "fs" }));
        };
        assert_eq!(said(&add), ["Platform 1: added, but the package takes no new pieces"]);
        assert_eq!(said(&|e| { e["layers"].as_array_mut().unwrap().remove(1); }), ["Spawn 0: taken out, but the package still places it"]);
        // (a floor's kind, and its ledge with a move, which is written)
        let settings = ["Floor 0: only its place and size are written, not its other settings"];
        assert_eq!(said(&|e| e["layers"][0]["pluginMetadata"]["p"]["structureType"] = "WALL".into()), settings);
        let both = with(&|e| { e["symbols"][0]["pluginMetadata"]["p"]["leftLedge"] = true.into(); e["symbols"][0]["points"] = serde_json::json!([0.0, 5.0, 10.0, 5.0]); });
        assert!(both.not_written == settings && both.written == ["Floor 0"], "{both:?}");
        assert_eq!(said(&|e| e["keyframes"][2]["name"] = "go".into()), ["the stage's labels: edited, but the package keeps its own"]);
    }

    #[test]
    fn a_move_of_the_world_is_said_in_the_clip_it_is_placed_in() {
        // (a clip scaled by 2 and moved: a world move of 10 is a move of 5 in it)
        let parent = [2.0, 0.0, 0.0, 2.0, 100.0, 50.0];
        let j = mul(&inverse(&parent).unwrap(), &mul(&[1.0, 0.0, 0.0, 1.0, 10.0, 0.0], &parent));
        assert!((j[4] - 5.0).abs() < 1e-9 && j[5].abs() < 1e-9 && (j[0] - 1.0).abs() < 1e-9);
    }
}

//! a stage's layout written back into its package: the other half of the stage view.
//!
//! each boundary, spawn point and floor the stage view shows is drawn from one shape the package
//! places, and that shape sits under a chain of placements. an import records, for each such layer,
//! the placement in that chain that moves it alone: the deepest one that places a clip and sits in a
//! clip placed only once, so moving it moves the piece whole (its art with it) and nothing else.
//! an export reads how each layer was moved or resized and puts the same move on that placement, on
//! every frame it is placed on, so a placement the stage animates keeps its animation.
//!
//! a point is the one new piece a package takes: a start or a respawn for a player it has none for, or
//! else a clip placed under a name, which the stage's code reads the place of.

use crate::stage_parser::{Placed, Site, SpawnPoint, StageModel};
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

/// a layer's own settings of the format's
fn settings(layer: &Value) -> &Value { &layer["pluginMetadata"]["com.fraymakers.FraymakersMetadata"] }

/// the placement that moves one piece alone: the deepest that places a clip and sits in a clip placed only once
struct Tree { clips: HashSet<u16>, placed_as: HashMap<u16, HashSet<(u16, u16)>> }
impl Tree {
    fn of(model: &StageModel) -> Tree {
        // (a clip is one that places others; how many times each is placed)
        let mut t = Tree { clips: HashSet::new(), placed_as: HashMap::new() };
        for s in model.placed.iter().flat_map(|p| &p.sites) {
            t.clips.insert(s.clip);
            t.placed_as.entry(s.id).or_default().insert((s.clip, s.depth));
        }
        t
    }
    fn chosen(&self, sites: &[Site]) -> Option<Site> {
        sites.iter().rev().find(|s| self.clips.contains(&s.id) && (s.clip == 0 || self.placed_as.get(&s.clip).is_some_and(|n| n.len() == 1))).copied()
    }
}

/// the layout of a stage view's entity, read against the stage it was made from: each layer whose
/// shape the package places, with the placement that moves it alone
pub fn read(model: &StageModel, entity: &Value) -> Layout {
    let tree = Tree::of(model);
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    let kinds: HashMap<&str, &Value> = entity["layers"].as_array().into_iter().flatten().filter_map(|l| Some((l["name"].as_str()?, settings(l)))).collect();
    let mut layers = BTreeMap::new();
    for (name, sym) in symbols(entity) {
        let Some((pts, boxed)) = points(&sym) else { continue };
        if pts.is_empty() { continue }
        // (a box is the shape it is the bounds of; a point or a line, the smallest shape around it)
        let inside = |p: &Placed| pts.iter().all(|(x, y)| *x >= p.aabb.x - 0.5 && *x <= p.aabb.x + p.aabb.w + 0.5 && *y >= p.aabb.y - 0.5 && *y <= p.aabb.y + p.aabb.h + 0.5);
        let said = kinds.get(name.as_str()).filter(|_| sym["type"] == "POINT").and_then(|k| Some((k["pointType"].as_str()?, k["index"].as_u64())));
        let beacon = |list: &[SpawnPoint], i: Option<u64>| list.iter().find(|b| Some(b.index as u64) == i && near(b.x, pts[0].0) && near(b.y, pts[0].1)).map(|b| b.sites.clone());
        // (a point is its own beacon, or what is placed right where it is)
        let sites = if let Some((kind, i)) = said {
            match (kind, model.points.iter().find(|p| p.name == name)) {
                (_, Some(p)) => Some(p.sites.clone()),
                ("ENTRANCE_POINT", _) => beacon(&model.entrances, i),
                ("RESPAWN_POINT", _) => beacon(&model.respawns, i),
                _ => model.placed.iter().find(|p| (p.at.0 - pts[0].0).abs() < 0.01 && (p.at.1 - pts[0].1).abs() < 0.01).map(|p| p.sites.clone()),
            }
        } else if boxed {
            model.placed.iter().find(|p| near(p.aabb.x, pts[0].0) && near(p.aabb.y, pts[0].1) && near(p.aabb.x + p.aabb.w, pts[1].0) && near(p.aabb.y + p.aabb.h, pts[1].1)).map(|p| p.sites.clone())
        } else {
            model.placed.iter().filter(|p| inside(p)).min_by(|a, b| (a.aabb.w * a.aabb.h).total_cmp(&(b.aabb.w * b.aabb.h))).map(|p| p.sites.clone())
        };
        let Some(site) = sites.and_then(|s| tree.chosen(&s)) else { continue };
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

/// what each layer that shows something holds, ids aside, by the name it was imported under (`names`: one renamed since
/// is the same layer, and so is one of that name made again where the first is gone). in the entity's order
fn held(entity: &Value, names: &HashMap<String, String>) -> Vec<(String, Value)> {
    let by = |k: &str| -> HashMap<&str, &Value> { entity[k].as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?, v))).collect() };
    let (frames, syms) = (by("keyframes"), by("symbols"));
    let layers = || entity["layers"].as_array().into_iter().flatten();
    let mut taken: HashSet<String> = layers().filter_map(|l| names.get(l["$id"].as_str()?).cloned()).collect();
    layers().filter_map(|l| {
        let name = match l["$id"].as_str().and_then(|id| names.get(id)) {
            Some(n) => n.clone(),
            None => {
                let own = l["name"].as_str()?;
                let free = (1..).map(|n| if n == 1 { own.to_string() } else { format!("{own} ({n})") }).find(|n| !taken.contains(n))?;
                taken.insert(free.clone());
                free
            }
        };
        let list: Vec<Value> = l["keyframes"].as_array()?.iter().filter_map(|k| frames.get(k.as_str()?)).map(|k| {
            let mut symbol = k["symbol"].as_str().and_then(|s| syms.get(s)).map_or(Value::Null, |s| (*s).clone());
            if let Some(o) = symbol.as_object_mut() { o.remove("$id"); }
            serde_json::json!({ "length": k["length"], "tweened": k["tweened"], "tweenType": k["tweenType"], "settings": k["pluginMetadata"], "symbol": symbol })
        }).collect();
        list.iter().any(|k| k["symbol"].is_object()).then(|| (name, serde_json::json!({ "id": l["$id"], "type": l["type"], "settings": l["pluginMetadata"], "frames": list })))
    }).collect()
}

/// a layer without what a move or a resize of its first piece changes, and without how the editor draws it
fn unplaced(layer: &Value) -> Value {
    let mut l = plain(layer);
    if let Some(s) = l["frames"].get_mut(0).and_then(|k| k["symbol"].as_object_mut()) {
        for k in ["x", "y", "scaleX", "scaleY", "pivotX", "pivotY", "points", "alpha", "color"] { s.remove(k); }
        if s.get("rotation").and_then(Value::as_f64) == Some(0.0) { s.remove("rotation"); }
    }
    l
}

/// a layer without the id it is told apart by
fn plain(layer: &Value) -> Value { let mut l = layer.clone(); if let Some(o) = l.as_object_mut() { o.remove("id"); } l }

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

/// a new piece for the package: the clip it goes in and where that is, the shape it is drawn from, a clip whose class
/// it is named after, where it goes in the world, and what it is
#[derive(Debug)]
pub struct New { pub layer: String, pub home: u16, pub parent: Affine, pub shape: u16, pub like: u16, pub world: Affine, pub what: What }

/// a player's start or respawn, or a point of a kind placed under a name, with why it is not the first
#[derive(Debug)]
pub enum What { Beacon { respawn: bool, player: usize }, Named { kind: String, why: &'static str } }

/// what writing a layout does: each placement to move and how (in the package's px, the move of
/// the world), the pieces to put in and the placements to take out, and what was and was not written, by layer
#[derive(Default, Debug)]
pub struct Plan { pub moves: Vec<(u16, u16, Affine, Affine)>, pub adds: Vec<New>, pub gone: Vec<(u16, u16)>, pub written: Vec<String>, pub taken_out: Vec<String>, pub not_written: Vec<String> }

/// the moves of each placement, by the layers it carries
type Pieces = BTreeMap<(u16, u16), (Affine, Vec<(String, Option<Affine>)>)>;

/// a point as a layer has it: its place (px) and which way it is turned
fn point_at(layer: &Value) -> Option<(f64, f64, f64)> {
    let s = layer["frames"].as_array()?.iter().map(|k| &k["symbol"]).find(|s| s.is_object())?;
    Some((s["x"].as_f64()?, s["y"].as_f64()?, s["rotation"].as_f64().unwrap_or(0.0)))
}
fn faces_left(turn: f64) -> bool { turn.to_radians().sin() < -1e-9 }

/// the points of a stage's view put into its package, and the layers that settles: the players' starts and respawns,
/// the points it places under names, and each one added
fn points_of(model: &StageModel, layout: &Layout, was: &Value, entity: &Value, had: &[(String, Value)], has: &[(String, Value)], plan: &mut Plan, pieces: &mut Pieces) -> HashSet<String> {
    let mut settled = HashSet::new();
    let tree = Tree::of(model);
    let kind = |l: &Value| -> Option<String> { l["settings"]["com.fraymakers.FraymakersMetadata"]["pointType"].as_str().filter(|_| l["type"] == "POINT").map(str::to_string) };
    let index = |l: &Value| l["settings"]["com.fraymakers.FraymakersMetadata"]["index"].as_u64().map(|i| i as usize);
    let find = |list: &'_ [(String, Value)], n: &str| list.iter().find(|(m, _)| m == n).map(|(_, l)| l.clone());
    // (from the view's px to the package's, turned about its own place)
    let world = |x: f64, y: f64, left: bool, turn: f64| -> Affine {
        let (sin, cos) = turn.to_radians().sin_cos();
        let (x, y) = (x / layout.scale + layout.origin.0, y / layout.scale + layout.origin.1);
        if left { [-1.0, 0.0, 0.0, 1.0, x, y] } else { [cos, sin, -sin, cos, x, y] }
    };
    // (any beacon the package has says where a new one goes and what it is made of)
    let like = model.entrances.iter().chain(&model.respawns).find_map(|b| Some((tree.chosen(&b.sites)?, b.sites.last()?.id))).filter(|(s, _)| s.clip != 0);
    let put = |plan: &mut Plan, layer: &str, world: Affine, what: What| match like {
        Some((s, shape)) => { plan.adds.push(New { layer: layer.to_string(), home: s.clip, parent: s.parent, shape, like: s.id, world, what }); true }
        None => { plan.not_written.push(format!("{layer}: the package has no start point to place it like")); false }
    };
    let mut carry = |sites: &[Site], layer: &str, m: Affine| {
        let Some(s) = tree.chosen(sites) else { return false };
        pieces.entry((s.clip, s.depth)).or_insert((s.parent, vec![])).1.push((layer.to_string(), Some(m)));
        true
    };
    let settings_say = |plan: &mut Plan, name: &str, l: &Value, n: &Value| {
        let bare = |l: &Value| { let mut l = unplaced(l); if let Some(s) = l["frames"].get_mut(0).and_then(|k| k["symbol"].as_object_mut()) { s.remove("rotation"); } l };
        if !same(&bare(l), &bare(n)) { plan.not_written.push(format!("{name}: only its place and which way it faces are written, not its other settings")); }
    };

    // the layers added, in order: the stage's own animation takes points, no other does
    let stage_anim = entity["animations"].as_array().into_iter().flatten().find(|a| {
        let first = had.iter().find(|(_, l)| kind(l).as_deref() == Some("ENTRANCE_POINT")).map(|(_, l)| l["id"].clone());
        let old = was["animations"].as_array().into_iter().flatten().find(|w| w["layers"].as_array().is_some_and(|l| first.as_ref().is_some_and(|f| l.contains(f))));
        old.is_some_and(|o| o["$id"] == a["$id"])
    }).map(|a| a["layers"].clone());
    let mut added: Vec<(String, Value, String)> = Vec::new();
    for (name, l) in has.iter().filter(|(n, _)| !had.iter().any(|(m, _)| m == n)) {
        let Some(k) = kind(l) else { continue };
        settled.insert(name.clone());
        if !stage_anim.as_ref().and_then(Value::as_array).is_some_and(|a| a.contains(&l["id"])) {
            plan.not_written.push(format!("{name}: added, but only the stage's own animation takes points"));
            continue
        }
        let frames = l["frames"].as_array().map_or(&[][..], |f| f);
        if frames.len() > 1 || frames.iter().any(|f| f["tweened"] == true) { plan.not_written.push(format!("{name}: only its first place is written, for the whole of the stage")); }
        added.push((name.clone(), l.clone(), k));
    }

    // each player's start, then each one's respawn. `ends` is where the package's own are once this is written
    let mut starts: BTreeMap<usize, (f64, f64, bool, String)> = BTreeMap::new();
    for (respawn, word, list, kind_of) in [(false, "start", &model.entrances, "ENTRANCE_POINT"), (true, "respawn", &model.respawns, "RESPAWN_POINT")] {
        let mut ends: BTreeMap<usize, (f64, f64, bool, String)> = BTreeMap::new();
        let mut mine: Vec<(usize, String, Value, Option<Value>)> = had.iter().filter(|(_, l)| kind(l).as_deref() == Some(kind_of))
            .filter_map(|(n, l)| Some((index(l).filter(|i| *i < 4)?, n.clone(), l.clone(), find(has, n)))).collect();
        mine.sort_by_key(|m| m.0);
        settled.extend(mine.iter().map(|m| m.1.clone()));
        let mut new: std::collections::VecDeque<(String, Value)> = added.iter().filter(|a| a.2 == kind_of).map(|a| (a.0.clone(), a.1.clone())).collect();
        // (what the view shows for a player the package has none for)
        let stands = |ends: &BTreeMap<usize, (f64, f64, bool, String)>, i: usize| {
            let first = |m: &BTreeMap<usize, (f64, f64, bool, String)>| m.values().next().cloned();
            if respawn { ends.get(&i).or(starts.get(&i)).cloned().or_else(|| first(&starts)) } else { ends.get(&i).cloned().or_else(|| first(ends)) }
        };
        let (own, filled): (Vec<_>, Vec<_>) = mine.into_iter().partition(|m| list.iter().any(|b| b.index == m.0));
        for (i, name, l, now) in own {
            let Some(b) = list.iter().find(|b| b.index == i) else { continue };
            // (its layer taken out and another put in is that one moved)
            let (name, now, swapped) = match now { Some(n) => (name, n, false), None => match new.pop_front() { Some((n, v)) => (n, v, true), None => {
                plan.not_written.push(format!("{name}: taken out, but the package still places it"));
                ends.insert(i, (b.x, b.y, b.face_left, name));
                continue
            } } };
            if !swapped { settings_say(plan, &name, &l, &now); }
            let Some((x, y, turn)) = point_at(&now) else { continue };
            let changed = swapped || !same(&l["frames"][0]["symbol"], &now["frames"][0]["symbol"]);
            let left = if changed { faces_left(turn) } else { b.face_left };
            let m = match changed { false => ID, _ if left == b.face_left => [1.0, 0.0, 0.0, 1.0, x - b.x, y - b.y], _ => [-1.0, 0.0, 0.0, 1.0, x + b.x, y - b.y] };
            if changed && turn.rem_euclid(180.0) != 90.0 { plan.not_written.push(format!("{name}: only which way it faces is written, not its angle")); }
            if !carry(&b.sites, &name, m) && m != ID { plan.not_written.push(format!("{name}: the package places it as part of another piece")); }
            ends.insert(i, if changed { (x, y, left, name) } else { (b.x, b.y, b.face_left, name) });
        }
        // (moved to where the view stands it in for the package's own: nothing to write)
        let at_rest = ends.clone();
        let mut left_over = Vec::new();
        for (i, name, l, now) in filled {
            let Some(n) = now else { left_over.push((i, name, None)); continue };
            settings_say(plan, &name, &l, &n);
            let Some((x, y, turn)) = point_at(&n) else { continue };
            let changed = !same(&l["frames"][0]["symbol"], &n["frames"][0]["symbol"]);
            let there = stands(&at_rest, i).is_some_and(|s| (s.0 - x).abs() < 0.01 && (s.1 - y).abs() < 0.01 && s.2 == faces_left(turn));
            if !changed || there { left_over.push((i, name, Some((x, y, faces_left(turn))))); continue }
            if turn.rem_euclid(180.0) != 90.0 { plan.not_written.push(format!("{name}: only which way it faces is written, not its angle")); }
            if put(plan, &name, world(x, y, faces_left(turn), 0.0), What::Beacon { respawn, player: i }) { ends.insert(i, (x, y, faces_left(turn), name)); }
        }
        for (name, l) in new {
            let Some((x, y, turn)) = point_at(&l) else { continue };
            if left_over.is_empty() {
                let why = if respawn { "the package has a respawn for each of its four players" } else { "the package has a start for each of its four players" };
                put(plan, &name, world(x, y, false, turn), What::Named { kind: kind_of.into(), why });
                continue
            }
            let (i, ..) = left_over.remove(0);
            if turn.rem_euclid(180.0) != 90.0 { plan.not_written.push(format!("{name}: only which way it faces is written, not its angle")); }
            if put(plan, &name, world(x, y, faces_left(turn), 0.0), What::Beacon { respawn, player: i }) { ends.insert(i, (x, y, faces_left(turn), name)); }
        }
        // (the ones the view made up: where each stands once the package is opened again)
        let mut astray: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (i, name, at) in left_over {
            let Some((x, y, left)) = at else { plan.not_written.push(format!("{name}: taken out, but the view shows a {word} for each of the four players")); continue };
            let Some(s) = stands(&ends, i) else { continue };
            if (s.0 - x).abs() > 0.5 || (s.1 - y).abs() > 0.5 || s.2 != left { astray.entry(s.3).or_default().push(name); }
        }
        for (at, who) in astray { plan.not_written.push(format!("{}: the package has no {word} for {}, so opened again {} where {at} is", who.join(", "), if who.len() == 1 { "that player" } else { "those players" }, if who.len() == 1 { "it is" } else { "they are" })); }
        if !respawn { starts = ends; }
    }

    // each point the package places under a name
    let called = names_of(entity);
    for p in &model.points {
        let Some(l) = find(had, &p.name) else { continue };
        settled.insert(p.name.clone());
        let Some(n) = find(has, &p.name) else {
            if let Some(s) = tree.chosen(&p.sites) { plan.gone.push((s.clip, s.depth)); plan.taken_out.push(p.name.clone()); }
            continue
        };
        settings_say(plan, &p.name, &l, &n);
        let Some((x, y, turn)) = point_at(&n) else { continue };
        // (its name is what the stage's code asks for it by: one renamed is put in again under the new one)
        if let Some(now) = n["id"].as_str().and_then(|i| called.get(i)).filter(|now| **now != p.name) {
            match (tree.chosen(&p.sites), like) {
                (Some(s), Some(_)) => {
                    plan.gone.push((s.clip, s.depth));
                    put(plan, now, world(x, y, false, turn), What::Named { kind: kind(&n).unwrap_or_else(|| p.kind.clone()), why: "" });
                }
                _ => plan.not_written.push(format!("{now}: the package keeps its name, {}", p.name)),
            }
            continue
        }
        let changed = !same(&l["frames"][0]["symbol"], &n["frames"][0]["symbol"]);
        let (sin, cos) = (turn - p.rotation).to_radians().sin_cos();
        let m = if changed { mul(&[cos, sin, -sin, cos, x, y], &[1.0, 0.0, 0.0, 1.0, -p.x, -p.y]) } else { ID };
        if !carry(&p.sites, &p.name, m) && m != ID { plan.not_written.push(format!("{}: the package places it as part of another piece", p.name)); }
    }
    for (name, l, k) in added.iter().filter(|a| !matches!(a.2.as_str(), "ENTRANCE_POINT" | "RESPAWN_POINT")) {
        let Some((x, y, turn)) = point_at(l) else { continue };
        put(plan, name, world(x, y, false, turn), What::Named { kind: k.clone(), why: "" });
    }
    settled
}

/// what puts `entity` (the stage view as it is now) into the package, against `layout`; `was` is the view as imported,
/// so an edited layer the package does not place is said. a point can be put in where the package itself is read (`model`)
pub fn plan(layout: &Layout, model: Option<&StageModel>, was: &Value, entity: &Value) -> Plan {
    let names = names_of(was);
    let (had_list, has_list) = (held(was, &names), held(entity, &names));
    let mut by_piece = Pieces::new();
    let mut plan = Plan::default();
    let settled = model.map(|m| points_of(m, layout, was, entity, &had_list, &has_list, &mut plan, &mut by_piece)).unwrap_or_default();
    let (had, has): (BTreeMap<String, Value>, BTreeMap<String, Value>) = (had_list.into_iter().collect(), has_list.into_iter().collect());
    let now: BTreeMap<String, &Value> = has.iter().filter_map(|(n, l)| Some((n.clone(), l["frames"].get(0)?.get("symbol").filter(|s| s.is_object())?))).collect();
    for (name, l) in had.iter().filter(|(n, _)| !settled.contains(*n)) {
        let mapped = layout.layers.contains_key(name);
        let light = l["settings"]["com.fraymakers.FraymakersMetadata"]["pointType"] == "SHADOW_LIGHT_POINT";
        match has.get(name) {
            Some(n) if same(&plain(l), &plain(n)) => {}
            _ if light && !mapped => plan.not_written.push(format!("{name}: the package has no light there, so the view works one out")),
            Some(n) if mapped => if !same(&unplaced(l), &unplaced(n)) { plan.not_written.push(format!("{name}: only its place and size are written, not its other settings")) },
            Some(_) => plan.not_written.push(format!("{name}: drawn from the package's clips, not placed as one piece")),
            None => plan.not_written.push(format!("{name}: taken out, but the package still places it")),
        }
    }
    let takes = if model.is_some() { "the only new pieces a stage's package takes are points" } else { "the package takes no new pieces" };
    plan.not_written.extend(has.keys().filter(|n| !had.contains_key(*n) && !settled.contains(*n)).map(|n| format!("{n}: added, but {takes}")));
    for (kind, called) in [("FRAME_SCRIPT", "frame scripts"), ("LABEL", "labels")] {
        if marks(was, kind) != marks(entity, kind) { plan.not_written.push(format!("the stage's {called}: edited, but the package keeps its own")); }
    }
    // (one placement moves every layer it carries, so they all have to have been moved the same way)
    for (name, piece) in layout.layers.iter().filter(|(n, _)| !settled.contains(*n)) {
        let m = now.get(name).and_then(|n| moved(&piece.was, n));
        by_piece.entry((piece.clip, piece.depth)).or_insert((piece.parent, vec![])).1.push((name.clone(), m));
    }
    let (o, s) = (layout.origin, layout.scale);
    for ((clip, depth), (parent, list)) in by_piece {
        let first = list[0].1;
        let same = |x: &Option<Affine>| match (x, &first) { (Some(x), Some(y)) => x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-6), _ => false };
        if list.iter().all(|(_, m)| m.is_some_and(|m| m == ID)) { continue }
        let Some(fm) = first.filter(|_| list.iter().all(|(_, m)| same(m))) else {
            // (one taken out is said already)
            plan.not_written.extend(list.iter().filter(|(n, m)| has.contains_key(n) && m.is_none_or(|m| m != ID)).map(|(n, _)| format!("{n}: moved apart from the rest of its piece, which the package places as one")));
            continue
        };
        // (from the view's px to the package's: px / scale + origin)
        let to_view = [s, 0.0, 0.0, s, -o.0 * s, -o.1 * s];
        let from_view = [1.0 / s, 0.0, 0.0, 1.0 / s, o.0, o.1];
        let world = mul(&from_view, &mul(&fm, &to_view));
        plan.moves.push((clip, depth, parent, world));
        plan.written.extend(list.iter().map(|(n, _)| n.clone()));
    }
    plan
}

/// the class of a point put in, which says what it is as it is shown and draws nothing
const POINT_CLASS: &str = "package {{pkg}} {
	import flash.display.MovieClip;

	public dynamic class {{class}} extends MovieClip {
		public var type:String;
		public var point:String;

		public function {{class}}() {
			super();
			addFrameScript(0, frame1);
		}

		internal function frame1():* {
{{says}}			this.visible = false;
		}
	}
}
";

/// names a stage's tree gives a meaning of its own to
const MEANT: [&str; 11] = ["ground", "terrain", "stageMC", "background", "midground", "foreground", "deathBoundary", "camBoundary", "smashBallBoundary", "shadowMask", "reflectionMask"];

/// the name a point's clip is placed under: its layer's, as code can say it, and no other's in the package
fn instance_name(layer: &str, used: &mut HashSet<String>) -> String {
    let mut n: String = layer.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if !n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') { n.insert(0, '_'); }
    if MEANT.iter().any(|m| m.eq_ignore_ascii_case(&n)) { n.push_str("_point"); }
    // (these two mean what they do as any part of a name)
    if ["shadowmask", "light_source"].iter().any(|m| n.to_ascii_lowercase().contains(m)) { n = "point".into(); }
    let free = (1..).map(|i| if i == 1 { n.clone() } else { format!("{n}_{i}") }).find(|n| !used.contains(n)).unwrap_or(n);
    used.insert(free.clone());
    free
}

/// a new point's sources, its class and the name it is placed under
struct Made { class: String, name: Option<String> }

/// the classes of the points put in, as source, and a line for each saying what it became
fn classes_for(swf: &[u8], tags: &[swf::Tag], adds: &[New], gone: &[(u16, u16)]) -> (Vec<as3c::Source>, Vec<Made>, Vec<String>) {
    let text = |s: &swf::SwfStr| s.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
    let mut links: HashMap<u16, String> = HashMap::new();
    let mut names: HashSet<String> = HashSet::new();
    let of = |clip: u16, list: &[swf::Tag], names: &mut HashSet<String>| names.extend(list.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) if !gone.contains(&(clip, p.depth)) => p.name.map(text), _ => None }));
    of(0, tags, &mut names);
    for t in tags {
        match t {
            swf::Tag::SymbolClass(l) => links.extend(l.iter().map(|l| (l.id, text(l.class_name)))),
            swf::Tag::DefineSprite(s) => of(s.id, &s.tags, &mut names),
            _ => {}
        }
    }
    let mut used: HashSet<String> = crate::stage_parser::stage_blocks(swf).iter().flat_map(|b| b.classes.iter().map(|c| c.name.to_string())).chain(links.values().cloned())
        .map(|n| n.rsplit(['.', ':']).next().unwrap_or(&n).to_string()).collect();
    // (a point starts hidden, and what does is known by its class or by its name)
    names.extend(used.iter().cloned());
    let (mut sources, mut made, mut said) = (Vec::new(), Vec::new(), Vec::new());
    for a in adds {
        let like = links.get(&a.like).cloned().unwrap_or_default();
        let (pkg, local) = like.rsplit_once('.').unwrap_or(("", &like));
        let before = crate::re!(r"p\d+_").find(local).map_or("", |m| &local[..m.start()]);
        let (stem, says, name) = match &a.what {
            What::Beacon { respawn, player } => {
                let p = player + 1;
                let word = if *respawn { "respawn" } else { "start" };
                said.push(format!("{}: added as player {p}'s {word}", a.layer));
                (format!("p{p}_{}", if *respawn { "Spawn" } else { "Start" }), format!("\t\t\ttype = \"p{p}_{}\";\n", if *respawn { "spawn" } else { "start" }), None)
            }
            What::Named { kind, why } => {
                let n = instance_name(&a.layer, &mut names);
                let why = if why.is_empty() { String::new() } else { format!(" ({why})") };
                said.push(format!("{}: added as {n}, which the stage's code reads with getCollisionBoundary(\"{n}\"){why}", a.layer));
                ("point".to_string(), format!("\t\t\ttype = \"collision\";\n\t\t\tpoint = \"{kind}\";\n"), Some(n))
            }
        };
        let class = (1..).map(|n| format!("{before}{stem}_{n}")).find(|c| !used.contains(c)).unwrap_or(stem);
        used.insert(class.clone());
        let full = if pkg.is_empty() { class.clone() } else { format!("{pkg}.{class}") };
        sources.push(as3c::Source { path: format!("{class}.as"), text: POINT_CLASS.replace("{{pkg}}", pkg).replace("{{class}}", &class).replace("{{says}}", &says) });
        made.push(Made { class: full, name });
    }
    (sources, made, said)
}

fn place(id: u16, depth: u16, m: Option<Affine>, name: Option<&str>) -> swf::Tag<'_> {
    swf::Tag::PlaceObject(Box::new(swf::PlaceObject {
        version: 2, action: swf::PlaceObjectAction::Place(id), depth, matrix: m.map(|m| crate::box_map::matrix_of(&m)), color_transform: None, ratio: None,
        name: name.map(swf::SwfStr::from_utf8_str), clip_depth: None, class_name: None, filters: None, background_color: None, blend_mode: None, clip_actions: None,
        has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None,
    }))
}

/// the package's SWF with what the plan says done, and a line for each piece put in. each placement moved is
/// `(clip, depth, where the clip is, the world move)`: every one at that depth that sets a matrix takes the move, said in
/// the clip's own space
pub fn write(swf_bytes: &[u8], plan: &Plan) -> Result<(Vec<u8>, Vec<String>)> {
    let Plan { moves, adds, gone, .. } = plan;
    if moves.is_empty() && adds.is_empty() && gone.is_empty() { return Ok((swf_bytes.to_vec(), vec![])) }
    let (made, said, coded);
    let swf_bytes = if adds.is_empty() { (made, said) = (vec![], vec![]); swf_bytes } else {
        let buf = swf::decompress_swf(swf_bytes)?;
        let sources;
        (sources, made, said) = classes_for(swf_bytes, &swf::parse_swf(&buf)?.tags, adds, gone);
        coded = as3c::into_package(swf_bytes, &sources)?.0;
        &coded
    };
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
    // (each point put in is a clip of its own, defined before the clip it goes in and placed there over the rest)
    let next = crate::clip_write::next_id(&buf.data, &ranges)?;
    let tag = |t: &swf::Tag, out: &mut Vec<u8>| swf::write::write_tag(t, version, out).map_err(|e| anyhow!("writing a point: {e}"));
    let mut homes: HashMap<u16, Vec<(u16, &New, Option<&str>)>> = HashMap::new();
    for (i, (a, m)) in adds.iter().zip(&made).enumerate() { homes.entry(a.home).or_default().push((next + i as u16, a, m.name.as_deref())); }
    let gone: HashSet<(u16, u16)> = gone.iter().copied().collect();
    let mut done: HashSet<(u16, u16)> = HashSet::new();
    let mut moved_tag = |clip: u16, t: &swf::Tag, raw: &[u8], out: &mut Vec<u8>| -> Result<()> {
        if matches!(t, swf::Tag::PlaceObject(p) if gone.contains(&(clip, p.depth))) || matches!(t, swf::Tag::RemoveObject(r) if gone.contains(&(clip, r.depth))) { return Ok(()) }
        if let swf::Tag::PlaceObject(po) = t {
            if let Some(j) = local.get(&(clip, po.depth)) {
                let placed = matches!(po.action, swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_));
                if po.matrix.is_some() || placed {
                    let m = po.matrix.as_ref().map(crate::box_map::affine_of).unwrap_or(ID);
                    let n = mul(j, &m);
                    let mut p = crate::clip_write::copy(po);
                    p.matrix = Some(crate::box_map::matrix_of(&n));
                    swf::write::write_tag(&swf::Tag::PlaceObject(Box::new(p)), version, out).map_err(|e| anyhow!("writing a placement: {e}"))?;
                    done.insert((clip, po.depth));
                    return Ok(())
                }
            }
        }
        out.extend_from_slice(raw);
        Ok(())
    };
    let clips: HashSet<u16> = moves.iter().map(|m| m.0).chain(adds.iter().map(|a| a.home)).chain(gone.iter().map(|g| g.0)).collect();
    let mut linked = made.is_empty();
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
                let mut new = homes.remove(&s.id).unwrap_or_default();
                for (id, a, _) in &new {
                    let mut body = Vec::new();
                    tag(&place(a.shape, 1, None, None), &mut body)?;
                    tag(&swf::Tag::ShowFrame, &mut body)?;
                    out.extend(crate::clip_write::sprite_tag(*id, 1, &body));
                }
                let top = tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => Some(p.depth.max(p.clip_depth.unwrap_or(0))), _ => None }).max().unwrap_or(0);
                for (t, &(x, y)) in tags.iter().zip(&inner) {
                    if matches!(t, swf::Tag::ShowFrame) {
                        for (i, (id, a, name)) in std::mem::take(&mut new).into_iter().enumerate() {
                            let inv = inverse(&a.parent).ok_or_else(|| anyhow!("clip {} is placed flat, so nothing can be put in it", s.id))?;
                            tag(&place(id, top + 1 + i as u16, Some(mul(&inv, &a.world)), name), &mut body_out)?;
                        }
                    }
                    moved_tag(s.id, t, &raw[x..y], &mut body_out)?;
                }
                body_out.extend_from_slice(&[0, 0]);
                out.extend(crate::clip_write::sprite_tag(s.id, s.num_frames, &body_out));
            }
            _ => {
                // (after the code that has their classes)
                if !linked && matches!(t, swf::Tag::ShowFrame) {
                    tag(&swf::Tag::SymbolClass(made.iter().enumerate().map(|(i, m)| swf::SymbolClassLink { id: next + i as u16, class_name: swf::SwfStr::from_utf8_str(&m.class) }).collect()), &mut out)?;
                    linked = true;
                }
                moved_tag(0, t, &buf.data[a..b], &mut out)?
            }
        }
    }
    let missed: Vec<String> = local.keys().filter(|k| !done.contains(k)).map(|(c, d)| format!("clip {c} depth {d}")).collect();
    if !missed.is_empty() { bail!("the package places nothing at {}", missed.join(", ")); }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, said))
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
        let with = |edit: &dyn Fn(&mut Value)| { let mut now = was.clone(); edit(&mut now); plan(&layout, None, &was, &now) };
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

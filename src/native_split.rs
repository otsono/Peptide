//! the clips two of a fighter's labels place each for itself, whose animations are edited apart: the
//! labels of the later placement get a copy of the clip to place, with a class of its own where the code
//! or the length differs, so each animation is written as it is. animations that show one placement (a
//! label that goes on with the clip already there) stay one clip.

use anyhow::Result;
use serde_json::Value;
use ssf2_converter::box_map::{Change, Kept, Slot};
use ssf2_converter::clip_length::{Fit, Split};
use ssf2_converter::frame_map::Shown;
use ssf2_converter::image_map::{Images, Painter};
use ssf2_converter::swf::{self, PlaceObjectAction, Tag};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::native_frames;

/// what of the fighter's timeline places which clips: its clip, and the animation (`$id`) of each of its labels
pub struct Root { pub timeline: (u16, HashMap<String, String>), pub entity: String }

/// the import's record of a project
pub struct Record { pub boxes: Vec<Kept>, pub images: Images, pub shown: Vec<Shown> }

/// a clip placed for some labels in a row: where, and the labels that show it
struct Unit { frame: u16, depth: u16, labels: Vec<String> }

/// what one unit's animations change of their clip, alone
struct Edits { changes: Vec<Change>, code: BTreeMap<u32, String>, longer: i64 }

impl Edits {
    fn at_odds(&self, o: &Edits) -> bool {
        if self.longer != o.longer || self.code.iter().any(|(f, c)| o.code.get(f).is_some_and(|d| !native_frames::same(c, d))) { return true }
        let new = |c: &&Change| matches!(c, Change::Add { .. } | Change::Fade { at: Slot::Chain(_), .. });
        let (a, b): (Vec<&Change>, Vec<&Change>) = (self.changes.iter().filter(new).collect(), o.changes.iter().filter(new).collect());
        if !a.is_empty() && !b.is_empty() && (a.len() != b.len() || a.iter().any(|x| !b.iter().any(|y| x.alike(y)))) { return true }
        // (what is changed on one frame of one placement, or of the frame's stacking)
        let on = |c: &Change| match c {
            Change::Move { clip, depth, frame, .. } | Change::Swap { clip, depth, frame, .. } | Change::Gone { clip, depth, frame } => Some((0, *clip, *frame, *depth)),
            Change::Fade { clip, at: Slot::Depth(d), frame, .. } => Some((1, *clip, *frame, *d)),
            Change::Clip { clip, at: Slot::Depth(d), frame, .. } => Some((2, *clip, *frame, *d)),
            Change::Order { clip, frame, .. } => Some((3, *clip, *frame, 0)),
            _ => None,
        };
        self.changes.iter().filter_map(|c| Some((on(c)?, c))).any(|(k, c)| o.changes.iter().any(|d| on(d) == Some(k) && !c.alike(d)))
    }
    fn none(&self) -> bool { self.changes.is_empty() && self.code.is_empty() && self.longer == 0 }
    /// whether they change the frames of the clip itself (the animations' other clips are planned with it)
    fn on_clip(&self) -> bool {
        self.changes.iter().any(|c| match c {
            Change::Move { clip, .. } | Change::Swap { clip, .. } | Change::Gone { clip, .. } | Change::Add { clip, .. } | Change::Clip { clip, .. } | Change::Order { clip, .. } | Change::Fade { clip, .. } => *clip == COPY,
            Change::Length { .. } | Change::Copy { .. } | Change::Point { .. } => false,
        })
    }
}

/// each clip two or more of the fighter's labels show, with what they show of it
/// and every label in its order
fn units(swf_bytes: &[u8], root: &Root) -> Result<(BTreeMap<u16, Vec<Unit>>, Vec<String>)> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let clips: BTreeSet<u16> = parsed.tags.iter().filter_map(|t| match t { Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
    let Some(line) = parsed.tags.iter().find_map(|t| match t { Tag::DefineSprite(s) if s.id == root.timeline.0 => Some(&s.tags), _ => None }) else { return Ok(Default::default()) };
    let mut order = Vec::new();
    let mut out: BTreeMap<u16, Vec<Unit>> = BTreeMap::new();
    // (by depth: the clip there and the frame it was placed on)
    let mut there: BTreeMap<u16, (u16, u16)> = BTreeMap::new();
    let (mut frame, mut label) = (0u16, None);
    for t in line {
        match t {
            Tag::FrameLabel(l) => label = Some(l.label.to_string_lossy(swf::WINDOWS_1252)), // (as the import reads them)
            Tag::PlaceObject(p) => if let PlaceObjectAction::Place(c) | PlaceObjectAction::Replace(c) = p.action { there.insert(p.depth, (c, frame)); },
            Tag::RemoveObject(r) => { there.remove(&r.depth); }
            Tag::ShowFrame => {
                if let Some(label) = label.take() {
                    order.push(label.clone());
                    for (depth, (clip, placed)) in there.iter().filter(|(_, (c, _))| clips.contains(c)) {
                        let list = out.entry(*clip).or_default();
                        match list.iter_mut().find(|u| u.frame == *placed && u.depth == *depth) {
                            Some(u) => u.labels.push(label.clone()),
                            None => list.push(Unit { frame: *placed, depth: *depth, labels: vec![label.clone()] }),
                        }
                    }
                }
                frame += 1;
            }
            _ => {}
        }
    }
    out.retain(|_, l| l.len() > 1 || l.iter().any(|u| u.labels.len() > 1));
    Ok((out, order))
}

/// the record with each split's labels showing its copy
fn split_up(record: &mut Record, root: &Root, splits: &[(Split, String)]) {
    for (s, class) in splits {
        let mine = |entity: &str, anims: &[String]| entity == root.entity && anims.iter().any(|a| s.labels.contains(a));
        for k in record.boxes.iter_mut().filter(|k| k.read.clip == s.of && mine(&k.entity, &k.anims)) { k.read.clip = s.id; }
        for k in record.images.layers.iter_mut().filter(|k| mine(&k.entity, &k.anims)) {
            let r = &mut k.read;
            for f in r.frames.iter_mut().flatten().chain(r.pieces.values_mut().flat_map(|p| &mut p.1)) { if f.clip == s.of { f.clip = s.id; } }
            for f in r.stack.iter_mut().chain(&mut r.via).flatten() { if f.clip == s.of { f.clip = s.id; } }
        }
        let ids: BTreeSet<&String> = s.labels.iter().filter_map(|l| root.timeline.1.get(l)).collect();
        for x in record.shown.iter_mut().filter(|x| x.class == *class && ids.contains(&x.id)) { if let Some(own) = &s.class { x.class = own.clone(); } }
    }
}

/// the id a unit's edits are planned under, for the copy of their clip
const COPY: u16 = u16::MAX - 1000;

/// a unit's edits: the project with no animation but the unit's, planned on a copy of the clip of its own
fn edits(dir: &Path, swf_bytes: &[u8], record: &Record, root: &Root, unit: &Unit, clip: u16, class: &str, entity: &Value, painters: &HashMap<String, Painter>) -> Result<Edits> {
    let ids: BTreeSet<&str> = unit.labels.iter().filter_map(|l| root.timeline.1.get(l)).map(String::as_str).collect();
    let mut e = entity.clone();
    if let Some(a) = e["animations"].as_array_mut() { a.retain(|a| a["$id"].as_str().is_some_and(|i| ids.contains(i))); }
    let on: BTreeSet<String> = e["animations"].as_array().into_iter().flatten().flat_map(|a| a["layers"].as_array().into_iter().flatten()).filter_map(|l| l.as_str().map(String::from)).collect();
    if let Some(l) = e["layers"].as_array_mut() { l.retain(|l| l["$id"].as_str().is_some_and(|i| on.contains(i))); }
    let mine = |entity: &str, anims: &[String]| entity == root.entity && anims.iter().any(|a| unit.labels.contains(a));
    let longer = record.images.layers.iter().filter(|k| mine(&k.entity, &k.anims)).map(|k| (&k.anims, k.was.len())).chain(record.boxes.iter().filter(|k| mine(&k.entity, &k.anims) && !k.read.frames.is_empty()).map(|k| (&k.anims, k.was.len() * k.step as usize)))
        .filter_map(|(anims, was)| { let id = root.timeline.1.get(anims.first()?)?; let a = e["animations"].as_array()?.iter().find(|a| a["$id"] == id.as_str())?; Some(native_frames::total_of(&e, a) as i64 - was as i64) })
        .max_by_key(|n| n.abs()).unwrap_or(0);
    // (kept as it is recorded where it is the copy's length that is asked about, too)
    let copy = Split { id: COPY, of: clip, labels: unit.labels.clone(), class: Some(class.to_string()) };
    let mut r = Record {
        boxes: record.boxes.iter().filter(|k| mine(&k.entity, &k.anims)).cloned().collect(),
        images: Images { layers: record.images.layers.iter().filter(|k| mine(&k.entity, &k.anims)).cloned().collect(), painters: BTreeMap::new() },
        shown: record.shown.iter().filter(|s| ids.contains(s.id.as_str())).cloned().collect(),
    };
    let entities = [(root.entity.clone(), e)];
    split_up(&mut r, root, &[(copy.clone(), class.to_string())]);
    if longer != 0 { ssf2_converter::clip_length::fit(swf_bytes, &mut r.boxes, &mut r.images, &mut r.shown, &entities, Some(&root.timeline), &[copy], |c| native_frames::clip_code(dir, c))?; }
    let mut changes = ssf2_converter::box_map::plan(&r.boxes, &entities, &[], &ssf2_converter::image_map::spots(&r.images), &Default::default())?.changes;
    changes.extend(ssf2_converter::image_map::plan(&r.images, &entities, painters, &[])?.changes);
    Ok(Edits { changes, code: native_frames::edited(dir, &r.shown)?, longer })
}

/// what of the project goes on clips of their own
#[derive(Default)]
pub struct Apart {
    pub changes: Vec<Change>,
    pub written: Vec<String>,
    pub not_written: Vec<String>,
    /// each new class, and the class it is a copy of
    pub classes: BTreeMap<String, String>,
}

/// the record with the clips split that have to be, and then each clip as long as its animations
/// (`clip_length`). `swf` is the package as the project came with it
pub fn fit(dir: &Path, swf_bytes: &[u8], record: &mut Record, entities: &[(String, Value)], root: Option<&Root>, painters: &HashMap<String, Painter>) -> Result<(Apart, Fit)> {
    let mut apart = Apart::default();
    let mut splits: Vec<(Split, String)> = Vec::new();
    if let Some((root, (_, entity))) = root.and_then(|r| Some((r, entities.iter().find(|(p, _)| *p == r.entity)?))) {
        // (a picture new to the package is told from another by its guid)
        let mut painters = painters.clone();
        for g in ssf2_converter::image_map::pictures_edited_in(&record.images, entities) { let n = painters.len() as u16; painters.entry(g).or_insert((u16::MAX - n, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])); }
        let (units, order) = units(swf_bytes, root)?;
        // (of two animations that set one thing of a clip they can't have apart, the first label's is written)
        let place = |anims: &[String]| anims.iter().filter_map(|a| order.iter().position(|l| l == a)).min().unwrap_or(usize::MAX);
        let ids: HashMap<&str, usize> = root.timeline.1.iter().filter_map(|(l, id)| Some((id.as_str(), order.iter().position(|o| o == l)?))).collect();
        record.boxes.sort_by_key(|k| place(&k.anims));
        record.images.layers.sort_by_key(|k| place(&k.anims));
        record.shown.sort_by_key(|s| ids.get(s.id.as_str()).copied().unwrap_or(usize::MAX));
        for (clip, list) in units {
            let class = class_of(swf_bytes, clip)?.unwrap_or_default();
            let mut all = Vec::new();
            for u in &list { all.push(edits(dir, swf_bytes, record, root, u, clip, &class, entity, &painters)?); }
            if all.iter().filter(|e| !e.none()).count() == 0 { continue }
            // the units that go together, the shortest keeping the clip (a class cut short loses its last frames' code)
            let mut order: Vec<usize> = (0..list.len()).collect();
            order.sort_by_key(|i| all[*i].longer);
            let mut groups: Vec<Vec<usize>> = Vec::new();
            for i in order {
                match groups.iter_mut().find(|g| g.iter().all(|j| !all[i].at_odds(&all[*j]))) { Some(g) => g.push(i), None => groups.push(vec![i]) }
            }
            // (animations that keep one clip, changed on some of them alone)
            let changes = |e: &Edits, labels: &[String]| e.on_clip() || (!e.code.is_empty() && record.shown.iter().any(|s| s.class == class && labels.iter().any(|l| root.timeline.1.get(l) == Some(&s.id))));
            for g in groups.iter().filter(|g| g.iter().any(|i| changes(&all[*i], &list[*i].labels))) {
                let (mut edited, mut left) = (Vec::new(), Vec::new());
                for (i, u) in g.iter().map(|i| (*i, &list[*i])) {
                    for l in &u.labels {
                        let Some(name) = root.timeline.1.get(l).and_then(|id| entity["animations"].as_array()?.iter().find(|a| a["$id"] == id.as_str())?["name"].as_str()) else { continue };
                        let one = [l.clone()];
                        let on = if u.labels.len() == 1 { changes(&all[i], &one) } else {
                            changes(&edits(dir, swf_bytes, record, root, &Unit { frame: u.frame, depth: u.depth, labels: one.to_vec() }, clip, &class, entity, &painters)?, &one)
                        };
                        if on { edited.push(name) } else { left.push(name) }
                    }
                }
                edited.sort_unstable();
                if !edited.is_empty() { apart.not_written.extend(left.iter().map(|l| crate::native_marks::beside(&format!("{} {l}", root.entity), &edited))); }
            }
            for g in &groups[1..] {
                let first = groups[0][0];
                let coded = !class.is_empty() && g.iter().chain(&groups[0]).any(|i| !all[*i].code.is_empty() || all[*i].longer != all[first].longer);
                let labels: Vec<String> = g.iter().flat_map(|i| list[*i].labels.clone()).collect();
                // (its own class even where only what it shows differs: a class of two clips can't have either's code or length changed alone)
                let own = if !class.is_empty() {
                    match own_class(dir, swf_bytes, &class, &apart.classes) {
                        Some(own) => { apart.classes.insert(own.clone(), class.clone()); Some(own) }
                        None if !coded => None,
                        None => { apart.not_written.push(format!("{}: {} on a clip of its own, whose code ({class}) did not read whole", root.entity, labels.join(", "))); continue }
                    }
                } else { None };
                let id = u16::MAX - 1000 - splits.len() as u16;
                apart.changes.push(Change::Copy { of: clip, id, class: own.clone() });
                for i in g { apart.changes.push(Change::Point { clip: root.timeline.0, depth: list[*i].depth, from: clip, to: id, frame: Some(list[*i].frame) }); }
                apart.written.push(format!("{} {}: a copy of the clip {} shows, its own", root.entity, labels.join(", "), groups[0].iter().flat_map(|i| list[*i].labels.clone()).collect::<Vec<_>>().join(", ")));
                splits.push((Split { id, of: clip, labels, class: own.or_else(|| Some(class.clone()).filter(|c| !c.is_empty())) }, class.clone()));
            }
        }
        split_up(record, root, &splits);
    }
    let splits: Vec<Split> = splits.into_iter().map(|s| s.0).collect();
    let fit = ssf2_converter::clip_length::fit(swf_bytes, &mut record.boxes, &mut record.images, &mut record.shown, entities, root.map(|r| &r.timeline), &splits, |c| native_frames::clip_code(dir, apart.classes.get(c).map_or(c, String::as_str)))?;
    Ok((apart, fit))
}

/// `changes` with what two animations showing one clip both put on a frame of it, alike, put there once
pub fn once(changes: Vec<Change>, entities: &[(String, Value)]) -> Vec<Change> {
    let mut on: HashMap<&str, BTreeSet<(&str, &str)>> = HashMap::new();
    for (path, e) in entities {
        for a in e["animations"].as_array().into_iter().flatten() {
            for l in a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str) { on.entry(l).or_default().insert((path, a["$id"].as_str().unwrap_or_default())); }
        }
    }
    fn of(c: &Change) -> Option<(u16, u16, &str)> {
        match c { Change::Add { clip, frame, chain, .. } | Change::Fade { clip, frame, at: Slot::Chain(chain), .. } => Some((*clip, *frame, chain)), _ => None }
    }
    let mut put: BTreeMap<(u16, u16), Vec<(&str, Vec<&Change>)>> = BTreeMap::new();
    for c in &changes {
        let Some((clip, frame, chain)) = of(c) else { continue };
        let list = put.entry((clip, frame)).or_default();
        match list.iter_mut().find(|l| l.0 == chain) { Some(l) => l.1.push(c), None => list.push((chain, vec![c])) }
    }
    // (a layer's by the other animation's that puts the same there)
    let mut same: HashMap<(u16, u16, String), String> = HashMap::new();
    for ((clip, frame), list) in &put {
        for (i, (chain, mine)) in list.iter().enumerate() {
            let other = list[..i].iter().find(|(c, l)| !same.contains_key(&(*clip, *frame, c.to_string())) && l.len() == mine.len() && l.iter().all(|x| mine.iter().any(|y| x.alike(y)))
                && on.get(c).zip(on.get(chain)).is_some_and(|(a, b)| a.is_disjoint(b)));
            if let Some((c, _)) = other { same.insert((*clip, *frame, chain.to_string()), c.to_string()); }
        }
    }
    let gone = |c: &Change| of(c).is_some_and(|(clip, frame, chain)| same.contains_key(&(clip, frame, chain.to_string())));
    let mut out: Vec<Change> = changes.iter().filter(|c| !gone(c)).cloned().collect();
    for c in &mut out {
        let to = |clip: u16, frame: u16, s: &mut Slot| if let Slot::Chain(l) = s { if let Some(o) = same.get(&(clip, frame, l.clone())) { *l = o.clone(); } };
        match c {
            Change::Order { clip, frame, slots } => for s in slots { to(*clip, *frame, s); },
            Change::Clip { clip, frame, at, to: end } => { to(*clip, *frame, at); if let Some(s) = end { to(*clip, *frame, s); } }
            _ => {}
        }
    }
    out
}

/// the class a clip is linked to
pub(crate) fn class_of(swf_bytes: &[u8], clip: u16) -> Result<Option<String>> {
    let buf = swf::decompress_swf(swf_bytes)?;
    Ok(swf::parse_swf(&buf)?.tags.iter().find_map(|t| match t { Tag::SymbolClass(l) => l.iter().find(|l| l.id == clip).map(|l| l.class_name.to_string_lossy(swf::SwfStr::encoding_for_version(buf.header.version())).replace("::", ".")), _ => None }))
}

/// a class's source under another name of its package. a text, or a member of something, that is the same word stays
pub fn renamed(text: &str, was: &str, now: &str) -> String {
    let short = |n: &str| n.rsplit('.').next().unwrap_or(n).to_string();
    let (class, now) = (short(was), short(now));
    let whole = ssf2_converter::dyn_re(&format!(r#""(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|\b{}\b"#, regex::escape(&class)));
    whole.replace_all(text, |c: &regex::Captures| {
        let before = &text[..c.get(0).map_or(0, |m| m.start())];
        if c[0] != class || (before.ends_with('.') && !before.ends_with(was.strip_suffix(class.as_str()).filter(|p| !p.is_empty()).unwrap_or("\0"))) { c[0].to_string() } else { now.clone() }
    }).to_string()
}

/// a name for a copy of a class, where its source reads whole and compiles under it
fn own_class(dir: &Path, swf_bytes: &[u8], class: &str, taken: &BTreeMap<String, String>) -> Option<String> {
    let classes = native_frames::classes_of(dir).ok()?;
    let text = classes.get(class)?;
    if ssf2_converter::as3_source::UNREAD.iter().any(|m| text.contains(m)) { return None }
    let name = (2..).map(|n| format!("{class}_{n}")).find(|n| !classes.contains_key(n) && !taken.contains_key(n))?;
    as3c::into_package(swf_bytes, &[as3c::Source { path: format!("{name}.as"), text: renamed(text, class, &name) }]).ok().map(|_| name)
}

impl Root {
    /// from what the import kept of the fighter's labels, its entity where it is now
    pub fn of(labels: &Value, entity: impl Fn(&str) -> String) -> Option<Root> {
        Some(Root {
            timeline: (labels["clip"].as_u64()? as u16, labels["ids"].as_object()?.iter().filter_map(|(id, l)| Some((l.as_str()?.to_string(), id.clone()))).collect()),
            entity: entity(labels["entity"].as_str()?),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_class_renamed_leaves_texts_and_members_of_its_name() {
        let text = "package a.b {\n\tpublic class go {\n\t\tpublic function go() {\n\t\t\tx = \"go\" + 'go' + \"\\\"go\";\n\t\t\tthis.go = going;\n\t\t\ta.b.go.last = go;\n\t\t}\n\t}\n}";
        let want = "package a.b {\n\tpublic class go_2 {\n\t\tpublic function go_2() {\n\t\t\tx = \"go\" + 'go' + \"\\\"go\";\n\t\t\tthis.go = going;\n\t\t\ta.b.go_2.last = go_2;\n\t\t}\n\t}\n}";
        assert_eq!(super::renamed(text, "a.b.go", "a.b.go_2"), want);
    }
}

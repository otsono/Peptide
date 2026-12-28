//! how long an edited project's animations have their clips play. a project native to SSF2 records which
//! frame of which clip each animation frame was drawn from (`box_map`, `image_map`, `frame_map`). an
//! animation longer or shorter than it was imported makes its clip as long, where the clip is shown whole
//! and nothing else in the package plays it: the record then has the clip's new frames too, each starting as
//! the clip's last frame was, or ends where the clip now ends, and the boxes, pictures and code are
//! compared against that. any other clip keeps its length, and why is said.

use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::box_map::{anims_now, total_of, Change, FrameRead, Kept};
use crate::frame_map::Shown;
use crate::image_map::Images;

/// what a clip's class says about its length: the frames its code goes to by number (1-based), and
/// whether the code setting its frames' code read
#[derive(Default, Clone, Debug)]
pub struct Code { pub jumps: Vec<u32>, pub read: bool }

/// what fitting the clips came to
#[derive(Default, Debug)]
pub struct Fit {
    pub changes: Vec<Change>,
    pub written: Vec<String>,
    pub not_written: Vec<String>,
    /// each class whose clip changed length: its frames before, and now
    pub lengths: BTreeMap<String, (u32, u32)>,
}

/// a copy of clip `of` some of the fighter's labels place instead of it, linked to `class`
#[derive(Clone, Debug)]
pub struct Split { pub id: u16, pub of: u16, pub labels: Vec<String>, pub class: Option<String> }

/// a clip of the package: its frames, the frames its labels are on, and the clips placing it
#[derive(Default, Clone)]
struct Clip { frames: u16, labels: Vec<(u16, String)>, within: BTreeSet<u16>, class: Option<String> }

/// an animation: how many package frames it was and is (none: taken out), and the frame of each clip
/// each of its frames shows
struct Anim { name: String, id: String, was: usize, now: Option<usize>, clips: BTreeMap<u16, BTreeMap<usize, u16>> }

impl Anim {
    /// the clip frame its first frame shows, where it plays the clip straight through
    fn from(&self, clip: u16) -> Option<usize> {
        let mut at = self.clips[&clip].iter().map(|(r, f)| (*f as usize).checked_sub(*r));
        let first = at.next()??;
        at.all(|a| a == Some(first)).then_some(first)
    }
}

/// the records made to end where the project's animations do. `root` is the fighter's own timeline
/// and the animation (`$id`) of each of its labels, and `splits` the copies its labels are to place
pub fn fit(swf_bytes: &[u8], boxes: &mut [Kept], images: &mut Images, shown: &mut [Shown], entities: &[(String, Value)], root: Option<&(u16, HashMap<String, String>)>, splits: &[Split], code: impl Fn(&str) -> Option<Code>) -> Result<Fit> {
    let mut out = Fit::default();
    // every animation, by its entity and `$id` (its name as imported, for one taken out)
    let mut anims: BTreeMap<(String, String), Anim> = BTreeMap::new();
    let index = |j: &'_ Value, key: &str| -> HashMap<String, Value> { j[key].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?.to_string(), x.clone()))).collect() };
    let ents: HashMap<&str, (&Value, HashMap<String, Value>, HashMap<String, Value>)> = entities.iter().map(|(p, j)| (p.as_str(), (j, index(j, "layers"), index(j, "keyframes")))).collect();
    let boxes_of: Vec<(String, String, Vec<String>)> = boxes.iter().map(|k| (k.entity.clone(), k.read.layer.clone(), k.anims.clone())).collect();
    let images_of: Vec<(String, String, Vec<String>)> = images.layers.iter().map(|k| (k.entity.clone(), k.read.layer.clone(), k.anims.clone())).collect();
    let mut of_layer: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let layers = boxes.iter().filter(|k| !k.read.frames.is_empty()).map(|k| (&k.entity, &k.read.layer, &k.anims, k.step.max(1) as usize, k.read.frames.len(), k.read.frames.iter().enumerate().map(|(r, f)| (r, k.read.clip, f.frame)).collect::<Vec<_>>(), &boxes_of))
        .chain(images.layers.iter().filter(|k| !k.read.frames.is_empty()).map(|k| {
            let r = &k.read;
            let own = |i: usize| r.stack.get(i).copied().flatten().map(|s| (s.clip, s.frame)).or_else(|| r.frames[i].filter(|_| !r.nest.get(i).is_some_and(Option::is_some)).map(|s| (s.clip, s.frame)));
            (&k.entity, &r.layer, &k.anims, k.step.max(1), r.frames.len(), (0..r.frames.len()).filter_map(|i| own(i).map(|(c, f)| (i, c, f))).collect(), &images_of)
        }));
    for (entity, layer, names, step, was, frames, all) in layers {
        let Some((json, ls, kfs)) = ents.get(entity.as_str()) else { continue };
        let beside = all.iter().filter(|o| o.0 == *entity && o.2.iter().any(|a| names.contains(a))).map(|o| o.1.clone());
        let now = anims_now(json, layer, names, beside);
        let found: Vec<(String, String, Option<usize>)> = if now.is_empty() { names.iter().map(|n| (n.clone(), n.clone(), None)).collect() } else {
            now.iter().map(|a| (a["$id"].as_str().unwrap_or("").to_string(), a["name"].as_str().unwrap_or("").to_string(), Some(total_of(a, |id| ls.get(id), |id| kfs.get(id)).div_ceil(step)))).collect()
        };
        for (id, name, now) in found {
            let a = anims.entry((entity.clone(), id.clone())).or_insert_with(|| Anim { name: format!("{entity} {name}"), id: id.clone(), was: 0, now, clips: BTreeMap::new() });
            a.was = a.was.max(was);
            for (r, clip, frame) in &frames { a.clips.entry(*clip).or_default().entry(*r).or_insert(*frame); }
            of_layer.entry(layer.clone()).or_default().push((entity.clone(), id));
        }
    }
    // (one whose clip shows nothing has no layer to go by. a single frame is what one the import could not read is given)
    for s in shown.iter().filter(|s| !s.frames.is_empty()) {
        let entity = s.entity.display().to_string();
        let Some((json, ls, kfs)) = ents.get(entity.as_str()) else { continue };
        let Some(a) = json["animations"].as_array().into_iter().flatten().find(|a| if s.id.is_empty() { a["name"] == s.anim.as_str() } else { a["$id"] == s.id.as_str() }) else { continue };
        if anims.contains_key(&(entity.clone(), a["$id"].as_str().unwrap_or("").to_string())) { continue }
        let now = total_of(a, |id| ls.get(id), |id| kfs.get(id)).div_ceil(s.step.max(1) as usize);
        if now > 1 && now != s.frames.len() { out.not_written.push(format!("{entity} {}: {now} frame(s), but its clip keeps its {}: it shows nothing to go by", a["name"].as_str().unwrap_or(""), s.frames.len())); }
    }
    if anims.values().all(|a| a.now.is_none_or(|n| n == a.was)) { return Ok(out) }

    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let mut clips: HashMap<u16, Clip> = HashMap::new();
    let placed = |tags: &[swf::Tag]| -> BTreeSet<u16> { tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) => match p.action { swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) => Some(c), _ => None }, _ => None }).collect() };
    for c in placed(&parsed.tags) { clips.entry(c).or_default().within.insert(0); }
    let mut root_labels: BTreeMap<u16, BTreeSet<String>> = BTreeMap::new();
    for t in &parsed.tags {
        match t {
            swf::Tag::DefineSprite(s) => {
                let c = clips.entry(s.id).or_default();
                c.frames = s.num_frames;
                let mut frame = 0;
                for t in &s.tags { match t { swf::Tag::ShowFrame => frame += 1, swf::Tag::FrameLabel(l) => c.labels.push((frame, l.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string())), _ => {} } }
                if root.is_some_and(|r| r.0 == s.id) {
                    let mut label = String::new();
                    for (f, on) in crate::swf_timeline::frames(&s.tags).iter().enumerate() {
                        if let Some((_, l)) = clips[&s.id].labels.iter().rfind(|(at, _)| *at as usize == f) { label = l.clone(); }
                        for p in on { root_labels.entry(p.char_id).or_default().insert(label.clone()); }
                    }
                }
                for c in placed(&s.tags) { clips.entry(c).or_default().within.insert(s.id); }
            }
            swf::Tag::SymbolClass(links) => for l in links { clips.entry(l.id).or_default().class = Some(l.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).replace("::", ".")); },
            _ => {}
        }
    }
    for s in splits {
        let copy = Clip { class: s.class.clone(), ..clips.get(&s.of).cloned().unwrap_or_default() };
        clips.insert(s.id, copy);
        for c in clips.values_mut() { if c.within.contains(&s.of) { c.within.insert(s.id); } }
        if let Some(l) = root_labels.get_mut(&s.of) { l.retain(|l| !s.labels.contains(l)); }
        root_labels.insert(s.id, s.labels.iter().cloned().collect());
    }
    // (a copy linked to its clip's own class goes by its clip)
    let mut by_class: BTreeMap<&str, BTreeSet<u16>> = BTreeMap::new();
    for (id, c) in clips.iter().filter(|(id, c)| !splits.iter().any(|s| s.id == **id && clips.get(&s.of).is_some_and(|o| o.class == c.class))) { if let Some(class) = &c.class { by_class.entry(class).or_default().insert(*id); } }
    // (of two clips of one class, the one its animation's layers are on)
    let mut clip_of: Vec<Option<u16>> = vec![None; shown.len()];
    for (n, s) in shown.iter().enumerate() {
        let Some(ids) = by_class.get(s.class.as_str()) else { continue };
        let Some(a) = anims.values_mut().find(|a| a.id == s.id || (s.id.is_empty() && a.name == format!("{} {}", s.entity.display(), s.anim))) else { continue };
        let Some(&clip) = ids.iter().find(|c| a.clips.contains_key(c)).or(ids.first()) else { continue };
        clip_of[n] = Some(clip);
        for (r, f) in s.frames.iter().enumerate() { if *f > 0 { a.clips.entry(clip).or_default().insert(r, *f as u16 - 1); } }
    }

    // the length each clip can have: the animations' own clips first, then the ones placed in those
    let on: BTreeMap<u16, Vec<&Anim>> = anims.values().fold(BTreeMap::new(), |mut m, a| { for c in a.clips.keys() { m.entry(*c).or_insert_with(Vec::new).push(a); } m });
    let own = |a: &Anim, c: u16| !clips.get(&c).is_some_and(|x| x.within.iter().any(|w| a.clips.contains_key(w)));
    let changed: Vec<u16> = on.iter().filter(|(_, l)| l.iter().any(|a| a.now.is_some_and(|n| n != a.was))).map(|(c, _)| *c).collect();
    let mut to: BTreeMap<u16, (u16, u16)> = BTreeMap::new();
    let short = |a: &Anim| a.name.rsplit(' ').next().unwrap_or_default().to_string();
    for inner in [false, true] {
        for &c in &changed {
            let (Some(clip), list) = (clips.get(&c), &on[&c]) else { continue };
            if list.iter().any(|a| !own(a, c)) != inner { continue }
            let count = clip.frames as usize;
            // the last clip frame each animation wants, plus one
            let wants: Option<Vec<usize>> = list.iter().map(|a| Some(a.from(c)? + a.now.unwrap_or(a.was))).collect();
            let whole = list.iter().filter_map(|a| Some(a.from(c)? + a.was)).max() == Some(count);
            let fits = || -> Result<usize, String> {
                let wants = wants.as_ref().filter(|_| whole).ok_or("it shows part of its clip, or loops it")?;
                let want = *wants.iter().max().unwrap_or(&count);
                if want > count {
                    if list.iter().any(|a| a.from(c) != Some(0)) { return Err("it shows part of its clip".into()) }
                    if let Some((a, _)) = list.iter().zip(wants).find(|(_, w)| **w != want) { return Err(format!("{} shows it too", short(a))) }
                }
                if want == count {
                    let a = list.iter().zip(wants).find(|(_, w)| **w == count).map(|(a, _)| short(a)).unwrap_or_default();
                    return Err(format!("{a} shows it too"))
                }
                for w in &clip.within {
                    if let Some((_, ids)) = root.filter(|r| r.0 == *w) {
                        if let Some(l) = root_labels.get(&c).into_iter().flatten().find(|l| !ids.get(*l).is_some_and(|id| list.iter().any(|a| a.id == *id))) { return Err(format!("the package shows it on {l} too")) }
                    } else if !to.get(w).is_some_and(|(was, now)| *was as usize == count && *now as usize == want) {
                        return Err("another clip of the package has it inside".into())
                    }
                }
                if let Some((_, l)) = clip.labels.iter().find(|(f, _)| *f as usize >= want) { return Err(format!("its label {l} is on a frame taken off")) }
                if want == 0 || want > u16::MAX as usize { return Err("a clip has a frame at least".into()) }
                if want < count && clips.iter().any(|(id, o)| *id != c && o.class.is_some() && o.class == clip.class) { return Err("another clip of the package has its class".into()) }
                if let Some(code) = clip.class.as_deref().and_then(&code).filter(|_| want < count) {
                    if !code.read { return Err("its code did not read".into()) }
                    if let Some(f) = code.jumps.iter().find(|f| **f as usize > want && **f as usize <= count) { return Err(format!("its code goes to frame {f}")) }
                }
                Ok(want)
            };
            let moved = list.iter().filter(|a| a.now.is_some_and(|n| n != a.was));
            match fits() {
                Ok(want) => {
                    to.insert(c, (count as u16, want as u16));
                    out.changes.push(Change::Length { clip: c, frames: want as u16 });
                    if inner { continue }
                    for a in moved {
                        let now = a.now.unwrap_or(a.was);
                        if a.from(c).unwrap_or(0) + now == want { out.written.push(format!("{}: {now} frame(s), its clip as long", a.name)); }
                        else { out.not_written.push(format!("{}: {now} frame(s), but its clip ends at {want}, as another animation shows it", a.name)); }
                    }
                    if let Some(class) = &clip.class {
                        out.lengths.insert(class.clone(), (count as u32, want as u32));
                        if code(class).is_some_and(|c| !c.jumps.is_empty()) { out.written.push(format!("{class}: its code goes to a frame by its number, which it keeps")); }
                    }
                }
                Err(why) => if !inner { for a in moved { out.not_written.push(format!("{}: {} frame(s), but its clip keeps its {count}: {why}", a.name, a.now.unwrap_or(0))); } },
            }
        }
    }
    if to.is_empty() { return Ok(out) }

    // (a clip inside one made longer has frames of its own to go on to there, whatever the layers show)
    for t in &parsed.tags {
        let swf::Tag::DefineSprite(s) = t else { continue };
        let grown: Vec<u16> = std::iter::once(s.id).chain(splits.iter().filter(|x| x.of == s.id).map(|x| x.id)).filter(|c| to.get(c).is_some_and(|(was, now)| now > was)).collect();
        if grown.is_empty() { continue }
        let inside: BTreeSet<u16> = crate::swf_timeline::frames(&s.tags).last().into_iter().flatten().map(|p| p.char_id).filter(|c| !to.contains_key(c) && clips.get(c).is_some_and(|c| c.frames > 1)).collect();
        for a in grown.iter().flat_map(|c| &on[c]) { for c in &inside { out.not_written.push(format!("{}: clip {c} inside it plays on in its new frames, whatever its layers show there", a.name)); } }
    }

    // (a copy that keeps its length, of a clip that doesn't)
    for s in splits {
        if let (true, false, Some(c)) = (to.contains_key(&s.of), to.contains_key(&s.id), clips.get(&s.id)) { out.changes.push(Change::Length { clip: s.id, frames: c.frames }); }
    }

    // the records made as long
    let still = |clip: u16, frame: u16| clips.get(&clip).is_none_or(|c| c.frames <= 1).then_some(frame);
    let next = |clip: u16, frame: u16| if to.contains_key(&clip) { Some(frame + 1) } else { still(clip, frame) };
    for k in boxes.iter_mut() {
        let Some(&(was, now)) = to.get(&k.read.clip) else { continue };
        let Some(last) = k.read.frames.last().copied() else { continue };
        if now < was { let n = k.read.frames.iter().take_while(|f| f.frame < now).count(); k.read.frames.truncate(n); k.was.truncate(n); continue }
        for f in was..now { k.read.frames.push(FrameRead { frame: f, ..last }); let w = k.was.last().copied().flatten(); k.was.push(w); }
    }
    for k in &mut images.layers {
        let Some(a) = of_layer.get(&k.read.layer).and_then(|l| l.iter().find_map(|key| anims.get(key))) else { continue };
        let Some((&main, &(was, now))) = a.clips.keys().filter(|c| own(a, **c)).find_map(|c| to.get_key_value(c)) else { continue };
        let (step, r) = (k.step.max(1), &mut k.read);
        let Some(from) = a.from(main) else { continue };
        if now < was {
            let n = (now as usize).saturating_sub(from);
            r.frames.truncate(n); r.stack.truncate(n); r.nest.truncate(n); r.via.truncate(n);
            r.held.retain(|i| *i < n); r.merged.retain(|i| *i < n);
            r.pieces.retain(|i, _| *i < n); r.piece_at.retain(|i, _| *i < n);
            k.was.truncate(n * step); k.alpha.truncate(n * step);
            continue
        }
        let Some(last) = r.frames.len().checked_sub(1) else { continue };
        for i in last + 1..=last + (now - was) as usize {
            let there = i - 1;
            let stack = |s: Option<crate::image_map::Stack>| s.and_then(|s| Some(crate::image_map::Stack { frame: next(s.clip, s.frame)?, ..s }));
            let src = |s: crate::image_map::Src| Some(crate::image_map::Src { frame: next(s.clip, s.frame)?, ..s });
            let pic = k.was.last().cloned().flatten();
            // (what the frame's picture is there is only known where every clip it is in shows one frame, or grew too)
            let frame = r.frames[there].map(src);
            let pieces = r.pieces.get(&there).map(|(at, ps)| ps.iter().map(|p| src(*p)).collect::<Option<Vec<_>>>().map(|ps| (*at, ps)));
            // (and a clip whose last frames are empty is drawn from its first again: `entity_gen`)
            let round = r.stack.get(there).copied().flatten().is_some_and(|s| s.clip == main && s.frame as usize != from + there);
            let known = !round && (pic.is_none() || r.held.contains(&there) || matches!(frame, Some(Some(_))) || matches!(pieces, Some(Some(_))));
            r.frames.push(frame.flatten().filter(|_| known));
            if !r.stack.is_empty() { let s = stack(r.stack[there]); r.stack.push(s); }
            if !r.nest.is_empty() { let s = stack(r.nest[there]); r.nest.push(s); }
            if !r.via.is_empty() { let s = stack(r.via[there]); r.via.push(s); }
            if r.held.contains(&there) { r.held.push(i); }
            if r.merged.contains(&there) { r.merged.push(i); }
            if let Some(Some(p)) = pieces { r.pieces.insert(i, p); }
            if let Some(p) = r.piece_at.get(&there).cloned() { r.piece_at.insert(i, p); }
            if !known || r.plays_on.contains(&there) { r.plays_on.push(i); }
            let alpha = k.alpha.last().copied();
            for _ in 0..step { k.was.push(pic.clone()); if let Some(a) = alpha { k.alpha.push(a); } }
        }
    }
    for (s, clip) in shown.iter_mut().zip(clip_of) {
        let Some(&(was, now)) = clip.and_then(|c| to.get(&c)) else { continue };
        if now < was { s.frames.retain(|f| *f <= now as u32); } else { s.frames.extend(was as u32 + 1..=now as u32); }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_map::{LayerRead, Src, Stack};
    use serde_json::json;

    const PLAIN: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    /// clips as (id, frames, the characters placed on the first, a label and its frame), 9 linked to `Move`
    fn package(clips: &[(u16, u16, &[u16], Option<(&'static str, u16)>)]) -> Vec<u8> {
        use swf::{Tag, Twips};
        let mut tags: Vec<Tag> = clips.iter().map(|(id, frames, holds, label)| {
            let mut tags: Vec<Tag> = holds.iter().enumerate().map(|(i, c)| Tag::PlaceObject(Box::new(swf::PlaceObject {
                version: 2, action: swf::PlaceObjectAction::Place(*c), depth: i as u16 + 1, matrix: None, color_transform: None, ratio: None, name: None, clip_depth: None, class_name: None,
                filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None,
            }))).collect();
            for f in 0..*frames {
                if let Some((l, _)) = label.filter(|l| l.1 == f) { tags.push(Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str(l), is_anchor: false })); }
                tags.push(Tag::ShowFrame);
            }
            Tag::DefineSprite(swf::Sprite { id: *id, num_frames: *frames, tags })
        }).collect();
        tags.push(Tag::SymbolClass(vec![swf::SymbolClassLink { id: 9, class_name: swf::SwfStr::from_utf8_str("Move") }]));
        let mut out = Vec::new();
        swf::write_swf(&swf::Header { compression: swf::Compression::None, version: 10, stage_size: swf::Rectangle { x_min: Twips::ZERO, x_max: Twips::new(2000), y_min: Twips::ZERO, y_max: Twips::new(2000) }, frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1 }, &tags, &mut out).unwrap();
        out
    }

    /// clip 9's four frames (of `of`, from its `from`th), a layer each for its own picture, a one-frame
    /// clip's in it (7) and a two-frame clip's (8), on an animation now `now` frames long
    fn fitted(swf: &[u8], from: u16, now: usize, jumps: &[u32]) -> (Fit, Images) {
        let layer = |id: &str, nest: Option<(u16, u16)>| {
            let stack = |f: u16, depth| Some(Stack { clip: 9, frame: from + f, depth, clips: None });
            crate::image_map::Kept { entity: "e".into(), anims: vec!["go".into()], step: 1, was: vec![Some(("p".into(), [0.0; 5])); 4], alpha: vec![0.5; 4], sits: None, read: LayerRead {
                layer: id.into(), stack: (0..4).map(|f| stack(f, 1)).collect(),
                frames: (0..4).map(|f| Some(match nest { None => Src { clip: 9, frame: from + f, depth: 1, shape: 1, matrix: PLAIN, fill: PLAIN }, Some((c, n)) => Src { clip: c, frame: f % n, depth: 1, shape: 1, matrix: PLAIN, fill: PLAIN } })).collect(),
                nest: nest.map(|(c, n)| (0..4).map(|f| Some(Stack { clip: c, frame: f % n, depth: 1, clips: None })).collect()).unwrap_or_default(),
                via: nest.map(|_| (0..4).map(|f| stack(f, 2)).collect()).unwrap_or_default(), ..Default::default()
            } }
        };
        let mut images = Images { layers: vec![layer("a", None), layer("b", Some((7, 1))), layer("c", Some((8, 2)))], ..Default::default() };
        let ids = ["a", "b", "c"];
        let e = json!({ "animations": [{ "$id": "g", "name": "go", "layers": ids }], "layers": ids.map(|i| json!({ "$id": i, "name": i, "keyframes": [i] })), "keyframes": ids.map(|i| json!({ "$id": i, "length": now })) });
        let fit = fit(swf, &mut [], &mut images, &mut [], &[("e".into(), e)], None, &[], |c| (c == "Move").then(|| Code { jumps: jumps.to_vec(), read: true })).unwrap();
        (fit, images)
    }

    #[test]
    fn a_clip_is_as_long_as_its_animation_where_nothing_else_plays_it() {
        let plain = |label| package(&[(7, 1, &[], None), (8, 2, &[], None), (9, 4, &[1, 7, 8], label)]);
        let (fit, images) = fitted(&plain(None), 0, 6, &[]);
        assert_eq!((&fit.changes[..], fit.lengths.get("Move")), (&[Change::Length { clip: 9, frames: 6 }][..], Some(&(4, 6))));
        let at = |l: usize| -> Vec<Option<(u16, u16)>> { images.layers[l].read.frames[3..].iter().map(|s| s.map(|s| (s.clip, s.frame))).collect() };
        assert_eq!((at(0), at(1), at(2)), (vec![Some((9, 3)), Some((9, 4)), Some((9, 5))], vec![Some((7, 0)); 3], vec![Some((8, 1)), None, None]));
        assert_eq!(images.layers[1].read.via[5].map(|v| v.frame), Some(5));
        assert_eq!((images.layers[0].was.len(), images.layers[0].alpha.len()), (6, 6));
        // (the two-frame clip plays on in the frames added, and that is said)
        assert_eq!(images.layers[2].read.plays_on, [4, 5]);
        assert!(fit.not_written.len() == 1 && fit.not_written[0].contains("clip 8 inside it plays on"), "{:?}", fit.not_written);
        let (fit, images) = fitted(&plain(None), 0, 2, &[]);
        assert_eq!((&fit.changes[..], fit.not_written.len(), images.layers.iter().map(|l| l.read.frames.len()).collect::<Vec<_>>()), (&[Change::Length { clip: 9, frames: 2 }][..], 0, vec![2, 2, 2]));
        // as long as it was: nothing
        assert!(fitted(&plain(None), 0, 4, &[]).0.changes.is_empty());
        // what keeps a clip as it is, and what does not
        let kept = |swf: &[u8], from, now, jumps: &[u32]| { let f = fitted(swf, from, now, jumps).0; if f.changes.is_empty() { f.not_written.join("\n") } else { String::new() } };
        let inside = package(&[(7, 1, &[], None), (8, 2, &[], None), (9, 4, &[1, 7, 8], None), (10, 1, &[9], None)]);
        assert!(kept(&inside, 0, 6, &[]).contains("another clip of the package has it inside"));
        assert!(kept(&package(&[(7, 1, &[], None), (8, 2, &[], None), (9, 6, &[1, 7, 8], None)]), 0, 6, &[]).contains("part of its clip"));
        assert!(kept(&package(&[(7, 1, &[], None), (8, 2, &[], None), (9, 6, &[1, 7, 8], None)]), 2, 6, &[]).contains("part of its clip"));
        assert!(kept(&plain(Some(("hit", 2))), 0, 2, &[]).contains("its label hit"));
        assert_eq!(kept(&plain(Some(("hit", 1))), 0, 2, &[]), "");
        assert!(kept(&plain(None), 0, 2, &[3]).contains("its code goes to frame 3"));
        assert_eq!(kept(&plain(None), 0, 2, &[2]), "");
        assert!(fitted(&plain(None), 0, 6, &[2]).0.written.iter().any(|w| w.contains("by its number")));
    }

    #[test]
    fn of_two_clips_of_one_class_an_animations_is_the_one_its_layers_are_on() {
        // (clip 5, before clip 9, has its class too)
        let swf = linked(&[(5, 4), (9, 4)], &["go"]);
        let run = |swf: &[u8], now: usize| {
            let layer = crate::image_map::Kept { entity: "e".into(), anims: vec!["go".into()], step: 1, was: vec![Some(("p".into(), [0.0; 5])); 4], alpha: vec![1.0; 4], sits: None, read: LayerRead { layer: "a".into(), frames: (0..4).map(|f| Some(Src { clip: 9, frame: f, depth: 1, shape: 1, matrix: PLAIN, fill: PLAIN })).collect(), ..Default::default() } };
            let mut images = Images { layers: vec![layer], ..Default::default() };
            let mut shown = [Shown { entity: "e".into(), anim: "go".into(), id: "g".into(), class: "Move".into(), frames: vec![1, 2, 3, 4], step: 1 }];
            let e = json!({ "animations": [{ "$id": "g", "name": "go", "layers": ["a"] }], "layers": [{ "$id": "a", "name": "a", "keyframes": ["a"] }], "keyframes": [{ "$id": "a", "length": now }] });
            let f = fit(swf, &mut [], &mut images, &mut shown, &[("e".into(), e)], Some(&(20, HashMap::from([("go".to_string(), "g".to_string())]))), &[], |_| Some(Code { jumps: vec![], read: true })).unwrap();
            (f, shown[0].frames.len())
        };
        let (f, frames) = run(&swf, 6);
        assert_eq!((&f.changes[..], frames), (&[Change::Length { clip: 9, frames: 6 }][..], 6));
        // (cut, the class would lose the code the other clip still runs)
        let (f, frames) = run(&swf, 2);
        assert!(f.changes.is_empty() && frames == 4 && f.not_written[0].contains("another clip of the package has its class"), "{:?}", f.not_written);
        // a label placing the clip whose animation the project has nothing of
        let (f, frames) = run(&linked(&[(9, 4)], &["go", "other"]), 6);
        assert!(f.changes.is_empty() && frames == 4 && f.not_written[0].contains("the package shows it on other too"), "{:?}", f.not_written);
    }

    /// empty clips of (id, frames), all linked to `Move`, the last of them on each label of timeline 20
    fn linked(clips: &[(u16, u16)], labels: &[&'static str]) -> Vec<u8> {
        use swf::Tag;
        let mut tags: Vec<Tag> = clips.iter().map(|(id, n)| Tag::DefineSprite(swf::Sprite { id: *id, num_frames: *n, tags: (0..*n).map(|_| Tag::ShowFrame).collect() })).collect();
        let on = clips.last().unwrap().0;
        let line = labels.iter().flat_map(|l| [Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str(l), is_anchor: false }), Tag::PlaceObject(Box::new(swf::PlaceObject {
            version: 2, action: swf::PlaceObjectAction::Place(on), depth: 1, matrix: None, color_transform: None, ratio: None, name: None, clip_depth: None, class_name: None,
            filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None,
        })), Tag::ShowFrame, Tag::RemoveObject(swf::RemoveObject { depth: 1, character_id: None })]).collect();
        tags.push(Tag::DefineSprite(swf::Sprite { id: 20, num_frames: labels.len() as u16, tags: line }));
        tags.push(Tag::SymbolClass(clips.iter().map(|(id, _)| swf::SymbolClassLink { id: *id, class_name: swf::SwfStr::from_utf8_str("Move") }).collect()));
        let mut out = Vec::new();
        swf::write_swf(&swf::Header { compression: swf::Compression::None, version: 10, stage_size: Default::default(), frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1 }, &tags, &mut out).unwrap();
        out
    }
}

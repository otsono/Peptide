//! an animation added to an entity of a package kept in SSF2's format, as its package has one. a fighter's, or a
//! projectile's whose labels each place a clip: a frame of its timeline with the animation's name for its label,
//! placing a clip of its own where the other labels place theirs, with a class of its own running its frame
//! scripts. one that plays its clip through, as an effect does: a label and frames after the clip's own.

use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use ssf2_converter::box_map::{self, then, Affine, Change, Fresh};
use ssf2_converter::image_map;
use ssf2_converter::swf::{self, Tag};
use ssf2_converter::swf_timeline;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::native_frames;
use crate::native_split::{class_of, Record};

/// an entity with new animations (each one's `$id`), and the clip of the package it was made from (or why
/// that is not known: it is another package's, or a menu's)
pub struct Timeline { pub entity: String, pub clip: Result<u16, String>, pub fighter: bool, pub new: Vec<String> }

/// the same, once its clip is known
struct On<'a> { entity: &'a str, clip: u16, fighter: bool }

/// the package with the new animations in: their clips, or their clips' frames, empty until their layers are planned
/// (`fresh`)
#[derive(Default)]
pub struct Added { pub swf: Vec<u8>, pub fresh: Vec<Fresh>, pub written: Vec<String>, pub not_written: Vec<String>,
    /// the animations put in and the ones that were not, by their entity and `$id`
    pub made: BTreeSet<(String, String)>, pub refused: BTreeSet<(String, String)>,
    /// the method each new frame of a clip's class runs
    pub code: BTreeMap<String, BTreeMap<u32, String>> }

/// the frame of the timeline another label's is modelled on (`shared` is the editor's space to the timeline's)
struct Like { label: String, depth: u16, class: String, space: Affine, shared: Affine, step: usize }

/// a timeline as its labels show it: each label's frame (from none), what is placed there by its depth, and
/// how many frames there are
struct Line { labels: BTreeMap<u32, String>, shown: Vec<BTreeMap<u16, (u16, Affine, bool)>>, frames: u32 }

fn line_of(swf_bytes: &[u8], clip: u16) -> Result<Line> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let s = parsed.tags.iter().find_map(|t| match t { Tag::DefineSprite(s) if s.id == clip => Some(s), _ => None }).ok_or_else(|| anyhow!("its clip is not in the package"))?;
    let clips: BTreeSet<u16> = parsed.tags.iter().filter_map(|t| match t { Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
    let (mut labels, mut frame) = (BTreeMap::new(), 0);
    for t in &s.tags {
        match t {
            Tag::FrameLabel(l) => { labels.insert(frame, l.label.to_string_lossy(swf::SwfStr::encoding_for_version(buf.header.version()))); }
            Tag::ShowFrame => frame += 1,
            _ => {}
        }
    }
    let shown = swf_timeline::frames(&s.tags).iter().map(|f| f.iter().map(|p| {
        let m = &p.matrix;
        (p.depth, (p.char_id, [m.a, m.b, m.c, m.d, m.tx, m.ty], p.name.is_some() && clips.contains(&p.char_id)))
    }).collect()).collect();
    Ok(Line { labels, shown, frames: frame.max(s.num_frames as u32) })
}

/// a class for a clip where the clip to go by has none that read
const BARE: &str = "package {\n\timport flash.display.MovieClip;\n\n\tpublic dynamic class Bare extends MovieClip {\n\t\tpublic function Bare() {\n\t\t\tsuper();\n\t\t}\n\t}\n}\n";

/// a label whose clip a new one can be placed like, laid out in the editor as most of the entity's
/// animations are, and whether all of them are. an animation is a fighter's label, and any other entity's shows the clip one places
fn like(swf_bytes: &[u8], record: &Record, root: &On, line: &Line, classes: &HashMap<String, String>) -> Result<(Like, bool)> {
    // (each space the animations are laid out in: a label to go by, how many are in it, and the space)
    let mut found: Vec<(Like, usize, Affine)> = Vec::new();
    // (a box is read exactly where its clip is placed. a picture is read turned and sized without its skew, so
    // where one is says so only for an entity with no box)
    let boxed = record.boxes.iter().any(|k| k.entity == root.entity && !k.read.frames.is_empty());
    for (frame, label) in &line.labels {
        let Some(placed) = line.shown.get(*frame as usize) else { continue };
        let on = |entity: &str, anims: &[String]| entity == root.entity && (!root.fighter || anims.contains(label));
        let here = |clip: u16| root.fighter || placed.values().any(|p| p.2 && p.0 == clip);
        let picture = record.images.layers.iter().filter(|k| !boxed && on(&k.entity, &k.anims)).find_map(|k| k.read.frames.iter().enumerate().find_map(|(r, s)| {
            if k.read.nest.get(r).is_some_and(Option::is_some) { return None }
            Some((s.as_ref().filter(|s| here(s.clip))?.clip, image_map::clip_space(s.as_ref()?, k.was.get(r * k.step)?.as_ref()?)?, k.step))
        }));
        let boxes = record.boxes.iter().find(|k| on(&k.entity, &k.anims) && !k.read.frames.is_empty() && here(k.read.clip)).and_then(|k| Some((k.read.clip, box_map::clip_space(k)?, k.step as usize)));
        let Some((read, space, step)) = boxes.or(picture) else { continue };
        let Some((depth, (clip, at, _))) = placed.iter().find(|(_, p)| p.2 && p.0 == read) else { continue };
        // (the editor's space to the timeline's own)
        let shared = then(at, &space);
        let class = class_of(swf_bytes, *clip)?.filter(|c| classes.contains_key(c)).unwrap_or_default();
        let one = Like { label: label.clone(), depth: *depth, class, space, shared, step: step.max(1) };
        match found.iter_mut().find(|(_, _, s)| s.iter().zip(&shared).enumerate().all(|(i, (a, b))| (a - b).abs() <= if i < 4 { 0.01 } else { 0.5 })) {
            // (one whose class did not read gives way to one whose did)
            Some((had, n, _)) => { *n += 1; if had.class.is_empty() && !one.class.is_empty() { *had = one; } }
            None => found.push((one, 1, shared)),
        }
    }
    let same = found.len() == 1;
    // (of as many, the first)
    found.into_iter().rev().max_by_key(|f| f.1).map(|f| (f.0, same)).ok_or_else(|| anyhow!("no animation of it shows a clip of the package to go by"))
}

impl Added {
    /// the entities without the animations refused, whose layers go nowhere
    pub fn planned(&self, entities: &[(String, Value)]) -> Vec<(String, Value)> {
        let mut out = entities.to_vec();
        for (path, e) in &mut out {
            let Some(anims) = e["animations"].as_array_mut() else { continue };
            let refused = |a: &Value| a["$id"].as_str().is_some_and(|i| self.refused.contains(&(path.clone(), i.to_string())));
            let of = |a: &Value| a["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(String::from)).collect::<Vec<_>>();
            let kept: BTreeSet<String> = anims.iter().filter(|a| !refused(a)).flat_map(of).collect();
            let gone: BTreeSet<String> = anims.iter().filter(|a| refused(a)).flat_map(of).filter(|l| !kept.contains(l)).collect();
            anims.retain(|a| !refused(a));
            if let Some(l) = e["layers"].as_array_mut() { l.retain(|l| !l["$id"].as_str().is_some_and(|i| gone.contains(i))); }
        }
        out
    }
}

/// each new animation put in the package, or why it is not. `lengths` are the changes to how long clips are, of which
/// the ones to a clip that gets more frames are made first and taken out, and `copies` the copies wanted of clips
pub fn add(dir: &Path, swf_bytes: Vec<u8>, record: &Record, timelines: &[Timeline], entities: &[(String, Value)], taken: &BTreeMap<String, String>, lengths: &mut Vec<Change>, copies: &[Change]) -> Result<Added> {
    let mut out = Added { swf: swf_bytes, ..Default::default() };
    if timelines.iter().all(|t| t.new.is_empty()) { return Ok(out) }
    let classes = native_frames::classes_of(dir)?;
    let mut taken: BTreeSet<String> = taken.keys().cloned().collect();
    for root in timelines.iter().filter(|t| !t.new.is_empty()) {
        let Some((_, entity)) = entities.iter().find(|(p, _)| *p == root.entity) else { continue };
        let mine = |a: &&Value| a["$id"].as_str().is_some_and(|i| root.new.iter().any(|n| n == i));
        let clip = match &root.clip { Ok(c) => *c, Err(why) => {
            for a in entity["animations"].as_array().into_iter().flatten().filter(mine) {
                out.not_written.push(format!("{} {}: a new animation, not put in the package: {why}", root.entity, a["name"].as_str().unwrap_or_default()));
                out.refused.insert((root.entity.clone(), a["$id"].as_str().unwrap_or_default().into()));
            }
            continue
        } };
        let root = &On { entity: &root.entity, clip, fighter: root.fighter };
        let mut texts = native_frames::class_texts(&out.swf)?;
        let main = class_of(&out.swf, root.clip)?.unwrap_or_default();
        let line = line_of(&out.swf, root.clip).map(|line| {
            let model = like(&out.swf, record, root, &line, &classes);
            // (a timeline that plays on past its last label would play on into a new one. one frame with no code is given its stop)
            let places = root.fighter || line.labels.keys().any(|f| line.shown.get(*f as usize).is_some_and(|s| s.values().any(|p| p.2)));
            let bare = !root.fighter && line.frames == 1 && texts.get(&main).is_some_and(|t| native_frames::frame_list(t).is_empty());
            let stops = root.fighter || texts.get(&main).and_then(|t| native_frames::method_body(t, native_frames::frame_list(t).get(&line.frames.checked_sub(1)?)?)).is_some_and(|c| c.contains("stop()"));
            (line, model, places, stops, bare)
        });
        for a in entity["animations"].as_array().into_iter().flatten().filter(mine) {
            let (name, id) = (a["name"].as_str().unwrap_or_default(), a["$id"].as_str().unwrap_or_default());
            let done = match &line {
                Err(e) => Err(anyhow!("{e:#}")),
                Ok((_, _, true, false, false)) => Err(anyhow!("its timeline plays on past its last label, so a new one would change it")),
                Ok((_, model, true, _, bare)) => model.as_ref().map_err(|e| anyhow!("{e}")).and_then(|m| labelled(dir, &mut out, record, root, entity, a, m, &main, *bare, &classes, &mut taken)),
                Ok((_, model, false, ..)) => ranged(dir, &mut out, record, root, entity, a, model.as_ref().ok().map(|m| &m.0), &main, &classes, &mut texts, lengths, copies),
            };
            let key = (root.entity.to_string(), id.to_string());
            if let Err(e) = done { out.not_written.push(format!("{} {name}: a new animation, not put in the package: {e:#}", root.entity)); out.refused.insert(key); } else { out.made.insert(key); }
        }
    }
    Ok(out)
}

/// the frames a new animation has, and the labels it has inside it by frame, where it can be put in the package
fn fits(record: &Record, root: &On, line: &Line, entity: &Value, a: &Value, step: usize) -> Result<(usize, BTreeMap<u16, String>)> {
    let (name, id) = (a["name"].as_str().unwrap_or_default(), a["$id"].as_str().unwrap_or_default());
    let find = |list: &str| -> HashMap<&str, &Value> { entity[list].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
    let (layers, keyframes) = (find("layers"), find("keyframes"));
    let all: Vec<&Value> = entity["animations"].as_array().into_iter().flatten().collect();
    if name.is_empty() || name.contains(['"', '\\']) { bail!("which a label can't be called") }
    if line.labels.values().any(|l| l == name) || all.iter().filter(|o| o["name"] == name).count() > 1 { bail!("whose name another label has") }
    let mine: Vec<&str> = a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if all.iter().any(|o| o["$id"] != id && o["layers"].as_array().into_iter().flatten().any(|l| l.as_str().is_some_and(|l| mine.contains(&l)))) { bail!("which shares a layer with another") }
    // (a layer of an imported animation is the package's clip, not a new one)
    if record.boxes.iter().map(|k| (&k.entity, &k.read.layer)).chain(record.images.layers.iter().map(|k| (&k.entity, &k.read.layer))).any(|(e, l)| *e == root.entity && mine.contains(&l.as_str())) { bail!("which has a layer of one taken out") }
    let frames = (native_frames::total_of(entity, a) as usize).div_ceil(step);
    if frames == 0 || frames > u16::MAX as usize { bail!("with {frames} frames") }
    let mut labels = BTreeMap::new();
    for l in mine.iter().filter_map(|l| layers.get(l)).filter(|l| l["type"] == "LABEL") {
        let mut start = 0;
        for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| keyframes.get(k.as_str()?)) {
            if let Some(n) = k["name"].as_str().filter(|n| !n.is_empty()) { labels.entry((start / step) as u16).or_insert_with(|| n.to_string()); }
            start += k["length"].as_u64().unwrap_or(1) as usize;
        }
    }
    Ok((frames, labels))
}

/// a new animation as a label of its entity's timeline with a clip of its own
#[allow(clippy::too_many_arguments)]
fn labelled(dir: &Path, out: &mut Added, record: &Record, root: &On, entity: &Value, a: &Value, (model, same): &(Like, bool), main: &str, bare: bool, classes: &HashMap<String, String>, taken: &mut BTreeSet<String>) -> Result<()> {
    let (name, id) = (a["name"].as_str().unwrap_or_default(), a["$id"].as_str().unwrap_or_default());
    // (read again for each: two entities can be made from one clip)
    let line = line_of(&out.swf, root.clip)?;
    let (frames, labels) = fits(record, root, &line, entity, a, model.step)?;
    // (its class is called after it, in the package its other clips' are in)
    let mut word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if let Some(c) = word.get_mut(..1) { c.make_ascii_uppercase(); }
    let at = model.class.rfind('.').map_or("", |i| &model.class[..=i]);
    let class = (1..).map(|n| format!("{at}{word}_{n}")).map(|c| if c[at.len()..].starts_with(|c: char| c.is_ascii_digit()) { format!("{at}_{}", &c[at.len()..]) } else { c })
        .find(|c| !classes.contains_key(c) && !taken.contains(c)).unwrap_or_default();
    let (of, lost) = native_frames::class_for(dir, root.entity, (name, id), frames as u32, model.step as u32, classes, &model.class)?;
    let (source, whole) = native_frames::new_class(dir, root.entity, (name, id), frames as u32, model.step as u32, classes.get(&of).map_or(BARE, String::as_str), if of.is_empty() { "Bare" } else { &of }, &class)?;
    let texts = native_frames::class_texts(&out.swf)?;
    let text = texts.get(main).ok_or_else(|| anyhow!("the class of its timeline did not read"))?;
    let (coded, _) = as3c::into_package(&out.swf, &[source]).map_err(|e| anyhow!("its code does not compile: {e:#}"))?;
    // (what runs on the frame before it, where nothing did)
    let first = bare && native_frames::frame_list(text).is_empty();
    let coded = if first { as3c::into_package(&coded, &[native_frames::stopped(text, main)?]).map_err(|e| anyhow!("its timeline's stop does not compile: {e:#}"))?.0 } else { coded };
    let text = if first { native_frames::class_texts(&coded)?.remove(main).ok_or_else(|| anyhow!("the class of its timeline did not read"))? } else { text.clone() };
    let (label, coded_alike) = native_frames::label_code(&text, main, &line.labels, &model.label, line.frames, name)?;
    if first { out.code.entry(main.to_string()).or_default().extend(native_frames::frame_list(&text)); }
    let (coded, _) = as3c::into_package(&coded, &[label]).map_err(|e| anyhow!("its label's code does not compile: {e:#}"))?;
    let (swf, clip) = ssf2_converter::clip_write::add_label(&coded, root.clip, &model.label, model.depth, name, frames as u16, &labels, &class)?;
    if let Some(m) = native_frames::class_texts(&swf)?.get(main).and_then(|t| native_frames::frame_list(t).remove(&line.frames)) { out.code.entry(main.to_string()).or_default().insert(line.frames, m); }
    out.swf = swf;
    out.fresh.push(Fresh { entity: root.entity.to_string(), anim: name.to_string(), clip, from: 0, frames, step: model.step, space: model.space });
    taken.insert(class);
    out.written.push(format!("{} {name}: a label and a clip of its own, {frames} frame(s). it plays when code sends {}{}{}{}", root.entity, if root.fighter { "the fighter to it, and starts as an attack only with an entry of that name in the fighter's attack data, which its attacks take their values from" } else { "it there" }, if *same { String::new() } else { format!(". it is placed as {} is, as the animations beside it are not all laid out alike", model.label) }, if whole { "" } else { ". its clip starts without the setup the others' code does" }, if coded_alike { "" } else { ". its label runs the code most of the other labels' frames do, as they do not all run the same" }));
    if !lost.is_empty() { out.not_written.push(format!("{} {name}: its code uses {}, which the class of its clip has not", root.entity, lost.join(", "))); }
    Ok(())
}

/// a new animation as a label and frames after the ones its entity's clip has: the clip plays round its own frames,
/// and the new ones round theirs, unless code sends it from one to the other
#[allow(clippy::too_many_arguments)]
fn ranged(dir: &Path, out: &mut Added, record: &Record, root: &On, entity: &Value, a: &Value, model: Option<&Like>, main: &str, classes: &HashMap<String, String>, texts: &mut HashMap<String, String>, lengths: &mut Vec<Change>, copies: &[Change]) -> Result<()> {
    let (name, id) = (a["name"].as_str().unwrap_or_default(), a["$id"].as_str().unwrap_or_default());
    let text = texts.get(main).ok_or_else(|| anyhow!("the class of its clip did not read"))?;
    let made = native_frames::method_body(text, main.rsplit('.').next().unwrap_or(main)).unwrap_or_default();
    if ssf2_converter::as3_source::UNREAD.iter().any(|m| made.contains(m)) { bail!("the class of its clip did not read whole") }
    if text.contains("totalFrames") { bail!("its clip's code goes by how many frames it has") }
    if copies.iter().any(|c| matches!(c, Change::Copy { of, .. } if *of == root.clip)) { bail!("its clip is another animation's too, and one of them was edited: undo that, or make this one there") }
    // (its clip as long as the project has it, before the new frames go on)
    let (mine, rest): (Vec<Change>, Vec<Change>) = std::mem::take(lengths).into_iter().partition(|c| matches!(c, Change::Length { clip, .. } if *clip == root.clip));
    *lengths = rest;
    if !mine.is_empty() { out.swf = box_map::write(&out.swf, &mine)?.0; }
    let line = line_of(&out.swf, root.clip)?;
    // where the editor has it: as its other animations are on this clip, else on the clips it places, else as the clip itself is
    let kept = || record.images.layers.iter().filter(|k| k.entity == root.entity).map(|k| k.step).chain(record.boxes.iter().filter(|k| k.entity == root.entity).map(|k| k.step as usize));
    let spot = image_map::spots(&record.images).into_iter().filter(|s| s.entity == root.entity).find_map(|s| s.at.values().find(|a| a.0 == root.clip).map(|a| (a.2, s.step)));
    let (space, step) = spot.or(model.map(|m| (m.shared, m.step))).unwrap_or(([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], kept().max().unwrap_or(1)));
    let (frames, mut labels) = fits(record, root, &line, entity, a, step.max(1))?;
    // (a label inside it whose name the clip has already gets one of its own, as a jump goes to the first of a name)
    labels.retain(|f, l| *f > 0 || l != name);
    let had: BTreeSet<&str> = line.labels.values().map(String::as_str).chain([name]).collect();
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    let own: BTreeSet<String> = labels.values().cloned().collect();
    for l in labels.values_mut().filter(|l| had.contains(l.as_str())) {
        let free = (1..).map(|n| if n == 1 { format!("{name}_{l}") } else { format!("{name}_{l}_{n}") }).find(|n| !had.contains(n.as_str()) && !own.contains(n)).unwrap_or_default();
        *l = renamed.entry(l.clone()).or_insert(free).clone();
    }
    let lost = native_frames::lost_in(dir, root.entity, (name, id), frames as u32, step.max(1) as u32, classes, main)?;
    let (swf, from) = ssf2_converter::clip_write::add_range(&out.swf, root.clip, name, frames as u16, &labels)?;
    let (source, methods, past) = native_frames::range_code(dir, root.entity, (name, id), (line.frames, u32::from(from), frames as u32, step.max(1) as u32), text, main, &renamed)?;
    let (swf, _) = as3c::into_package(&swf, &[source]).map_err(|e| anyhow!("its code does not compile: {e:#}"))?;
    *texts = native_frames::class_texts(&swf)?;
    out.swf = swf;
    out.code.entry(main.to_string()).or_default().extend(methods);
    out.fresh.push(Fresh { entity: root.entity.to_string(), anim: name.to_string(), clip: root.clip, from, frames, step: step.max(1), space });
    out.written.push(format!("{} {name}: a label at the end of its own clip, {frames} frame(s). it plays when code sends the clip there, and goes round until its code stops or removes it{}", root.entity, renamed.iter().map(|(l, n)| format!(". its label {l} is {n} there")).collect::<String>()));
    if !lost.is_empty() { out.not_written.push(format!("{} {name}: its code uses {}, which the class of its clip has not", root.entity, lost.join(", "))); }
    if !past.is_empty() { out.not_written.push(format!("{} {name}: its code goes to frame {} by number, which it has not", root.entity, past.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))); }
    Ok(())
}

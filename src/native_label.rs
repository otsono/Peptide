//! an animation added to a fighter kept in SSF2's format, as its package has one: a frame of the fighter's
//! timeline with the animation's name for its label, placing a clip of its own where the other labels
//! place theirs, with a class of its own running its frame scripts.

use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use ssf2_converter::box_map::{self, then, Affine, Fresh};
use ssf2_converter::image_map;
use ssf2_converter::swf::{self, Tag};
use ssf2_converter::swf_timeline;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::native_frames;
use crate::native_split::{class_of, Record, Root};

/// the package with the fighter's new animations in: their clips, empty until their layers are planned
/// (`fresh`)
pub struct Added { pub swf: Vec<u8>, pub fresh: Vec<Fresh>, pub written: Vec<String>, pub not_written: Vec<String>, pub made: BTreeSet<String>, pub refused: BTreeSet<String>,
    /// the fighter's own class, and the method each new label's frame runs
    pub code: (String, BTreeMap<u32, String>) }

/// the frame of the fighter's timeline another label's is modelled on
struct Like { label: String, depth: u16, class: String, space: Affine, step: usize }

/// a timeline as its labels show it: each label's frame (from none), what is placed there by its depth, and
/// how many frames there are
struct Line { labels: BTreeMap<u32, String>, shown: Vec<BTreeMap<u16, (u16, Affine, bool)>>, frames: u32 }

fn line_of(swf_bytes: &[u8], clip: u16) -> Result<Line> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let s = parsed.tags.iter().find_map(|t| match t { Tag::DefineSprite(s) if s.id == clip => Some(s), _ => None }).ok_or_else(|| anyhow!("the fighter's timeline is not in the package"))?;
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

/// a label whose clip a new one can be placed like, laid out in the editor as most of the fighter's
/// animations are, and whether all of them are
fn like(swf_bytes: &[u8], record: &Record, root: &Root, line: &Line, classes: &HashMap<String, String>) -> Result<(Like, bool)> {
    // (each space the animations are laid out in: a label to go by, how many are in it, and the space)
    let mut found: Vec<(Like, usize, Affine)> = Vec::new();
    // (a box is read exactly where its clip is placed. a picture is read turned and sized without its skew, so
    // where one is says so only for a fighter with no box)
    let boxed = record.boxes.iter().any(|k| k.entity == root.entity && !k.read.frames.is_empty());
    for (frame, label) in &line.labels {
        let on = |entity: &str, anims: &[String]| entity == root.entity && anims.contains(label);
        let picture = record.images.layers.iter().filter(|k| !boxed && on(&k.entity, &k.anims)).find_map(|k| k.read.frames.iter().enumerate().find_map(|(r, s)| {
            if k.read.nest.get(r).is_some_and(Option::is_some) { return None }
            Some((s.as_ref()?.clip, image_map::clip_space(s.as_ref()?, k.was.get(r * k.step)?.as_ref()?)?, k.step))
        }));
        let boxes = record.boxes.iter().find(|k| on(&k.entity, &k.anims) && !k.read.frames.is_empty()).and_then(|k| Some((k.read.clip, box_map::clip_space(k)?, k.step as usize)));
        let Some((read, space, step)) = boxes.or(picture) else { continue };
        let Some((depth, (clip, at, _))) = line.shown.get(*frame as usize).and_then(|f| f.iter().find(|(_, p)| p.2 && p.0 == read)) else { continue };
        // (the editor's space to the fighter's own)
        let shared = then(at, &space);
        let class = class_of(swf_bytes, *clip)?.filter(|c| classes.contains_key(c)).unwrap_or_default();
        let one = Like { label: label.clone(), depth: *depth, class, space, step: step.max(1) };
        match found.iter_mut().find(|(_, _, s)| s.iter().zip(&shared).enumerate().all(|(i, (a, b))| (a - b).abs() <= if i < 4 { 0.01 } else { 0.5 })) {
            // (one whose class did not read gives way to one whose did)
            Some((had, n, _)) => { *n += 1; if had.class.is_empty() && !one.class.is_empty() { *had = one; } }
            None => found.push((one, 1, shared)),
        }
    }
    let same = found.len() == 1;
    // (of as many, the first)
    found.into_iter().rev().max_by_key(|f| f.1).map(|f| (f.0, same)).ok_or_else(|| anyhow!("no animation of the fighter shows a clip of the package to go by"))
}

impl Added {
    /// the entities without the animations refused, whose layers go nowhere
    pub fn planned(&self, entities: &[(String, Value)]) -> Vec<(String, Value)> {
        let mut out = entities.to_vec();
        for (_, e) in &mut out {
            let Some(anims) = e["animations"].as_array_mut() else { continue };
            let refused = |a: &Value| a["$id"].as_str().is_some_and(|i| self.refused.contains(i));
            let of = |a: &Value| a["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(String::from)).collect::<Vec<_>>();
            let kept: BTreeSet<String> = anims.iter().filter(|a| !refused(a)).flat_map(of).collect();
            let gone: BTreeSet<String> = anims.iter().filter(|a| refused(a)).flat_map(of).filter(|l| !kept.contains(l)).collect();
            anims.retain(|a| !refused(a));
            if let Some(l) = e["layers"].as_array_mut() { l.retain(|l| !l["$id"].as_str().is_some_and(|i| gone.contains(i))); }
        }
        out
    }
}

/// each new animation of the fighter's put in the package, or why it is not
pub fn add(dir: &Path, swf_bytes: Vec<u8>, record: &Record, root: Option<&Root>, entities: &[(String, Value)], taken: &BTreeMap<String, String>) -> Result<Added> {
    let mut out = Added { swf: swf_bytes, fresh: vec![], written: vec![], not_written: vec![], made: BTreeSet::new(), refused: BTreeSet::new(), code: Default::default() };
    let Some((root, (_, entity))) = root.and_then(|r| Some((r, entities.iter().find(|(p, _)| *p == r.entity)?))) else { return Ok(out) };
    let ids: BTreeSet<&str> = root.timeline.1.values().map(String::as_str).collect();
    let all: Vec<&Value> = entity["animations"].as_array().into_iter().flatten().collect();
    let new: Vec<&Value> = all.iter().copied().filter(|a| a["$id"].as_str().is_some_and(|i| !ids.contains(i))).collect();
    if new.is_empty() { return Ok(out) }
    let find = |list: &str| -> HashMap<&str, &Value> { entity[list].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
    let (layers, keyframes) = (find("layers"), find("keyframes"));
    let mut line = line_of(&out.swf, root.timeline.0)?;
    let classes = native_frames::classes_of(dir)?;
    let model = like(&out.swf, record, root, &line, &classes);
    let main = class_of(&out.swf, root.timeline.0)?.unwrap_or_default();
    let mut taken: BTreeSet<String> = taken.keys().cloned().collect();
    let mut main_text = classes.get(&main).cloned();
    for a in new {
        let (name, id) = (a["name"].as_str().unwrap_or_default(), a["$id"].as_str().unwrap_or_default());
        let mut put = || -> Result<()> {
            let (model, same) = model.as_ref().map_err(|e| anyhow!("{e}"))?;
            if name.is_empty() || name.contains(['"', '\\']) { bail!("which a label can't be called") }
            if line.labels.values().any(|l| l == name) || all.iter().filter(|o| o["name"] == name).count() > 1 { bail!("whose name another label has") }
            let mine: Vec<&str> = a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if all.iter().any(|o| o["$id"] != id && o["layers"].as_array().into_iter().flatten().any(|l| l.as_str().is_some_and(|l| mine.contains(&l)))) { bail!("which shares a layer with another") }
            // (a layer of an imported animation is the package's clip, not a new one)
            if record.boxes.iter().map(|k| (&k.entity, &k.read.layer)).chain(record.images.layers.iter().map(|k| (&k.entity, &k.read.layer))).any(|(e, l)| *e == root.entity && mine.contains(&l.as_str())) { bail!("which has a layer of one taken out") }
            let frames = (native_frames::total_of(entity, a) as usize).div_ceil(model.step);
            if frames == 0 || frames > u16::MAX as usize { bail!("with {frames} frames") }
            // (its class is called after it, in the package its other clips' are in)
            let mut word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            if let Some(c) = word.get_mut(..1) { c.make_ascii_uppercase(); }
            let at = model.class.rfind('.').map_or("", |i| &model.class[..=i]);
            let class = (1..).map(|n| format!("{at}{word}_{n}")).map(|c| if c[at.len()..].starts_with(|c: char| c.is_ascii_digit()) { format!("{at}_{}", &c[at.len()..]) } else { c })
                .find(|c| !classes.contains_key(c) && !taken.contains(c)).unwrap_or_default();
            let (of, lost) = native_frames::class_for(dir, &root.entity, (name, id), frames as u32, model.step as u32, &classes, &model.class)?;
            let (source, whole) = native_frames::new_class(dir, &root.entity, (name, id), frames as u32, model.step as u32, classes.get(&of).map_or(BARE, String::as_str), if of.is_empty() { "Bare" } else { &of }, &class)?;
            let text = main_text.as_ref().ok_or_else(|| anyhow!("the fighter's own class did not read"))?;
            let (label, coded_alike) = native_frames::label_code(text, &main, &line.labels, &model.label, line.frames, name)?;
            let (coded, _) = as3c::into_package(&out.swf, &[source]).map_err(|e| anyhow!("its code does not compile: {e:#}"))?;
            let (coded, _) = as3c::into_package(&coded, &[label]).map_err(|e| anyhow!("its label's code does not compile: {e:#}"))?;
            let mut labels = BTreeMap::new();
            for l in mine.iter().filter_map(|l| layers.get(l)).filter(|l| l["type"] == "LABEL") {
                let mut start = 0;
                for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| keyframes.get(k.as_str()?)) {
                    if let Some(n) = k["name"].as_str().filter(|n| !n.is_empty()) { labels.entry((start / model.step) as u16).or_insert_with(|| n.to_string()); }
                    start += k["length"].as_u64().unwrap_or(1) as usize;
                }
            }
            let (swf, clip) = ssf2_converter::clip_write::add_label(&coded, root.timeline.0, &model.label, model.depth, name, frames as u16, &labels, &class)?;
            main_text = native_frames::class_texts(&swf)?.remove(&main);
            if let Some(m) = main_text.as_ref().and_then(|t| native_frames::frame_list(t).remove(&line.frames)) { out.code.1.insert(line.frames, m); }
            out.swf = swf;
            out.fresh.push(Fresh { entity: root.entity.clone(), anim: name.to_string(), clip, frames, step: model.step, space: model.space });
            taken.insert(class);
            line.labels.insert(line.frames, name.to_string());
            line.frames += 1;
            out.written.push(format!("{} {name}: a label and a clip of its own, {frames} frame(s). it plays when code sends the fighter to it, and starts as an attack only with an entry of that name in the fighter's attack data, which its attacks take their values from{}{}{}", root.entity, if *same { String::new() } else { format!(". it is placed as {} is, as the fighter's animations are not all laid out alike", model.label) }, if whole { "" } else { ". its clip starts without the setup the others' code does" }, if coded_alike { "" } else { ". its label runs the code most of the fighter's label frames do, as they do not all run the same" }));
            if !lost.is_empty() { out.not_written.push(format!("{} {name}: its code uses {}, which the class of its clip has not", root.entity, lost.join(", "))); }
            out.made.insert(id.to_string());
            Ok(())
        };
        if let Err(e) = put() { out.not_written.push(format!("{} {name}: a new animation, not put in the package: {e:#}", root.entity)); out.refused.insert(id.to_string()); }
    }
    out.code.0 = main;
    Ok(out)
}

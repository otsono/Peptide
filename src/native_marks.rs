//! what an animation of a project kept in SSF2's format holds beside its boxes, points and pictures: its
//! labels, and its frame scripts where the clip it shows has no code of its own. the import keeps
//! them (`keep`), and an export compares them with that: a label goes on the clip the animation shows,
//! and any other edit is said.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ssf2_converter::frame_map::Shown;
use ssf2_converter::swf::{self, Tag};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::native_split::Record;

/// where a project keeps its import's marks, within `source/`: by entity path, then animation `$id`
const MARKS: &str = "marks.json";
/// how they are kept: raised when what is kept changes, so a project kept another way is read again (`keep_late`)
const FORM: u64 = 2;

type Entity = BTreeMap<String, Marks>;

/// what one animation holds: each thing by the frame it starts on
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
struct Marks { frames: u64, labels: Vec<(u64, String)>, scripts: Vec<(u64, String)>,
    /// some of its code is in a layer of the package's own language
    #[serde(skip)]
    own: bool }

/// whether what starts where changed, but for what a new length does to it (each beside its animation's frames)
fn differ<T>(was: (&[(u64, T)], u64), now: (&[(u64, T)], u64), alike: impl Fn(&T, &T) -> bool) -> bool {
    let same = was.1 == now.1;
    let was: Vec<&(u64, T)> = was.0.iter().filter(|w| same || w.0 < now.1).collect();
    was.len() != now.0.len() || was.iter().zip(now.0).any(|(a, b)| !alike(&a.1, &b.1) || (same && a.0 != b.0))
}

/// every animation of an entity, by its `$id`
fn marks_of(e: &Value) -> Entity {
    let by = |list: &str| -> HashMap<&str, &Value> { e[list].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
    let (layers, keyframes) = (by("layers"), by("keyframes"));
    e["animations"].as_array().into_iter().flatten().filter_map(|a| {
        let mut m = Marks::default();
        for id in a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let Some(l) = layers.get(id) else { continue };
            let mut at = 0;
            for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| keyframes.get(k.as_str()?)) {
                let text = |key: &str| k[key].as_str().filter(|t| !t.trim().is_empty()).map(String::from);
                match l["type"].as_str() {
                    Some("LABEL") => m.labels.extend(text("name").map(|n| (at, n))),
                    Some("FRAME_SCRIPT") => if let Some(code) = text("code") { m.scripts.push((at, code)); m.own |= l["language"] == crate::native_frames::LANGUAGE; },
                    _ => {}
                }
                at += k["length"].as_u64().unwrap_or(1);
            }
            m.frames = m.frames.max(at);
        }
        m.labels.sort();
        Some((a["$id"].as_str()?.to_string(), m))
    }).collect()
}

/// the marks a project is imported with. the scripts of an animation in `shown` are its clip's own code, compared with that
pub fn keep(dir: &Path, entities: &[(String, Value)], shown: &[Shown]) -> Result<()> {
    let mut all: BTreeMap<&str, Entity> = entities.iter().map(|(p, e)| (p.as_str(), marks_of(e))).collect();
    for s in shown {
        if let Some(m) = all.get_mut(&*s.entity.to_string_lossy()).and_then(|e| e.get_mut(&s.id)) { m.scripts.clear(); }
    }
    std::fs::write(dir.join("source").join(MARKS), json!({ "form": FORM, "entities": all }).to_string())?;
    Ok(())
}

fn read(dir: &Path) -> Value { std::fs::read_to_string(dir.join("source").join(MARKS)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }

/// whether the project has the marks of its import, as they are kept now
pub fn kept(dir: &Path) -> bool { read(dir)["form"] == FORM }

/// the marks of a project imported before they were kept: read off it as it is now, beside `fresh`, the same package
/// imported again. `now` is its entities by the path each was imported at, `rate` its frames to one of the fresh one's, and
/// `long` how many of its frames a layer had as it was imported
pub fn keep_late(dir: &Path, fresh: &Path, now: &[(String, &Value)], rate: u64, long: &HashMap<(&str, &str), u64>) -> Result<()> {
    let made: BTreeMap<String, Entity> = serde_json::from_value(read(fresh)["entities"].clone())?;
    // (kept once already, with its points)
    let had: BTreeMap<String, Entity> = serde_json::from_value(read(dir)).unwrap_or_default();
    let mut all: BTreeMap<String, Entity> = BTreeMap::new();
    for (path, e) in now {
        if let Some(h) = had.get(path) { all.insert(path.clone(), h.clone()); continue }
        let Some(of) = made.get(path) else { continue };
        let names: HashMap<&str, &str> = e["animations"].as_array().into_iter().flatten().filter_map(|a| Some((a["$id"].as_str()?, a["name"].as_str()?))).collect();
        let first: HashMap<String, String> = crate::native_project::animations_first(fresh, path);
        let was_long: HashMap<&str, u64> = e["animations"].as_array().into_iter().flatten().filter_map(|a| Some((a["$id"].as_str()?,
            a["layers"].as_array()?.iter().filter_map(|l| long.get(&(path.as_str(), l.as_str()?)).copied()).max()?))).collect();
        let marks = marks_of(e).into_iter().filter_map(|(id, m)| {
            let f = of.get(&id)?;
            let own = |l: &str| names.get(id.as_str()) == Some(&l) || first.get(&id).is_some_and(|n| n == l);
            let theirs: Vec<(u64, String)> = f.labels.iter().map(|(at, l)| (at * rate, l.clone())).collect();
            // (laid out another way as it was imported)
            let other = was_long.get(id.as_str()).copied().unwrap_or(m.frames) != f.frames * rate;
            let mut labels: Vec<(u64, String)> = Vec::new();
            for l in &m.labels {
                // (each animation was given its own name as a label. one of the package's can be on another frame of an
                // animation laid out another way. any other is an edit, on a label of the package's or on none)
                if theirs.contains(l) || (l.0 == 0 && own(&l.1)) || (other && theirs.iter().any(|t| t.1 == l.1)) { labels.push(l.clone()); }
                else { labels.extend(theirs.iter().find(|t| t.0 == l.0).cloned()); }
            }
            // (one of the package's that is on none of them was taken off)
            if !other && !m.labels.is_empty() { labels.extend(theirs.iter().filter(|t| t.0 > 0 && !labels.iter().any(|l| l.0 == t.0 || l.1 == t.1)).cloned().collect::<Vec<_>>()); }
            Some((id, Marks { frames: m.frames, labels, scripts: if m.own { f.scripts.iter().map(|(at, c)| (at * rate, c.clone())).collect() } else { m.scripts }, own: false }))
        }).collect();
        all.insert(path.clone(), marks);
    }
    std::fs::write(dir.join("source").join(MARKS), json!({ "form": FORM, "entities": all }).to_string())?;
    Ok(())
}

/// the package's clips, and the ones each class is linked to
#[derive(Default)]
struct Clips { all: BTreeSet<u16>, of: HashMap<String, Vec<u16>> }

fn clips_of(swf_bytes: &[u8]) -> Result<Clips> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let mut out = Clips::default();
    for t in &swf::parse_swf(&buf)?.tags {
        match t {
            Tag::DefineSprite(s) => { out.all.insert(s.id); }
            Tag::SymbolClass(links) => for l in links { out.of.entry(l.class_name.to_string_lossy(swf::SwfStr::encoding_for_version(buf.header.version())).replace("::", ".")).or_default().push(l.id); },
            _ => {}
        }
    }
    Ok(out)
}

/// the clip, and its frame (from 0), each package frame of an animation shows, and the editor's frames to one
fn shows(record: &Record, clips: &Clips, shown: Option<&Shown>, path: &str, a: &Value) -> (u64, Vec<Option<(u16, u16)>>) {
    let mine: BTreeSet<&str> = a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    // (as its boxes were read, or else its pictures: one inside a clip the animation places is on that clip's frame)
    let (mut step, mut read): (u64, Vec<Option<(u16, u16)>>) = (1, Vec::new());
    if let Some(k) = record.boxes.iter().find(|k| k.entity == path && mine.contains(k.read.layer.as_str()) && !k.read.frames.is_empty()) {
        (step, read) = (k.step.max(1), k.read.frames.iter().map(|f| Some((k.read.clip, f.frame))).collect());
    } else {
        for k in record.images.layers.iter().filter(|k| k.entity == path && mine.contains(k.read.layer.as_str())) {
            let r = &k.read;
            step = k.step.max(1) as u64;
            if read.len() < r.frames.len() { read.resize(r.frames.len(), None); }
            for (i, f) in r.frames.iter().enumerate().filter(|(i, _)| !r.nest.get(*i).is_some_and(Option::is_some)) {
                read[i] = read[i].or_else(|| r.stack.get(i).copied().flatten().map(|s| (s.clip, s.frame))).or_else(|| f.map(|s| (s.clip, s.frame)));
            }
        }
    }
    let Some(s) = shown else { return (step, read.into_iter().map(|r| r.filter(|(c, _)| clips.all.contains(c))).collect()) };
    let ids = clips.of.get(&s.class).map(Vec::as_slice).unwrap_or_default();
    (s.step.max(1) as u64, s.frames.iter().enumerate().map(|(i, f)| {
        let clip = match read.get(i).copied().flatten() {
            Some((c, _)) if ids.contains(&c) => c,
            // (a copy made for it, linked to the class its clip is)
            Some((c, _)) if ids.len() > 1 && !clips.all.contains(&c) => return None,
            _ => *ids.first()?,
        };
        Some((clip, u16::try_from(f.checked_sub(1)?).ok()?))
    }).collect())
}

/// what is changed of one clip's labels: the ones off it, the ones put on a frame and who puts them, and
/// each animation changing them (with its entity, and its name alone)
#[derive(Default)]
struct Edited { gone: BTreeSet<(u16, String)>, new: BTreeMap<u16, (String, String)>, by: BTreeMap<String, String> }

pub struct Put { pub swf: Vec<u8>, pub written: Vec<String>, pub not_written: Vec<String> }

/// what is said of an animation left alone whose clip another's edits change
pub fn beside(left: &str, edited: &[&str]) -> String { format!("{left}: left as it was, but it shows the clip {} shows, so it changes with it", edited.join(", ")) }

/// the package with the labels edited on the animations the import made, and what else is edited on them that it has no
/// place for. `record` is as the clips were fitted, and `at` where an imported entity's file is now
pub fn into(dir: &Path, swf_bytes: Vec<u8>, entities: &[(String, Value)], record: &Record, at: impl Fn(&str) -> String) -> Result<Put> {
    let mut out = Put { swf: swf_bytes, written: Vec::new(), not_written: Vec::new() };
    let was: BTreeMap<String, Entity> = serde_json::from_value::<BTreeMap<String, Entity>>(read(dir)["entities"].clone()).unwrap_or_default()
        .into_iter().map(|(p, m)| (at(&p), m)).collect();
    let clips = clips_of(&out.swf)?;
    let shown_of = |path: &str, id: &str, name: &str| record.shown.iter().find(|s| s.entity == Path::new(path) && if s.id.is_empty() { s.anim == name } else { s.id == id });
    let mut edited: BTreeMap<u16, Edited> = BTreeMap::new();
    for (path, e) in entities {
        let before = was.get(path);
        let now_all = marks_of(e);
        for a in e["animations"].as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (a["$id"].as_str(), a["name"].as_str()) else { continue };
            let Some(now) = now_all.get(id) else { continue };
            let (who, shown) = (format!("{path} {name}"), shown_of(path, id, name));
            let no_code = || format!("{who}: its frame scripts are not written, as the clip it shows has no code of its own");
            let Some(had) = before.and_then(|b| b.get(id)) else { continue };
            if shown.is_none() && differ((&had.scripts[..], had.frames), (&now.scripts[..], now.frames), |a, b| crate::native_frames::same(a, b)) { out.not_written.push(no_code()); }
            let gone: Vec<&(u64, String)> = had.labels.iter().filter(|l| l.0 < now.frames && !now.labels.contains(l)).collect();
            let new: Vec<&(u64, String)> = now.labels.iter().filter(|l| !had.labels.contains(l)).collect();
            if gone.is_empty() && new.is_empty() { continue }
            let (step, on) = shows(record, &clips, shown, path, a);
            let place = |start: u64| on.get((start / step) as usize).copied().flatten();
            let mut lost: BTreeSet<&str> = BTreeSet::new();
            for l in gone {
                let Some((clip, frame)) = place(l.0) else { lost.insert(&l.1); continue };
                let c = edited.entry(clip).or_default();
                c.gone.insert((frame, l.1.clone()));
                c.by.insert(who.clone(), name.to_string());
            }
            for l in new {
                let Some((clip, frame)) = place(l.0) else { lost.insert(&l.1); continue };
                let c = edited.entry(clip).or_default();
                c.by.insert(who.clone(), name.to_string());
                // (two animations of one clip: a frame has one label, and a label one frame)
                let other = c.new.iter().find(|(f, (n, by))| *by != who && (**f == frame) != (*n == l.1)).map(|(_, (n, by))| format!("{who}: its label {} is not written: {by} puts {n} on the clip both show", l.1));
                match other { Some(said) => out.not_written.push(said), None => { c.new.insert(frame, (l.1.clone(), who.clone())); } }
            }
            for l in lost { out.not_written.push(format!("{who}: its label {l} is not written, as the package has no clip frame for it")); }
        }
    }
    if edited.is_empty() { return Ok(out) }
    for (clip, c) in &mut edited {
        let gone: Vec<(u16, String)> = c.gone.iter().cloned().collect();
        let new: BTreeMap<u16, String> = c.new.iter().map(|(f, (n, _))| (*f, n.clone())).collect();
        let (swf, said, not) = ssf2_converter::clip_write::put_labels(&out.swf, *clip, &gone, &new)?;
        out.swf = swf;
        let who = c.by.keys().cloned().collect::<Vec<_>>().join(", ");
        out.written.extend(said.iter().map(|s| format!("{who}: {s}")));
        out.not_written.extend(not.iter().filter_map(|(f, why)| c.new.get(f).map(|(n, by)| format!("{by}: its label {n} is not written: {why}"))));
        for (f, _) in &not { c.new.remove(f); }
    }
    // (and an animation whose own labels were left alone, on a frame another's changed)
    for (path, e) in entities {
        for a in e["animations"].as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (a["$id"].as_str(), a["name"].as_str()) else { continue };
            let who = format!("{path} {name}");
            let (_, on) = shows(record, &clips, shown_of(path, id, name), path, a);
            for (clip, c) in edited.iter().filter(|(_, c)| !c.by.contains_key(&who)) {
                if on.iter().flatten().any(|(at, f)| at == clip && (c.new.contains_key(f) || c.gone.iter().any(|g| g.0 == *f))) {
                    out.not_written.push(beside(&who, &c.by.values().map(String::as_str).collect::<Vec<_>>()));
                }
            }
        }
    }
    Ok(out)
}

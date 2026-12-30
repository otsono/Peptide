//! the frame code of a project native to SSF2: each animation's frame scripts are the frame code of
//! the package clip it shows (`ssf2_converter::frame_map`), in the package's own ActionScript.
//! importing puts that code on the animations' frames; publishing puts what changed there back
//! into the clips, as source the package's code is compiled with (`as3c`).

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use ssf2_converter::frame_map::Shown;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// the language a frame script layer of such a project is written in (the layer's `language`)
pub const LANGUAGE: &str = "as3";

/// the classes of a project's package, read once per package file as it stands
pub(crate) fn classes_of(dir: &Path) -> Result<std::sync::Arc<HashMap<String, String>>> {
    use std::sync::{Arc, Mutex};
    type Cache = HashMap<PathBuf, (Option<std::time::SystemTime>, Arc<HashMap<String, String>>)>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let source = crate::native_project::source_of(dir)?;
    let when = std::fs::metadata(&source).and_then(|m| m.modified()).ok();
    if let Some((w, c)) = CACHE.lock().ok().and_then(|c| c.as_ref().and_then(|m| m.get(&source).cloned())) { if w == when { return Ok(c); } }
    let raw = std::fs::read(&source)?;
    let made = Arc::new(class_texts(&ssf2_converter::ssf::decompress(&raw).unwrap_or(raw))?);
    if let Ok(mut c) = CACHE.lock() { c.get_or_insert_with(HashMap::new).insert(source, (when, made.clone())); }
    Ok(made)
}

/// every class of the package, as source, by its full name (`pkg.Name`)
pub fn class_texts(swf_bytes: &[u8]) -> Result<HashMap<String, String>> {
    let swf = ssf2_converter::swf_parser::parse(swf_bytes)?;
    let mut out = HashMap::new();
    for block in &swf.abc_blocks {
        let Ok(found) = ssf2_converter::as3_source::classes(block) else { continue };
        for c in found { out.insert(c.name.replace("::", "."), c.text); }
    }
    Ok(out)
}

/// a class's frame code: its frames (0-based) and the method each runs, as its constructor sets them
pub fn frame_list(text: &str) -> BTreeMap<u32, String> {
    let Some(at) = text.find("addFrameScript(") else { return BTreeMap::new() };
    let args = &text[at + "addFrameScript(".len()..];
    let args = &args[..args.find(')').unwrap_or(args.len())];
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    parts.chunks(2).filter_map(|p| Some((p.first()?.parse().ok()?, p.get(1)?.to_string()))).collect()
}

/// where a method's text is: the start of its `function` line and the end past its closing brace,
/// and the body between the braces
pub fn method_span(text: &str, name: &str) -> Option<(usize, usize, std::ops::Range<usize>)> {
    let needle = format!("function {name}(");
    let at = text.find(&needle)?;
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let open = at + text[at..].find('{')?;
    let (mut depth, mut i, b) = (0i32, open, text.as_bytes());
    let mut quote: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        match quote {
            Some(q) => { if c == b'\\' { i += 1; } else if c == q { quote = None; } }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'/' if b.get(i + 1) == Some(&b'/') => { while i < b.len() && b[i] != b'\n' { i += 1; } }
                b'{' => depth += 1,
                b'}' => { depth -= 1; if depth == 0 { let end = text[i..].find('\n').map_or(text.len(), |n| i + n + 1); return Some((line, end, open + 1..i)); } }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// a method's body, as written, its indent taken off
pub fn method_body(text: &str, name: &str) -> Option<String> {
    let (_, _, body) = method_span(text, name)?;
    let lines: Vec<&str> = text[body].lines().collect();
    let lines: Vec<&str> = lines.iter().copied().skip_while(|l| l.trim().is_empty()).collect::<Vec<_>>().into_iter().rev().skip_while(|l| l.trim().is_empty()).collect::<Vec<_>>().into_iter().rev().collect();
    let indent = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    Some(lines.iter().map(|l| if l.len() >= indent { &l[indent..] } else { l.trim_start() }).collect::<Vec<_>>().join("\n"))
}

pub(crate) fn rel_of(entity: &Path) -> Option<PathBuf> {
    // (windows paths mix the two slashes)
    let s = entity.to_string_lossy().replace('\\', "/");
    Some(PathBuf::from(&s[s.rfind("library/entities/")?..]))
}

fn uuid(s: &str) -> String { ssf2_converter::uuid_gen::det_uuid(s) }

/// an animation's frame count, as its layers' keyframes add up
pub(crate) fn total_of(json: &Value, anim: &Value) -> u64 {
    let lens: HashMap<&str, u64> = json["keyframes"].as_array().into_iter().flatten().filter_map(|k| Some((k["$id"].as_str()?, k["length"].as_u64().unwrap_or(1)))).collect();
    let layers: HashMap<&str, &Value> = json["layers"].as_array().into_iter().flatten().filter_map(|l| Some((l["$id"].as_str()?, l))).collect();
    anim["layers"].as_array().into_iter().flatten().filter_map(|id| layers.get(id.as_str()?))
        .map(|l| l["keyframes"].as_array().into_iter().flatten().filter_map(|k| lens.get(k.as_str()?)).sum::<u64>()).max().unwrap_or(0)
}

/// a project native to SSF2 plays as its package does: one frame of the editor to each of the
/// package's (it plays 30 a second). the conversion lays its entities out at Fraymakers' 60 a second,
/// `ratio` editor frames to a package frame, so this puts each keyframe where its frame starts in
/// the package and the record of which clip frame each animation frame shows (`shown`) to match. a
/// keyframe that starts inside a package frame goes when it holds nothing; one that holds something
/// keeps a frame of its own, taken from a neighbour where there is one to spare.
pub fn at_package_rate(dir: &Path, shown: &mut [Shown], ratio: u64) -> Result<()> {
    if ratio <= 1 { return Ok(()) }
    for s in shown.iter_mut() { s.step = (s.step as u64 / ratio).max(1) as u32; }
    let mut files = Vec::new();
    crate::trail_view::walk(&dir.join("library/entities"), "entity", &mut files);
    for path in files {
        let mut json: Value = serde_json::from_str(&std::fs::read_to_string(&path)?).with_context(|| format!("reading {}", path.display()))?;
        if let Some((lengths, layers)) = package_rate(&json, ratio) {
            for k in json["keyframes"].as_array_mut().into_iter().flatten() {
                if let Some(n) = k["$id"].as_str().and_then(|id| lengths.get(id)) { k["length"] = json!(n); }
            }
            for l in json["layers"].as_array_mut().into_iter().flatten() {
                if let Some(ids) = l["$id"].as_str().and_then(|id| layers.get(id)) { l["keyframes"] = json!(ids); }
            }
            let shown: BTreeSet<&String> = layers.values().flatten().collect();
            let unshown: BTreeSet<String> = lengths.keys().filter(|k| !shown.contains(k)).cloned().collect();
            if let Some(a) = json["keyframes"].as_array_mut() { a.retain(|k| !k["$id"].as_str().is_some_and(|id| unshown.contains(id))); }
            std::fs::write(&path, serde_json::to_string_pretty(&json)?)?;
        }
    }
    Ok(())
}

/// an entity's keyframes at the package's rate: each keyframe's length, and each layer's keyframes
type AtRate = (HashMap<String, u64>, HashMap<String, Vec<String>>);

fn package_rate(json: &Value, ratio: u64) -> Option<AtRate> {
    let kfs: HashMap<&str, &Value> = json["keyframes"].as_array()?.iter().filter_map(|k| Some((k["$id"].as_str()?, k))).collect();
    let holds = |k: &Value| k["symbol"].as_str().is_some() || k["code"].as_str().is_some_and(|c| !c.trim().is_empty()) || k["name"].as_str().is_some_and(|n| !n.is_empty());
    let mut lengths: HashMap<String, u64> = kfs.keys().map(|k| (k.to_string(), kfs[k]["length"].as_u64().unwrap_or(1))).collect();
    let mut layers: HashMap<String, Vec<String>> = HashMap::new();
    for l in json["layers"].as_array()? {
        let Some(lid) = l["$id"].as_str() else { continue };
        let ids: Vec<&str> = l["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).filter(|k| kfs.contains_key(k)).collect();
        // (where each starts and ends in the package's frames)
        let mut at = 0u64;
        let mut runs: Vec<(&str, u64, u64)> = Vec::new();
        for id in &ids {
            let n = kfs[id]["length"].as_u64().unwrap_or(1).max(1);
            runs.push((id, at.div_ceil(ratio), (at + n).div_ceil(ratio)));
            at += n;
        }
        // (one with no frame left goes when it holds nothing, else takes one)
        let mut out: Vec<(&str, u64, u64)> = Vec::new();
        for &(id, from, to) in &runs {
            let one = match out.last_mut() {
                _ if to > from => Some((from, to)),
                _ if !holds(kfs[id]) => None,
                Some(last) if last.2 - last.1 > 1 => { last.2 -= 1; Some((last.2, last.2 + 1)) }
                _ => Some((from, from + 1)),
            };
            if let Some((from, to)) = one { out.push((id, from, to)); }
        }
        // (a keyframe pushed along by one before it keeps its order: each starts where the last ends)
        let mut end = 0u64;
        for (id, from, to) in &out {
            let n = (to.max(&end) - from.max(&end)).max(1);
            lengths.insert(id.to_string(), n);
            end = from.max(&end) + n;
        }
        layers.insert(lid.to_string(), out.iter().map(|(id, _, _)| id.to_string()).collect());
    }
    Some((lengths, layers))
}

/// the project's entities with each recorded animation's frame scripts made the clip's own frame
/// code, and the record kept in the project (as `frameScripts` in its tag)
pub fn put(dir: &Path, shown: &[Shown], swf_bytes: &[u8]) -> Result<Vec<Shown>> {
    let classes = class_texts(swf_bytes)?;
    let mut kept = Vec::new();
    let mut by_entity: BTreeMap<PathBuf, Vec<&Shown>> = BTreeMap::new();
    for s in shown { if let Some(rel) = rel_of(&s.entity) { by_entity.entry(rel).or_default().push(s); } }
    for (rel, list) in by_entity {
        let path = crate::places::at(dir, &rel);
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let mut json: Value = serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        for s in list {
            let Some(class) = classes.get(&s.class) else { continue };
            let Some(ai) = json["animations"].as_array().and_then(|a| a.iter().position(|x| x["name"] == s.anim.as_str())) else { continue };
            let total = total_of(&json, &json["animations"][ai]).max(1);
            let scripts = frame_list(class);
            // (what the conversion put on its frames goes: the clip's own code takes its place)
            let gone: BTreeSet<String> = json["animations"][ai]["layers"].as_array().into_iter().flatten().filter_map(|id| id.as_str())
                .filter(|id| json["layers"].as_array().into_iter().flatten().any(|l| l["$id"] == *id && l["type"] == "FRAME_SCRIPT")).map(String::from).collect();
            let gone_kfs: BTreeSet<String> = json["layers"].as_array().into_iter().flatten().filter(|l| gone.contains(l["$id"].as_str().unwrap_or("")))
                .flat_map(|l| l["keyframes"].as_array().cloned().unwrap_or_default()).filter_map(|k| k.as_str().map(String::from)).collect();
            let place = json["animations"][ai]["layers"].as_array().and_then(|a| a.iter().position(|id| gone.contains(id.as_str().unwrap_or("")))).unwrap_or(0);
            if let Some(a) = json["layers"].as_array_mut() { a.retain(|l| !gone.contains(l["$id"].as_str().unwrap_or(""))); }
            if let Some(a) = json["keyframes"].as_array_mut() { a.retain(|k| !gone_kfs.contains(k["$id"].as_str().unwrap_or(""))); }
            if let Some(a) = json["animations"][ai]["layers"].as_array_mut() { a.retain(|id| !gone.contains(id.as_str().unwrap_or(""))); }
            let tag = format!("ssf2frames:{}:{}", rel.display(), s.anim);
            let mut at: Vec<(u64, String)> = Vec::new();
            for (k, f) in s.frames.iter().enumerate() {
                let Some(method) = f.checked_sub(1).and_then(|i| scripts.get(&i)) else { continue };
                let start = k as u64 * s.step as u64;
                if start >= total { break }
                at.push((start, method_body(class, method).unwrap_or_default()));
            }
            let (mut ids, mut kfs, mut cursor) = (Vec::new(), Vec::new(), 0u64);
            for (start, code) in at {
                if start > cursor { let g = uuid(&format!("{tag}:gap{cursor}")); kfs.push(json!({ "$id": g, "type": "FRAME_SCRIPT", "length": start - cursor, "code": "", "pluginMetadata": {} })); ids.push(g); }
                let k = uuid(&format!("{tag}:{start}"));
                kfs.push(json!({ "$id": k, "type": "FRAME_SCRIPT", "length": 1, "code": code, "pluginMetadata": {} }));
                ids.push(k);
                cursor = start + 1;
            }
            if cursor < total { let t = uuid(&format!("{tag}:tail")); kfs.push(json!({ "$id": t, "type": "FRAME_SCRIPT", "length": total - cursor, "code": "", "pluginMetadata": {} })); ids.push(t); }
            let layer = uuid(&format!("{tag}:layer"));
            if let Some(a) = json["keyframes"].as_array_mut() { a.extend(kfs); }
            if let Some(a) = json["layers"].as_array_mut() {
                a.push(json!({ "$id": layer, "name": "Scripts", "type": "FRAME_SCRIPT", "keyframes": ids, "hidden": false, "locked": false, "language": LANGUAGE, "pluginMetadata": {} }));
            }
            if let Some(a) = json["animations"][ai]["layers"].as_array_mut() { a.insert(place.min(a.len()), json!(layer)); }
            kept.push(Shown { entity: rel.clone(), id: json["animations"][ai]["$id"].as_str().unwrap_or_default().to_string(), ..s.clone() });
        }
        std::fs::write(&path, serde_json::to_string_pretty(&json)?)?;
    }
    Ok(kept)
}

/// an entity read once, with its animations, layers and keyframes found by id
struct Read { json: Value, anims: HashMap<String, usize>, anim_ids: HashMap<String, usize>, layers: HashMap<String, usize>, kfs: HashMap<String, usize> }

impl Read {
    fn of(path: &Path) -> Result<Read> {
        let json: Value = serde_json::from_str(&std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?)?;
        let index = |key: &str, field: &str| -> HashMap<String, usize> {
            json[key].as_array().into_iter().flatten().enumerate().filter_map(|(i, x)| Some((x[field].as_str()?.to_string(), i))).collect()
        };
        let (anims, anim_ids, layers, kfs) = (index("animations", "name"), index("animations", "$id"), index("layers", "$id"), index("keyframes", "$id"));
        Ok(Read { json, anims, anim_ids, layers, kfs })
    }
    fn layer(&self, id: &str) -> Option<&Value> { self.layers.get(id).map(|&i| &self.json["layers"][i]) }
    fn keyframe(&self, id: &str) -> Option<&Value> { self.kfs.get(id).map(|&i| &self.json["keyframes"][i]) }
}

/// the frame code on a recorded animation now: the code on each clip frame (1-based) it shows, empty
/// where there is none; `covered` takes the clip frames the animation is long enough to show, and
/// `past` the frames with code that show no frame of the clip
fn on_frames(dir: &Path, s: &Shown, parsed: &mut HashMap<PathBuf, Read>, out: &mut BTreeMap<u32, Vec<String>>, covered: &mut BTreeSet<u32>, past: &mut Vec<String>) -> Result<()> {
    // (an entity taken out of the project changes nothing of the package's)
    if !parsed.contains_key(&s.entity) && !crate::places::at(dir, &s.entity).is_file() { return Ok(()) }
    // (each entity is read once: a fighter's is large, and every animation in it is asked about)
    if !parsed.contains_key(&s.entity) { parsed.insert(s.entity.clone(), Read::of(&crate::places::at(dir, &s.entity))?); }
    let e = &parsed[&s.entity];
    let Some(anim) = (if s.id.is_empty() { e.anims.get(&s.anim) } else { e.anim_ids.get(&s.id) }).map(|&i| &e.json["animations"][i]) else { return Ok(()) };
    let layers: Vec<&Value> = anim["layers"].as_array().into_iter().flatten().filter_map(|id| e.layer(id.as_str()?)).collect();
    let keyframes = |l: &Value| -> Vec<&Value> { l["keyframes"].as_array().into_iter().flatten().filter_map(|k| e.keyframe(k.as_str()?)).collect() };
    let total = layers.iter().map(|l| keyframes(l).iter().map(|k| k["length"].as_u64().unwrap_or(1)).sum::<u64>()).max().unwrap_or(0);
    let mut here: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for l in layers.iter().filter(|l| l["type"] == "FRAME_SCRIPT") {
        let mut start = 0u64;
        for k in keyframes(l) {
            let code = k["code"].as_str().unwrap_or("").trim();
            let i = (start / s.step.max(1) as u64) as usize;
            if !code.is_empty() {
                if i < s.frames.len() { here.entry(i).or_default().push(code.to_string()); }
                else { past.push(format!("{} {} frame {}: its script is past the end of the package's clip", s.entity.display(), anim["name"].as_str().unwrap_or(&s.anim), start + 1)); }
            }
            start += k["length"].as_u64().unwrap_or(1);
        }
    }
    for (k, f) in s.frames.iter().enumerate().filter(|(k, _)| (*k as u64) * (s.step as u64) < total) {
        covered.insert(*f);
        out.entry(*f).or_default().push(here.get(&k).map(|c| c.join("\n")).unwrap_or_default());
    }
    Ok(())
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    let n = |s: &str| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    n(a) == n(b)
}

/// what a clip's class says about its length, for `clip_length`
pub fn clip_code(dir: &Path, class: &str) -> Option<ssf2_converter::clip_length::Code> {
    let classes = classes_of(dir).ok()?;
    let text = classes.get(class)?;
    let unread = |code: &str| ssf2_converter::as3_source::UNREAD.iter().any(|m| code.contains(m));
    let short = class.rsplit('.').next().unwrap_or(class);
    Some(ssf2_converter::clip_length::Code {
        jumps: ssf2_converter::re!(r"\bgotoAnd(?:Play|Stop)\((\d+)\s*[,)]").captures_iter(text).filter_map(|c| c[1].parse().ok()).collect(),
        read: !method_span(text, short).is_some_and(|(_, _, body)| unread(&text[body])),
    })
}

/// the code each clip frame (1-based) of the one clip `shown` shows was given, where that is not the package's
pub fn edited(dir: &Path, shown: &[Shown]) -> Result<BTreeMap<u32, String>> {
    let (now, classes) = (frame_code(dir, shown)?.0, classes_of(dir)?);
    Ok(now.iter().filter_map(|(name, code)| Some((classes.get(name)?, code))).flat_map(|(text, code)| {
        let had = frame_list(text);
        code.code.iter().filter_map(move |(f, codes)| {
            let orig = f.checked_sub(1).and_then(|i| had.get(&i)).and_then(|m| method_body(text, m)).unwrap_or_default();
            codes.iter().find(|c| !same(c, &orig)).map(|c| (*f, c.clone()))
        })
    }).collect())
}

/// the names code uses as its own: not a member of something else, a word in a string or a comment, a key, or one it declares
fn names_used(code: &str) -> BTreeSet<String> {
    let code = ssf2_converter::re!(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|//[^\n]*|(?s:/\*.*?\*/)"#).replace_all(code, "\"\"");
    let own: BTreeSet<&str> = ssf2_converter::re!(r"\bvar ([\w$]+)").captures_iter(&code).filter_map(|c| Some(c.get(1)?.as_str())).collect();
    ssf2_converter::re!(r"(\bthis\.|\.\s*)?([A-Za-z_$][\w$]*)(\s*:)?").captures_iter(&code)
        .filter(|c| c.get(1).is_none_or(|m| m.as_str() == "this.") && c.get(3).is_none() && (c.get(1).is_some() || !own.contains(&c[2]))).map(|c| c[2].to_string()).collect()
}

/// the fields and methods a class states, less its constructor and what its frames run
fn members(text: &str, class: &str) -> BTreeSet<String> {
    let short = class.rsplit('.').next().unwrap_or(class);
    let ran: BTreeSet<String> = frame_list(text).into_values().map(|m| m.trim_start_matches("this.").to_string()).collect();
    ssf2_converter::re!(r"(?m)^\t\t(?:[a-z]+ )*(?:var|const|function(?: [gs]et)?) ([\w$]+)").captures_iter(text).map(|c| c[1].to_string()).filter(|m| m != short && !ran.contains(m)).collect()
}

/// the clip's class a new animation's frame scripts were written for: the one with the most of what they use, `model` where
/// it has as much as any. and what they use that others have and it has not
pub fn class_for(dir: &Path, entity: &str, anim: (&str, &str), frames: u32, step: u32, classes: &HashMap<String, String>, model: &str) -> Result<(String, Vec<String>)> {
    let has = used_of(dir, entity, anim, frames, step, classes)?;
    let package = |c: &str| c.rfind('.').map(|i| c[..i].to_string());
    let best = has.iter().max_by_key(|(c, m)| (m.len(), **c == model, package(c) == package(model), std::cmp::Reverse(**c))).filter(|(_, m)| !m.is_empty()).map_or(model, |(c, _)| c);
    Ok((best.to_string(), lacking(&has, best)))
}

/// what the animation's frame scripts use that others of the package's clip classes have and `class` has not
pub fn lost_in(dir: &Path, entity: &str, anim: (&str, &str), frames: u32, step: u32, classes: &HashMap<String, String>, class: &str) -> Result<Vec<String>> {
    Ok(lacking(&used_of(dir, entity, anim, frames, step, classes)?, class))
}

fn lacking(has: &BTreeMap<&str, BTreeSet<String>>, class: &str) -> Vec<String> {
    let mine = has.get(class).cloned().unwrap_or_default();
    has.values().flatten().collect::<BTreeSet<_>>().into_iter().filter(|m| !mine.contains(*m)).cloned().collect()
}

/// of what the animation's frame scripts use, what each of the package's clip classes has
fn used_of<'a>(dir: &Path, entity: &str, anim: (&str, &str), frames: u32, step: u32, classes: &'a HashMap<String, String>) -> Result<BTreeMap<&'a str, BTreeSet<String>>> {
    let shown = Shown { entity: entity.into(), anim: anim.0.into(), id: anim.1.into(), class: "New".into(), frames: (1..=frames).collect(), step };
    let code = frame_code(dir, &[shown])?.0.remove("New").unwrap_or_default().code;
    let used: BTreeSet<String> = code.values().flatten().flat_map(|c| names_used(c)).collect();
    Ok(classes.iter().filter(|(c, t)| t.contains("addFrameScript(") && method_span(t, c.rsplit('.').next().unwrap_or(c)).is_some())
        .map(|(c, t)| (c.as_str(), members(t, c).intersection(&used).cloned().collect())).collect())
}

/// a class for an animation the import did not make, playing its frame scripts over `frames` clip frames:
/// `text`, the class `of` another of the fighter's clips, under the name `name`, with its fields and, of its
/// methods, the ones its constructor uses. and whether that class's own setup is in it
pub fn new_class(dir: &Path, entity: &str, anim: (&str, &str), frames: u32, step: u32, text: &str, of: &str, name: &str) -> Result<(as3c::Source, bool)> {
    let shown = Shown { entity: entity.into(), anim: anim.0.into(), id: anim.1.into(), class: name.into(), frames: (1..=frames).collect(), step };
    let code = frame_code(dir, &[shown])?.0.remove(name).unwrap_or_default().code;
    let methods: Vec<(u32, String)> = code.into_iter().map(|(f, c)| (f, c.concat())).filter(|(_, c)| !c.trim().is_empty()).collect();
    let mut text = crate::native_split::renamed(text, of, name);
    let unread = |code: &str| ssf2_converter::as3_source::UNREAD.iter().any(|m| code.contains(m));
    let short = name.rsplit('.').next().unwrap_or(name);
    let ran: BTreeSet<String> = frame_list(&text).into_values().map(|m| m.trim_start_matches("this.").to_string()).collect();
    // (one with no place of its own, as a getter's, is one that can't be copied)
    let own: Vec<(String, Option<(usize, usize)>)> = ssf2_converter::re!(r"\bfunction (?:[gs]et )?([\w$]+)\(").captures_iter(&text).map(|c| c[1].to_string()).filter(|m| m != short && !ran.contains(m))
        .map(|m| { let at = method_span(&text, &m).map(|(s, e, _)| (s, e)); (m, at) }).collect();
    let says = |code: &str, name: &str| code.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$').any(|w| w == name);
    let made = method_span(&text, short).map(|(s, e, _)| (s, e)).ok_or_else(|| anyhow!("{of} has no constructor"))?;
    let start = ssf2_converter::re!(r"addFrameScript\([^)]*\);?").replace(&text[made.0..made.1], "").into_owned();
    // (what it uses, and what that uses)
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut look = vec![start.clone()];
    while let Some(code) = look.pop() {
        for (i, (m, at)) in own.iter().enumerate() {
            if says(&code, m) && used.insert(i) { look.extend(at.map(|(s, e)| text[s..e].to_string())); }
        }
    }
    let from_start = used.clone();
    // (and what the frame scripts use of it)
    look.extend(methods.iter().map(|(_, c)| c.clone()));
    while let Some(code) = look.pop() {
        for (i, (m, at)) in own.iter().enumerate() {
            if says(&code, m) && used.insert(i) { look.extend(at.map(|(s, e)| text[s..e].to_string())); }
        }
    }
    let methods_of = |of: &BTreeSet<usize>| -> String { of.iter().filter_map(|i| own[*i].1).map(|(s, e)| format!("\n{}", &text[s..e])).collect() };
    let (setup, helpers) = (methods_of(&from_start), methods_of(&used));
    // (a start that did not read, or runs a frame's code, is left out)
    let whole = !unread(&start) && !unread(&setup) && from_start.iter().all(|i| own[*i].1.is_some()) && !ran.iter().any(|m| says(&start, m) || says(&setup, m));
    if unread(&helpers) && !unread(&setup) { bail!("a method its frame scripts call did not read") }
    if !whole { text.replace_range(made.0..made.1, &format!("\t\tpublic function {short}() {{\n\t\t\tsuper();\n\t\t}}\n")); }
    if let Some((f, _)) = methods.iter().find(|(_, c)| unread(c)) { bail!("the code on its frame {f} did not read") }
    let list = methods.iter().map(|(f, _)| (f - 1, format!("frame{f}"))).collect();
    let mut made = restated(&text, name, &methods.into_iter().map(|(f, c)| (format!("frame{f}"), c)).collect::<Vec<_>>(), Some(&list))?;
    if whole || !unread(&helpers) { if let Some(end) = made.rfind("\t}\n}") { made.insert_str(end, &helpers); } }
    // (and what it states once for all of them, where its code uses it)
    let fixed: String = text.lines().filter(|l| l.ends_with(';') && ssf2_converter::re!(r"^\t\t(?:[a-z]+ )*(?:static (?:var|const)|const) ([\w$]+)").captures(l).is_some_and(|c| says(&made, &c[1]))).map(|l| format!("{l}\n")).collect();
    if let Some(open) = made.find(" class ").and_then(|c| made[c..].find('{').map(|o| c + o + 1)) { made.insert_str(open, &format!("\n{fixed}")); }
    // (a new class starts its fields itself)
    let started = text.lines().map(str::trim).filter(|l| l.contains(" = ") && l.ends_with(';') && !l.contains("static ") && !l.contains("const ")).filter_map(|l| Some((format!("\t\t{};\n", l.split(" = ").next()?), format!("\t\t{l}\n"))));
    Ok((as3c::Source { path: format!("{name}.as"), text: started.fold(made, |t, (bare, whole)| t.replacen(&bare, &whole, 1)) }, whole))
}

/// the fighter's own class with the code of one more frame of its timeline: what most of its `labels`' frames
/// (each on its frame, from none) run, naming the new label where theirs name their own, or `like`'s where no code is most of
/// them. and whether they all run it
pub fn label_code(text: &str, class: &str, labels: &BTreeMap<u32, String>, like: &str, frame: u32, label: &str) -> Result<(as3c::Source, bool)> {
    let had = frame_list(text);
    let named = |l: &str| format!("\"{l}\"");
    let mut bodies: BTreeMap<Vec<String>, (usize, bool)> = BTreeMap::new();
    for (f, l) in labels {
        let code = had.get(f).and_then(|m| method_body(text, m)).unwrap_or_default().replace(&named(l), "\0");
        if ssf2_converter::as3_source::UNREAD.iter().any(|m| code.contains(m)) { continue }
        let b = bodies.entry(code.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).or_default();
        *b = (b.0 + 1, b.1 || l == like);
    }
    let same = bodies.len() == 1 && bodies.values().all(|b| b.0 == labels.len());
    let body = bodies.into_iter().max_by_key(|(_, n)| *n).ok_or_else(|| anyhow!("the code of the fighter's label frames did not read"))?.0;
    let mut frames = had.clone();
    let mut methods = Vec::new();
    if !body.is_empty() {
        let mut m = format!("frame{}", frame + 1);
        while text.contains(&format!("function {m}(")) { m.push('_'); }
        frames.insert(frame, m.clone());
        methods.push((m, body.join("\n").replace('\0', &named(label))));
    }
    Ok((as3c::Source { path: format!("{class}.label.as"), text: restated(text, class, &methods, (frames != had).then_some(&frames))? }, same))
}

/// a clip's class with a stop on its first frame, where no frame of it has code
pub fn stopped(text: &str, class: &str) -> Result<as3c::Source> {
    Ok(as3c::Source { path: format!("{class}.stop.as"), text: restated(text, class, &[("frame1".into(), "stop();".into())], Some(&BTreeMap::from([(0, "frame1".into())])))? })
}

/// a clip's class with the code of frames put after its own `had` (`clip_write::add_range`): `frames` of the new animation
/// from frame `from` on, one before them that goes back to the clip's first frame (a clip of one frame stays there), and
/// one after them that goes back to the new ones' first. a jump of the animation's own by number is counted from its first
/// frame, and one to a label is to the name it has here (`renamed`). and the method each of them runs, and the jumps by
/// number past its last frame
#[allow(clippy::type_complexity)]
pub fn range_code(dir: &Path, entity: &str, anim: (&str, &str), (had, from, frames, step): (u32, u32, u32, u32), text: &str, class: &str, renamed: &BTreeMap<String, String>) -> Result<(as3c::Source, BTreeMap<u32, String>, BTreeSet<u32>)> {
    let shown = Shown { entity: entity.into(), anim: anim.0.into(), id: anim.1.into(), class: class.into(), frames: (from + 1..=from + frames).collect(), step };
    let mut code: BTreeMap<u32, String> = frame_code(dir, &[shown])?.0.remove(class).unwrap_or_default().code.into_iter().map(|(f, c)| (f - 1, c.concat())).filter(|(_, c)| !c.trim().is_empty()).collect();
    if ssf2_converter::as3_source::UNREAD.iter().any(|m| code.values().any(|c| c.contains(m))) { return Err(anyhow!("part of its code did not read")) }
    let mut past = BTreeSet::new();
    for c in code.values_mut() {
        *c = ssf2_converter::re!(r#"(^|[^.\w$])((?:this\.)?gotoAnd(?:Play|Stop)\(\s*)(?:(\d+)|"([^"]*)")(\s*[,)])"#).replace_all(c, |m: &regex::Captures| {
            let to = match (m.get(3).and_then(|n| n.as_str().parse::<u32>().ok()), m.get(4)) {
                (Some(n), _) => { if n > frames { past.insert(n); } (n + from).to_string() }
                (_, Some(l)) => format!("\"{}\"", renamed.get(l.as_str()).map_or(l.as_str(), String::as_str)),
                _ => return m[0].to_string(),
            };
            format!("{}{}{to}{}", &m[1], &m[2], &m[5])
        }).into_owned();
    }
    code.insert(had, if had == 1 { "stop();".into() } else { "gotoAndPlay(1);".into() });
    code.insert(from + frames, format!("gotoAndPlay(\"{}\");", anim.0));
    let mut made = BTreeMap::new();
    let methods: Vec<(String, String)> = code.into_iter().map(|(f, c)| {
        let mut m = format!("frame{}", f + 1);
        while text.contains(&format!("function {m}(")) { m.push('_'); }
        made.insert(f, m.clone());
        (m, c)
    }).collect();
    // (what ran on frames the clip has no more is not for the new ones)
    let all: BTreeMap<u32, String> = frame_list(text).into_iter().filter(|(f, _)| *f < had).chain(made.clone()).collect();
    Ok((as3c::Source { path: format!("{class}.range.as"), text: restated(text, class, &methods, Some(&all))? }, made, past))
}

/// a class whose constructor lists `frames` beside its own, where it leaves any out
pub fn listing(text: &str, class: &str, frames: &BTreeMap<u32, String>) -> Result<Option<as3c::Source>> {
    let had = frame_list(text);
    let all: BTreeMap<u32, String> = frames.iter().chain(&had).map(|(f, m)| (*f, m.clone())).collect();
    if all == had { return Ok(None) }
    Ok(Some(as3c::Source { path: format!("{class}.label.as"), text: restated(text, class, &[], Some(&all))? }))
}

/// what the project's frame scripts change in the package's clips, as source to compile in: per
/// clip, the methods its changed frames run (and its constructor, where frames gained or lost code).
/// `lengths` are the classes whose clips changed length, their frames before and now, and `copies` the
/// classes made as copies of the package's, each with the one it is a copy of.
/// and the frame scripts the package has no place for, said
pub fn sources(dir: &Path, shown: &[Shown], lengths: &BTreeMap<String, (u32, u32)>, copies: &BTreeMap<String, String>) -> Result<(Vec<as3c::Source>, Vec<String>)> {
    if shown.is_empty() { return Ok((vec![], vec![])) }
    // each clip's frame code as the animations hold it now; a clip whose code is as it was imported
    // changes nothing, and the package's classes are only read when one isn't
    let (now, mut not) = frame_code(dir, shown)?;
    let was: BTreeMap<String, ClipCode> = std::fs::read_to_string(dir.join(FRAMES)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let changed: Vec<(&String, &ClipCode)> = now.iter().filter(|(name, code)| was.get(*name) != Some(code)).collect();
    if changed.is_empty() { return Ok((vec![], not)) }
    let unread = |code: &str| ssf2_converter::as3_source::UNREAD.iter().any(|m| code.contains(m));
    let classes = classes_of(dir)?;
    let mut out = Vec::new();
    for (name, code) in changed {
        let Some(text) = classes.get(copies.get(name).unwrap_or(name)) else { continue };
        let text = &copies.get(name).map_or_else(|| text.clone(), |of| crate::native_split::renamed(text, of, name));
        let had = frame_list(text);
        let (now, shown_frames) = (&code.code, &code.covered);
        // (a frame shown twice with two different changes can't be both)
        let mut want: BTreeMap<u32, String> = BTreeMap::new();
        for (f, codes) in now {
            let orig = f.checked_sub(1).and_then(|i| had.get(&i)).and_then(|m| method_body(text, m)).unwrap_or_default();
            let mut changed: Vec<&String> = codes.iter().filter(|c| !same(c, &orig)).collect();
            changed.dedup_by(|a, b| same(a, b));
            let one = match changed.as_slice() {
                [] => orig,
                [one] => (*one).clone(),
                [first, ..] => { not.push(format!("{name} frame {f}: shown on more than one animation frame, changed differently on each, so the first's code is the one written")); (*first).clone() }
            };
            if !one.trim().is_empty() { want.insert(*f, one); }
        }
        // what changes: code on a frame that had none or other code, and frames that lost theirs
        let mut methods: Vec<(String, String)> = Vec::new();
        let mut frames = had.clone();
        // (a clip cut short runs nothing past its end)
        if let Some((was, end)) = lengths.get(name).filter(|(was, now)| now < was) {
            frames.retain(|i, _| i < end);
            if had.get(&(was - 1)).and_then(|m| method_body(text, m)).is_some_and(|b| !b.trim().is_empty()) && !want.contains_key(end) { not.push(format!("{name}: its clip now ends on a frame with no code, and plays again from its start")); }
        }
        for f in shown_frames {
            let i = f - 1;
            if want.get(f).is_some_and(|code| unread(code) && !had.get(&i).is_some_and(|m| same(&method_body(text, m).unwrap_or_default(), code))) {
                not.push(format!("{name} frame {f}: it holds code that did not read, so it is left as the package has it"));
                continue
            }
            match (had.get(&i), want.get(f)) {
                (Some(m), Some(code)) => { if !same(&method_body(text, m).unwrap_or_default(), code) { methods.push((m.clone(), code.clone())); } }
                // (a frame whose code is empty has none to lose: the package is left as it was)
                (Some(m), None) => { if !method_body(text, m).unwrap_or_default().trim().is_empty() { frames.remove(&i); } }
                (None, Some(code)) => {
                    let mut m = format!("frame{f}");
                    while text.contains(&format!("function {m}(")) { m.push('_'); }
                    frames.insert(i, m.clone());
                    methods.push((m, code.clone()));
                }
                (None, None) => {}
            }
        }
        // (which frames run code is in its constructor, which is written anew for that)
        let short = name.rsplit('.').next().unwrap_or(name);
        if frames != had && method_span(text, short).is_some_and(|(_, _, body)| unread(&text[body])) {
            not.push(format!("{name}: its constructor did not read, so no frame of it gains or loses a script"));
            methods.retain(|(m, _)| had.values().any(|h| h == m));
            frames = had.clone();
        }
        if methods.is_empty() && frames == had { continue }
        out.push(as3c::Source { path: format!("{}.frames.as", name), text: restated(text, name, &methods, (frames != had).then_some(&frames))? });
    }
    Ok((out, not))
}

/// where a project keeps its clips' frame code as it was imported (`ClipCode` by class), so
/// publishing can tell a changed clip without reading the package's classes
const FRAMES: &str = "source/frames.json";

/// one clip's frame code as its animations hold it: each clip frame (1-based) shown and its code
/// (empty for none), once per animation frame that shows it, and the frames the animations are long enough to show
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Default, Debug)]
struct ClipCode { code: BTreeMap<u32, Vec<String>>, covered: BTreeSet<u32> }

/// every recorded clip's frame code as the project's animations hold it, by class, and the frames
/// with code past their clip's end
fn frame_code(dir: &Path, shown: &[Shown]) -> Result<(BTreeMap<String, ClipCode>, Vec<String>)> {
    let mut parsed = HashMap::new();
    let mut out: BTreeMap<String, ClipCode> = BTreeMap::new();
    let mut past = Vec::new();
    for s in shown {
        let c = out.entry(s.class.clone()).or_default();
        on_frames(dir, s, &mut parsed, &mut c.code, &mut c.covered, &mut past)?;
    }
    Ok((out, past))
}

/// the project's frame code kept as it is now, as what publishing compares against
pub fn keep_frame_code(dir: &Path, shown: &[Shown]) -> Result<()> {
    std::fs::create_dir_all(dir.join("source"))?;
    std::fs::write(dir.join(FRAMES), serde_json::to_string(&frame_code(dir, shown)?.0)?)?;
    Ok(())
}

/// the class stating only its fields, the given methods, and the constructor with `frames` set (when given)
fn restated(text: &str, name: &str, methods: &[(String, String)], frames: Option<&BTreeMap<u32, String>>) -> Result<String> {
    let head_end = text.find(" class ").and_then(|c| text[c..].find('{').map(|o| c + o + 1)).ok_or_else(|| anyhow!("{name}: its source has no class"))?;
    let mut out = String::from(&text[..head_end]);
    out.push('\n');
    // (its fields, so the code can name them; a field's starting value stays the class's own)
    for line in text[head_end..].lines() {
        let t = line.trim_start();
        let depth = line.len() - t.len();
        if depth > 2 || t.contains(" static ") || t.starts_with("static ") || t.contains(" const ") { continue }
        if t.starts_with("public var ") || t.starts_with("internal var ") || t.starts_with("private var ") || t.starts_with("protected var ") || t.starts_with("var ") {
            let decl = t.split(" = ").next().unwrap_or(t).trim_end_matches(';');
            out.push_str(&format!("\t\t{decl};\n"));
        }
    }
    let short = name.rsplit('.').next().unwrap_or(name);
    if let Some(frames) = frames {
        // (one the source leaves out only calls its parent's)
        let bare = format!("\t\tpublic function {short}() {{\n\t\t\tsuper();\n\t\t}}\n");
        let ctor = method_span(text, short).map_or(bare.as_str(), |(start, end, _)| &text[start..end]);
        let list = frames.iter().map(|(i, m)| format!("{i}, {m}")).collect::<Vec<_>>().join(", ");
        let ctor = match (ctor.find("addFrameScript("), frames.is_empty()) {
            (Some(a), _) => {
                let close = a + ctor[a..].find(')').unwrap_or(0);
                let call = if frames.is_empty() { String::new() } else { format!("addFrameScript({list})") };
                let mut c = format!("{}{}{}", &ctor[..a], call, &ctor[close + 1..]);
                if frames.is_empty() { c = c.lines().filter(|l| l.trim() != ";").collect::<Vec<_>>().join("\n") + "\n"; }
                c
            }
            (None, true) => ctor.to_string(),
            (None, false) => {
                let at = ctor.find("super();").map(|i| i + "super();".len()).or_else(|| ctor.find('{').map(|i| i + 1)).unwrap_or(0);
                format!("{}\n\t\t\taddFrameScript({list});{}", &ctor[..at], &ctor[at..])
            }
        };
        out.push('\n');
        out.push_str(&ctor);
    }
    for (m, code) in methods {
        let kind = method_span(text, m).map(|(s, _, _)| text[s..].trim_start().split("function").next().unwrap_or("").trim().to_string()).filter(|k| !k.is_empty()).unwrap_or_else(|| "internal".into());
        let body: String = code.lines().map(|l| if l.trim().is_empty() { "\n".to_string() } else { format!("\t\t\t{l}\n") }).collect();
        out.push_str(&format!("\n\t\t{kind} function {m}():* {{\n{body}\t\t}}\n"));
    }
    out.push_str("\t}\n}\n");
    Ok(out)
}

/// one problem the compiler found in a frame's code: its line and column in that code (1-based)
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Problem { pub line: usize, pub col: usize, pub message: String }

/// the code of one animation frame checked the way publishing compiles it: put into the clip that
/// frame shows, and that clip compiled into the package. none when it compiles.
pub fn check(dir: &Path, entity: &str, anim: &str, start: u64, code: &str) -> Result<Vec<Problem>> {
    let shown = crate::native_project::frame_scripts(dir);
    let s = shown.iter().find(|s| s.entity.to_string_lossy() == entity && s.anim == anim).ok_or_else(|| anyhow!("{anim}: its clip is not known"))?;
    // (a frame the animation was given is the next one of its clip)
    let at = (start / s.step.max(1) as u64) as usize;
    let f = s.frames.get(at).copied().or_else(|| Some(s.frames.last()? + (at + 1 - s.frames.len()) as u32)).ok_or_else(|| anyhow!("{anim}: frame {start} is past its clip"))?;
    let classes = classes_of(dir)?;
    let text = classes.get(&s.class).ok_or_else(|| anyhow!("{}: not in the package", s.class))?;
    let mut frames = frame_list(text);
    let m = match frames.get(&(f - 1)) { Some(m) => m.clone(), None => { let mut m = format!("frame{f}"); while text.contains(&format!("function {m}(")) { m.push('_'); } frames.insert(f - 1, m.clone()); m } };
    let added = !frame_list(text).contains_key(&(f - 1));
    let src = restated(text, &s.class, &[(m.clone(), code.to_string())], added.then_some(&frames))?;
    let head = src.lines().position(|l| l.contains(&format!("function {m}():* {{"))).unwrap_or(0) + 1;
    let raw = std::fs::read(crate::native_project::source_of(dir)?)?;
    let swf = ssf2_converter::ssf::decompress(&raw).unwrap_or(raw);
    let path = "frame.as";
    match as3c::into_package(&swf, &[as3c::Source { path: path.into(), text: src }]) {
        Ok(_) => Ok(vec![]),
        Err(e) => Ok(format!("{e:#}").lines().filter_map(|l| {
            let at = l.find(&format!("{path}:"))?;
            let rest = &l[at + path.len() + 1..];
            let mut it = rest.splitn(3, ':');
            let (line, col): (usize, usize) = (it.next()?.trim().parse().ok()?, it.next()?.trim().parse().ok()?);
            Some(Problem { line: line.saturating_sub(head).max(1), col: col.saturating_sub(3).max(1), message: it.next()?.trim().to_string() })
        }).collect()),
    }
}

/// the package's classes as the code editor completes from them: each class's members (methods
/// with their signatures, fields with their types) and what it extends, by its short name, as the
/// published Fraymakers api is given (`fray_api`)
pub fn api_table(dir: &Path) -> Result<Value> {
    let classes = classes_of(dir)?;
    let short = |t: &str| -> String { let t = t.trim(); if t == "*" || t.is_empty() { String::new() } else { t.rsplit('.').next().unwrap_or(t).to_string() } };
    let class_re = ssf2_converter::re!(r"(?m)^\s*(?:public |internal )?(?:final |dynamic )*class (\w+)(?: extends ([\w.]+))?");
    let fn_re = ssf2_converter::re!(r"(?m)^\t\t(?:(?:public|internal|protected|private|override|final) )*(static )?(?:(?:public|internal|protected|private|override|final) )*function (?:(get|set) )?(\w+)\(([^)]*)\)(?::\s*([\w.*]+))?");
    let var_re = ssf2_converter::re!(r"(?m)^\t\t(?:(?:public|internal|protected|private) )*(static )?(?:(?:public|internal|protected|private) )*(?:var|const) (\w+)(?::\s*([\w.*]+))?");
    let mut types = serde_json::Map::new();
    for (name, text) in classes.iter() {
        let Some(c) = class_re.captures(text) else { continue };
        let own = c[1].to_string();
        let mut members: Vec<Value> = Vec::new();
        for f in fn_re.captures_iter(text) {
            let n = f[3].to_string();
            if n == own { continue }
            let params: Vec<&str> = f[4].split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
            let need = params.iter().filter(|p| !p.contains('=') && !p.starts_with("...")).count();
            let most = if params.iter().any(|p| p.starts_with("...")) { 99 } else { params.len() };
            let ret = f.get(5).map(|r| short(r.as_str())).unwrap_or_default();
            if f.get(2).is_some() { members.push(json!({ "n": n, "k": "v", "t": ret, "st": f.get(1).is_some(), "s": format!("{n}: {}", f.get(5).map_or("*", |r| r.as_str())), "d": "" })); continue }
            members.push(json!({ "n": n, "k": "f", "a": [need, most], "t": ret, "st": f.get(1).is_some(), "s": format!("{n}({}): {}", params.join(", "), f.get(5).map_or("*", |r| r.as_str())), "d": "" }));
        }
        for v in var_re.captures_iter(text) {
            let t = v.get(3).map(|t| short(t.as_str())).unwrap_or_default();
            members.push(json!({ "n": &v[2], "k": "v", "t": t, "st": v.get(1).is_some(), "s": format!("{}: {}", &v[2], v.get(3).map_or("*", |t| t.as_str())), "d": "" }));
        }
        let ext: Vec<String> = c.get(2).map(|e| short(e.as_str())).into_iter().collect();
        types.insert(own.clone(), json!({ "ext": ext, "m": members, "full": name }));
    }
    // the stats its stats scripts state, by what each script is for, under the names the published
    // api gives a stats script's fields: what one attack or box states, another can be given
    let tag = crate::native_project::ProjectTag::load(dir);
    let mut scripts = Vec::new();
    crate::trail_view::walk(&dir.join("library/scripts"), "meta", &mut scripts);
    let said_of = |guid: &Value| -> Option<ssf2_converter::model::declare::Value> {
        let file = scripts.iter().find(|m| std::fs::read_to_string(m).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|m| m["guid"] == *guid))?.with_extension("");
        as3c::literal::value(&std::fs::read_to_string(file).ok()?).ok()
    };
    let mut stated: std::collections::BTreeMap<&str, std::collections::BTreeMap<String, &str>> = Default::default();
    let mut note = |kind: &'static str, fields: &ssf2_converter::model::declare::Value| {
        use ssf2_converter::model::declare::Value as Said;
        for (k, v) in fields.entries() {
            let t = match v { Said::Num(_) => "Number", Said::Bool(_) => "Boolean", Said::Str(_) => "String", Said::Class(_) => "Class", Said::Arr(_) => "Array", _ => continue };
            stated.entry(kind).or_default().entry(k.clone()).or_insert(t);
        }
    };
    for f in tag["declared"].as_object().into_iter().flat_map(|d| d.values()) {
        if let Some(v) = said_of(&f["stats"]) { note("CharacterStatsProps", &v); }
        for (_, attack) in said_of(&f["attacks"]).iter().flat_map(|v| v.entries()) { note("AnimationStatsProps", attack); }
        for (_, boxes) in said_of(&f["hitboxes"]).iter().flat_map(|v| v.entries()) { for (_, b) in boxes.entries() { note("HitboxStatsProps", b); } }
        for p in f["projectiles"].as_object().into_iter().flat_map(|p| p.values()) {
            if let Some(v) = said_of(&p["stats"]) { note("ProjectileStatsProps", &v); }
            for (_, part) in said_of(&p["hitboxes"]).iter().flat_map(|v| v.entries()) {
                // (a box, or the part of the projectile whose boxes these are)
                if part.entries().iter().all(|(_, b)| !b.entries().is_empty()) { for (_, b) in part.entries() { note("HitboxStatsProps", b); } } else { note("HitboxStatsProps", part); }
            }
        }
    }
    for (kind, fields) in stated {
        types.entry(kind).or_insert_with(|| json!({ "ext": [], "full": kind,
            "m": fields.iter().map(|(n, t)| json!({ "n": n, "k": "v", "t": t, "st": false, "s": format!("{n}: {t}"), "d": "" })).collect::<Vec<_>>() }));
    }
    Ok(json!({ "from": "the package's own classes", "types": types, "vars": {} }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIP: &str = "package hero_fla {\n\timport flash.display.MovieClip;\n\n\tpublic dynamic class Air_43 extends MovieClip {\n\t\tpublic var self:HeroExt;\n\t\tpublic var playsound:Number = 2;\n\t\tpublic static var shared:int;\n\n\t\tpublic function Air_43() {\n\t\t\tsuper();\n\t\t\taddFrameScript(0, frame1, 3, frame4);\n\t\t}\n\n\t\tinternal function frame1():* {\n\t\t\tif (self) {\n\t\t\t\tself.say(\"}\");\n\t\t\t}\n\t\t}\n\n\t\tinternal function frame4():* {\n\t\t\tself.endAttack();\n\t\t}\n\t}\n}\n";

    /// an entity's place in its project, whichever slashes its path has
    #[test]
    fn an_entity_is_found_by_any_slashes() {
        for p in ["/a/library/entities/Hero.entity", r"C:\a\library\entities\Hero.entity", r"C:\a\library/entities\Hero.entity", r"C:\library\entities\a\library/entities\Hero.entity"] {
            assert_eq!(rel_of(Path::new(p)).unwrap().to_str(), Some("library/entities/Hero.entity"), "{p}");
        }
        assert_eq!(rel_of(Path::new("/a/library/scripts/Hero.hx")), None);
    }

    /// a package imported, published untouched, edited, checked and completed from
    #[test]
    fn a_packages_frame_code_goes_onto_the_animations_and_back() {
        let mine = crate::native_project::tests::hero().copy("frames");
        let (dir, project) = (mine.dir.clone(), mine.project.clone());
        let shown = crate::native_project::frame_scripts(&dir);
        // (untouched, it publishes as it came)
        let built = crate::native_project::for_ssf2(&project).unwrap();
        assert!(std::fs::read(&built.path).unwrap() == crate::native_project::tests::hero().package);
        // the smash's first frame: its keyframe holds the clip's own method body, two lines of it
        let s = shown.iter().find(|s| s.anim == "a_forwardsmash").expect("the import records which clip the animation shows");
        assert_eq!((s.class.as_str(), &s.frames[..], s.step), ("hero_fla.A_forwardsmash_17", &[1, 2, 3, 4, 5, 6, 7, 8, 9][..], 1));
        let body = "self = SSF2API.getCharacter(this);\nxframe = \"charging\";";
        let mut now = BTreeMap::new();
        on_frames(&dir, s, &mut HashMap::new(), &mut now, &mut BTreeSet::new(), &mut Vec::new()).unwrap();
        let coded: Vec<(u32, &str)> = now.iter().flat_map(|(f, codes)| codes.iter().filter(|c| !c.is_empty()).map(|c| (*f, c.as_str()))).collect();
        assert_eq!(coded, [(1, body), (3, "gotoAndPlay(\"charging\");"), (4, "xframe = \"attack\";"), (9, "self.endAttack();")]);
        // a syntax error is found where it is written
        let probs = check(&dir, &s.entity.to_string_lossy(), &s.anim, 1, &format!("{body}\nvar broken = (1;")).unwrap();
        assert_eq!(probs.iter().map(|p| p.line).collect::<Vec<_>>(), [3], "{probs:?}");
        assert!(check(&dir, &s.entity.to_string_lossy(), &s.anim, 1, body).unwrap().is_empty());
        // an edit is compiled into the clip, and nothing else changes
        let path = dir.join(&s.entity);
        let text = std::fs::read_to_string(&path).unwrap();
        let held = serde_json::to_string(body).unwrap();
        assert_eq!(text.matches(&held).count(), 1);
        std::fs::write(&path, text.replace(&held, &serde_json::to_string(&format!("{body}\nvar more = 1;")).unwrap())).unwrap();
        let built = crate::native_project::for_ssf2(&project).unwrap();
        assert_eq!(built.code, ["replaced hero_fla.A_forwardsmash_17.frame1"]);
        // the editor completes from the package's classes, the clip's own among them
        let table = api_table(&dir).unwrap();
        let members = table["types"]["A_forwardsmash_17"]["m"].to_string();
        assert!(members.contains("xframe") && members.contains("frame9"), "{members}");
    }

    #[test]
    fn a_clips_frames_and_bodies_read_as_written() {
        assert_eq!(frame_list(CLIP), BTreeMap::from([(0, "frame1".to_string()), (3, "frame4".to_string())]));
        assert_eq!(method_body(CLIP, "frame1").unwrap(), "if (self) {\n\tself.say(\"}\");\n}");
        assert_eq!(method_body(CLIP, "frame4").unwrap(), "self.endAttack();");
    }

    #[test]
    fn a_restated_clip_states_its_fields_the_changed_methods_and_the_frames() {
        let frames = BTreeMap::from([(0, "frame1".to_string()), (3, "frame4".to_string()), (5, "frame6".to_string())]);
        let s = restated(CLIP, "hero_fla.Air_43", &[("frame6".into(), "self.jump();".into())], Some(&frames)).unwrap();
        assert!(s.contains("\t\tpublic var self:HeroExt;\n\t\tpublic var playsound:Number;\n"), "{s}");
        assert!(!s.contains("shared"), "{s}");
        assert!(s.contains("addFrameScript(0, frame1, 3, frame4, 5, frame6);"), "{s}");
        assert!(s.contains("internal function frame6():* {\n\t\t\tself.jump();\n\t\t}"), "{s}");
        assert!(!s.contains("endAttack"), "{s}");
        // (an existing method keeps how it was declared)
        let s = restated(CLIP, "hero_fla.Air_43", &[("frame4".into(), "self.land();".into())], None).unwrap();
        assert!(s.contains("internal function frame4():* {\n\t\t\tself.land();\n\t\t}") && !s.contains("addFrameScript"), "{s}");
    }
}

//! packages read, written again and asked what they hold

use crate::files::{each, each_file, stem, unpacked, Files, Said};
use serde_json::Value;
use ssf2_converter::{abc_parser, clip_frames, declared_write, swf_parser};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::Mutex;
use swf::{avm2, Tag};

fn code_of(swf: &[u8]) -> Vec<Vec<u8>> {
    let blocks = swf_parser::parse(swf).unwrap_or_else(|e| panic!("it does not read: {e:#}")).abc_blocks;
    assert!(!blocks.is_empty(), "no code in it");
    blocks
}

pub fn movie<T>(swf: &[u8], f: impl FnOnce(&swf::Swf) -> T) -> T {
    let buf = swf::decompress_swf(swf).expect("a movie");
    f(&swf::parse_swf(&buf).expect("its tags"))
}

/// the shipped reader and the one here read every block of code alike
pub fn reader(files: &Files) -> Said {
    let all = files.all();
    let (blocks, wrong) = each_file(&all, |p, wrong| {
        let blocks = code_of(&unpacked(p));
        for (n, b) in blocks.iter().enumerate() {
            let (a, h) = (abc_parser::parse(b).unwrap_or_else(|e| panic!("block {n}: the shipped reader: {e:#}")), crate::by_hand::parse(b).unwrap_or_else(|e| panic!("block {n}: the one here: {e:#}")));
            let mut differ = |what: &str, a: &dyn std::fmt::Debug, h: &dyn std::fmt::Debug| {
                let (a, h) = (format!("{a:?}"), format!("{h:?}"));
                if a != h { wrong.push(format!("block {n}: {what}:\n  shipped {}\n  here    {}", short(&a), short(&h))) }
            };
            if a.strings != h.strings { differ("strings", &a.strings, &h.strings) }
            if a.ints != h.ints || a.uints != h.uints { differ("whole numbers", &(&a.ints, &a.uints), &(&h.ints, &h.uints)) }
            differ("numbers", &a.doubles, &h.doubles);
            differ("names", &a.multinames, &h.multinames);
            differ("counts", &(a.methods.len(), a.classes.len(), a.scripts.len(), a.method_bodies.len()), &(h.methods.len(), h.classes.len(), h.scripts.len(), h.method_bodies.len()));
            for (a, h) in a.methods.iter().zip(&h.methods) { differ("a method", a, h) }
            for (a, h) in a.classes.iter().zip(&h.classes) { differ("a class", a, h) }
            for (a, h) in a.scripts.iter().zip(&h.scripts) { differ("a script", a, h) }
            for (a, h) in a.method_bodies.iter().zip(&h.method_bodies) {
                differ("a body", &(a.method_idx, a.max_stack, a.local_count, &a.activation_traits, &a.exceptions), &(h.method_idx, h.max_stack, h.local_count, &h.activation_traits, &h.exceptions));
                if a.bytecode != h.bytecode { differ("a body's code", &a.bytecode, &h.bytecode) }
            }
        }
        blocks.len()
    });
    Said { counts: format!("{} packages, {} blocks of code read alike by both readers", all.len(), blocks.iter().sum::<usize>()), wrong }
}

fn short(s: &str) -> String { s.chars().take(300).collect() }

/// every block of code, and each instruction in it, written back as it was read
pub fn blocks(files: &Files) -> Said {
    let mut all = files.all();
    all.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/ssf2_interp/peptide_interp.swf"));
    all.push(files.movie());
    let (counts, wrong) = each_file(&all, |p, wrong| {
        let swf = if p.extension().is_some_and(|x| x == "swf") { std::fs::read(p).unwrap() } else { unpacked(p) };
        let blocks = code_of(&swf);
        let mut ops = 0;
        for (n, b) in blocks.iter().enumerate() {
            let read = avm2::read::Reader::new(b).read().unwrap_or_else(|e| panic!("block {n} does not read: {e}"));
            let mut out = vec![];
            avm2::write::Writer::new(&mut out).write(read.clone()).unwrap_or_else(|e| panic!("block {n} does not write: {e}"));
            // (the same content can be spelled in other bytes; as text, a number that is none is itself)
            if out != *b && !avm2::read::Reader::new(&out).read().is_ok_and(|again| format!("{again:?}") == format!("{read:?}")) { wrong.push(format!("block {n}: it reads back as something else")) }
            // the patcher's own reader and writer, which keep every byte's meaning but not its spelling either
            let own = ssf2_converter::abc_codec::parse(b).unwrap_or_else(|e| panic!("block {n}: the patcher's reader: {e:#}"));
            let kept = ssf2_converter::abc_codec::write(&own);
            if kept != *b && !avm2::read::Reader::new(&kept).read().is_ok_and(|again| format!("{again:?}") == format!("{read:?}")) { wrong.push(format!("block {n}: the patcher writes something else")) }
            if read.method_bodies.is_empty() { wrong.push(format!("block {n}: no method in it")) }
            for (i, body) in read.method_bodies.iter().enumerate() {
                use swf::extensions::ReadSwfExt;
                let code = &body.code[..];
                let mut r = avm2::read::Reader::new(code);
                while r.pos(code) < code.len() {
                    let at = r.pos(code);
                    let Ok(op) = r.read_op() else { wrong.push(format!("block {n} body {i}: byte {:#04x} at {at} does not read", code[at])); break };
                    ops += 1;
                    let mut out = vec![];
                    let wrote = avm2::write::Writer::new(&mut out).write_op(&op).is_ok();
                    if !wrote || (out != code[at..r.pos(code)] && !avm2::read::Reader::new(&out).read_op().is_ok_and(|again| format!("{again:?}") == format!("{op:?}"))) {
                        wrong.push(format!("block {n} body {i} at {at}: {op:?} was {:02x?}, wrote {out:02x?}", &code[at..r.pos(code)]));
                        if wrong.len() > 5 { break }
                    }
                }
            }
        }
        (blocks.len(), ops)
    });
    Said { counts: format!("{} movies, {} blocks and {} instructions written back", all.len(), counts.iter().map(|c| c.0).sum::<usize>(), counts.iter().map(|c| c.1).sum::<usize>()), wrong }
}

fn tag_kind(t: &Tag) -> String { format!("{t:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").into() }

/// (as text only where they differ, so a number that is none is itself)
fn same(a: &Tag, b: &Tag) -> bool { a == b || format!("{a:?}") == format!("{b:?}") }

/// the first tag, a sprite's own included, that does not come back as it was read
fn lost(tag: &Tag, version: u8) -> Option<String> {
    let mut out = vec![];
    if let Err(e) = swf::write::write_tag(tag, version, &mut out) { return Some(format!("a {} does not write: {e}", tag_kind(tag))) }
    let back = match swf::read::Reader::new(&out, version).read_tag() { Ok(b) => b, Err(e) => return Some(format!("a {} does not read back: {e}", tag_kind(tag))) };
    if same(&back, tag) { return None }
    if let Tag::DefineSprite(s) = tag { if let Some(inner) = s.tags.iter().find_map(|t| lost(t, version)) { return Some(inner) } }
    Some(format!("a {} reads back different", tag_kind(tag)))
}

/// every tag of a package written back as it was read, one by one and the whole movie
pub fn tags(files: &Files) -> Said {
    let all = files.all();
    let (counts, wrong) = each_file(&all, |p, wrong| movie(&unpacked(p), |m| {
        // (a font is only ever carried as its bytes: the library's writer spoils one with no glyphs)
        let tags: Vec<&Tag> = m.tags.iter().filter(|t| !tag_kind(t).starts_with("DefineFont")).collect();
        if tags.is_empty() { wrong.push("no tags in it".into()) }
        let mut found: BTreeMap<String, usize> = BTreeMap::new();
        for t in &tags { if let Some(l) = lost(t, m.header.version()) { *found.entry(l).or_default() += 1; } }
        wrong.extend(found.into_iter().map(|(l, n)| format!("{l} ({n} of them)")));
        let (mut raw, mut out) = (vec![], vec![]);
        for t in &tags { swf::write::write_tag(t, m.header.version(), &mut raw).expect("a tag, written"); }
        raw.extend([0, 0]);
        swf::write::write_swf_raw_tags(m.header.swf_header(), &raw, &mut out).expect("the movie, written");
        movie(&out, |again| if again.tags.len() != tags.len() || again.tags.iter().zip(&tags).any(|(a, b)| !same(a, b)) { wrong.push("the whole movie reads back different".into()) });
        tags.len()
    }));
    Said { counts: format!("{} packages, {} tags written back", all.len(), counts.iter().sum::<usize>()), wrong }
}

/// the source model reads every package whole
pub fn model(files: &Files) -> Said {
    let all = [files.folder(), files.stages()].concat();
    let (classes, wrong) = each_file(&all, |p, wrong| {
        let model = ssf2_converter::model::SourceModel::read(&std::fs::read(p).unwrap()).unwrap_or_else(|e| panic!("it does not read: {e:#}"));
        if model.classes.is_empty() { wrong.push("no classes in it".into()) }
        // (one a stage's code keeps is written as a variable: right, if longer than what was meant)
        let stage = p.starts_with(files.ssfs.join("stages"));
        wrong.extend(crate::source_model::problems(&model).into_iter().filter(|w| !(stage && w.ends_with("join slots left unfolded"))));
        model.classes.len()
    });
    Said { counts: format!("{} packages, {} classes read whole", all.len(), classes.iter().sum::<usize>()), wrong }
}

/// the fighters a package says it holds are those it has, and each one's own timeline is found
pub fn fighters(files: &Files) -> Said {
    let all = files.folder();
    let (counts, mut wrong) = each_file(&all, |p, wrong| {
        let swf = unpacked(p);
        let mut declared = vec![];
        for abc in code_of(&swf).iter().map(|b| abc_parser::parse(b).unwrap()) {
            let Some(main) = abc.classes.iter().find(|c| c.name == "Main") else { continue };
            let Some(said) = abc_parser::extract_main_package_metadata(&abc) else { wrong.push("its Main says nothing of the package".into()); continue };
            let ids: Vec<String> = said.characters.iter().map(|c| c.0.clone()).collect();
            let has: Vec<String> = main.instance_methods.iter().filter_map(|t| t.name.strip_prefix("get")).filter(|n| !n.is_empty()).map(str::to_lowercase).collect();
            if ids != has { wrong.push(format!("it says it holds {ids:?} and has {has:?}")) }
            // (an archive by its number has another name than what is in it)
            let numbered = stem(p).to_lowercase().strip_prefix("dat").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
            if !numbered && said.id.as_ref().map(|i| i.to_lowercase()) != Some(stem(p).to_lowercase()) { wrong.push(format!("it goes by {:?}", said.id)) }
            if said.guid.is_none() { wrong.push("it has no guid".into()) }
            declared.extend(ids);
        }
        if !declared.is_empty() {
            // (each move is placed on the fighter's own timeline: one that is not it has a handful at most)
            let moves = ssf2_converter::sprite_parser::extract_xframe_transforms(&swf, &declared[0], &BTreeMap::new()).unwrap_or_else(|e| panic!("its timeline: {e:#}")).len();
            if moves < 20 { wrong.push(format!("only {moves} moves on its timeline")) }
        }
        declared.len()
    });
    let n: usize = counts.iter().sum();
    if n < 40 { wrong.push(format!("only {n} fighters in {}", files.ssfs.display())) }
    Said { counts: format!("{} packages, {n} fighters and their timelines", all.len()), wrong }
}

/// every class the game ships, written out as source, parses
pub fn source(files: &Files) -> Said {
    let seen = Mutex::new(HashSet::new());
    let (counts, mut wrong) = each_file(&files.game(), |p, wrong| {
        let mut n = 0;
        let blocks = code_of(&unpacked(p));
        let written: Vec<_> = blocks.iter().flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap()).collect();
        let has: usize = blocks.iter().map(|b| abc_parser::parse(b).unwrap().classes.len()).sum();
        if written.len() != has { wrong.push(format!("{} classes written of {has}", written.len())) }
        for c in written {
            // (what every package carries a copy of is parsed once)
            if !seen.lock().unwrap().insert((c.name.clone(), c.text.clone())) { continue }
            n += 1;
            let bad = crate::written_source::errors(&c.name, &c.text);
            // (what does not read is marked, and still parses. one component of Adobe's asks an XML for all its children, which is not read)
            if let Some(l) = c.text.lines().find(|l| ssf2_converter::as3_source::UNREAD.iter().any(|u| l.contains(u))).filter(|_| c.name != "fl.data.DataProvider") { wrong.push(format!("{}: not all of it is read: `{}`", c.name, l.trim())) }
            if !bad.is_empty() { wrong.push(format!("{}: {}", c.name, bad[..bad.len().min(3)].join(" | "))) }
        }
        n
    });
    let n: usize = counts.iter().sum();
    if n < 500 { wrong.push(format!("only {n} classes")) }
    Said { counts: format!("{n} classes written as source that parses"), wrong }
}

/// where two differ, by the path to it
pub fn apart(a: &Value, b: &Value) -> Vec<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))).flat_map(|k| apart(&a[k], &b[k]).into_iter().map(move |w| format!("{k}.{w}"))).collect(),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().flat_map(|(i, (a, b))| apart(a, b).into_iter().map(move |w| format!("{i}.{w}"))).collect(),
        _ if a == b => vec![],
        _ => vec![format!(": {a}, not {b}")],
    }
}

/// a fighter's numbers written into its package and read back, one it works out and one it does not state among them
pub fn values(files: &Files) -> Said {
    use declared_write::{box_changes, read_from, write_into};
    let swf = files.swf("mario");
    let read = |swf: &[u8]| read_from(swf, "mario").unwrap();
    let json = |d: &ssf2_converter::declared::Declared| serde_json::to_value(d).unwrap();
    let was = read(&swf);
    let mut want = read(&swf);
    let hit = &mut want.attacks.get_mut("aerial_back").unwrap().hitboxes[0];
    hit.insert("damage".into(), 21.5);
    hit.insert("direction".into(), 135.0);
    *want.stats.as_mut().unwrap().values.get_mut("gravity").unwrap() += 0.25;
    let (out, w) = write_into(&swf, "mario", &want).unwrap();
    assert!(w.changed.len() == 3 && w.not_written.is_empty(), "{w:?}");
    assert_eq!(apart(&json(&read(&out)), &json(&want)), [""; 0]);
    // only a box's values can go into a running game
    let mut boxes = read(&swf);
    boxes.attacks.get_mut("aerial_back").unwrap().hitboxes[0].insert("damage".into(), 9.0);
    let changes = box_changes(&swf, &write_into(&swf, "mario", &boxes).unwrap().0, "mario").unwrap().expect("a box alone changed");
    let said: Vec<_> = changes.iter().map(|c| (c.box_key.as_str(), c.field.as_str(), c.was, c.now)).collect();
    assert_eq!(said, [("attackBox", "damage", was.attacks["aerial_back"].hitboxes[0]["damage"], 9.0)]);
    assert!(box_changes(&swf, &out, "mario").unwrap().is_none(), "a stat went as a box's");
    // one the code works out from others, and one it does not have
    let (made, stated) = worked_out(&swf);
    assert_eq!(read(&made).stats.unwrap().values["gravity"], 1.3);
    let mut want = read(&made);
    want.stats.as_mut().unwrap().values.extend([("gravity".to_string(), 1.5), ("jumpSpeed".to_string(), 20.0), ("unstated".to_string(), 3.5)]);
    let (out, w) = write_into(&made, "mario", &want).unwrap();
    assert!(w.changed.len() == 3 && w.not_written.is_empty(), "{w:?}");
    assert_eq!(apart(&json(&read(&out)), &json(&want)), [""; 0]);
    let ran = crate::played::told(&out, &stated);
    assert_eq!(ran, "gravity=1.5 jumpSpeed=20 unstated=3.5", "what the player gets from the written package");
    Said { counts: format!("{} stats and {} attacks of one fighter, and the player's word for them", want.stats.unwrap().values.len(), want.attacks.len()), wrong: vec![] }
}

/// the package with its gravity worked out from two numbers, and the method that states it
fn worked_out(swf: &[u8]) -> (Vec<u8>, String) {
    let main = code_of(swf).iter().find_map(|b| ssf2_converter::as3_source::classes(b).unwrap().into_iter().find(|c| c.name == "Main")).expect("its Main").text;
    let (head, _) = main.split_once("gravity: 1.3,").expect("its gravity");
    let method = head.rsplit("function ").next().unwrap().split('(').next().unwrap().to_string();
    let text = main.replacen("gravity: 1.3,", "gravity: 0.65 * 2,", 1);
    (as3c::into_package(swf, &[as3c::Source { path: "Main.as".into(), text }]).unwrap().0, method)
}

/// a fighter's clips drawn frame by frame, and set to play in each way there is
pub fn clips(files: &Files) -> Said {
    use clip_frames::{nested, render_def, ClipDef, Mode, Play};
    let swf = files.swf("mario");
    let abcs = clip_frames::abcs_of(&swf);
    movie(&swf, |m| {
        let all = clip_frames::clips(m);
        let (frames, not) = each(&all, |c| c.name.clone(), |c, _| {
            let f = clip_frames::render(m, &abcs, &c.name).unwrap_or_else(|e| panic!("not drawn: {e}"));
            // (short of the panic above, which a clip of boxes alone earns, these are faults)
            let one = f.pictures[0].dimensions();
            (c.name.clone(), f.pictures.len() == c.frames as usize && f.pictures.iter().all(|p| p.dimensions() == one), f.pictures.len())
        });
        let mut wrong: Vec<String> = frames.iter().filter(|f| !f.1).map(|f| format!("{}: its frames are not all drawn on one canvas", f.0)).collect();
        if frames.len() * 10 < all.len() * 9 { wrong.push(format!("only {} of {} clips drawn: {not:?}", frames.len(), all.len())) }
        let def = ClipDef::of("mario_fla.FSmash_24");
        let (n, kids) = nested(m, &def, &[]).unwrap();
        assert!(n > 1 && !kids.is_empty(), "a smash with nothing in it");
        let set = |play: &dyn Fn(usize) -> Play| { let mut d = def.clone(); for k in &kids { d.nested.insert(k.key.clone(), play(k.frames)); } d };
        let plain = render_def(m, &abcs, &def).unwrap().pictures;
        let held = render_def(m, &abcs, &set(&|n| Play { mode: Mode::Single, first: n.saturating_sub(1), blend: None })).unwrap().pictures;
        assert!(held.len() == plain.len() && held != plain, "holding what is in it changes nothing");
        assert_eq!(render_def(m, &abcs, &ClipDef { first: Some(2), last: Some(5), ..def.clone() }).unwrap().pictures.len(), 4);
        let k = kids.iter().find(|k| k.frames > 1).unwrap_or(&kids[0]);
        assert_eq!(render_def(m, &abcs, &ClipDef { path: vec![(k.depth, k.clip)], ..def.clone() }).unwrap().pictures.len(), k.frames);
        // written into the package, it draws as it did when it was only set to
        let write = |d: &ClipDef| ssf2_converter::clip_write::write_plays(&swf, std::slice::from_ref(d)).unwrap();
        assert!(write(&def) == (swf.clone(), vec![]), "nothing set, and the package changed");
        for (mode, blend) in [(Mode::Single, None), (Mode::Once, None), (Mode::Loop, Some(swf::BlendMode::Screen)), (Mode::Scripted, Some(swf::BlendMode::Multiply))] {
            let d = set(&|n| Play { mode, first: if mode == Mode::Scripted { 0 } else { n.min(3) - 1 }, blend });
            let want = render_def(m, &abcs, &d).unwrap().pictures;
            let (out, said) = write(&d);
            let got = movie(&out, |m| { assert_eq!(clip_frames::clips(m).len(), all.len()); render_def(m, &clip_frames::abcs_of(&out), &def).unwrap().pictures });
            if said.len() != kids.len() || got.len() != want.len() || got != want { wrong.push(format!("{mode:?}: {} of {} frames differ once written", got.iter().zip(&want).filter(|(a, b)| a != b).count(), want.len())) }
        }
        Said { counts: format!("{} of {} clips drawn, {} frames, and one set to play in 4 ways", frames.len(), all.len(), frames.iter().map(|f| f.2).sum::<usize>()), wrong }
    })
}

/// a turned item box is written so the hand it stands for stays where the package has it
pub fn items(files: &Files) -> Said {
    use ssf2_converter::{entity_transform::{collision_box_anchor, intended_pivot_point}, sprite_parser::{parse_sprite_boxes, BoxType}};
    let names = ["sandbag", "mario", "peach"];
    let (turned, wrong) = each(&names, |n| n.to_string(), |n, _| {
        let all = parse_sprite_boxes(&files.swf(n), n, &BTreeMap::new()).unwrap();
        let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        let (mut turned, mut unmoved, mut baked) = (0, 0.0f64, 0.0f64);
        for b in all.values().flat_map(|a| a.frames.values()).flatten().filter(|b| b.box_type == BoxType::ItemBox) {
            let (px, py, by) = (b.width / 2.0, b.height, b.rotation.rem_euclid(360.0));
            if by <= 0.01 { continue }
            turned += 1;
            let hand = intended_pivot_point(b.x, b.y, px, py);
            unmoved = unmoved.max(far(collision_box_anchor(b.x, b.y, px, py, by), hand));
            let off = collision_box_anchor(0.0, 0.0, px, py, by);
            baked = baked.max(far(collision_box_anchor(hand.0 - off.0, hand.1 - off.1, px, py, by), hand));
        }
        assert!(turned > 0 && unmoved > 1.0, "{turned} turned item boxes, off by {unmoved:.2} at most as they are: nothing to hold");
        assert!(baked < 0.5, "a hand is off by {baked:.3}");
        turned
    });
    Said { counts: format!("{} turned item boxes of {} fighters", turned.iter().sum::<usize>(), names.len()), wrong }
}

/// the stages the sample sweep covers (the justfile's `sample_stages`)
pub const STAGES: [&str; 10] = ["battlefield", "battlefield2", "bombfactory", "butterbuilding", "bowserscastle", "crateria", "crystalsmash", "flatzoneplus", "fourside", "huecomundo"];

/// the source model and the stage reader find the same stage, and the same objects of the same kinds
pub fn stages(files: &Files) -> Said {
    use ssf2_converter::{compile::{short, Runtime}, ssf2_objects::game_object_classes, stage_abc::extract_stage_in};
    let runtime = Runtime::load(&Runtime::locate().expect("the runtime's tables"));
    let name = |n: &str| runtime.names.classes.get(n).cloned().unwrap_or_else(|| n.to_string());
    let roots = [name("SSF2GameObject"), name("SSF2CollisionBoundary")];
    let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
    let (objects, wrong) = each(&STAGES, |s| s.to_string(), |s, wrong| {
        let bytes = std::fs::read(files.ssf(&format!("stages/{s}"))).unwrap();
        let (model, _) = runtime.read_package(&bytes).unwrap();
        let blocks: Vec<_> = code_of(&ssf2_converter::ssf::decompress(&bytes).unwrap()).iter().map(|b| abc_parser::parse(b).unwrap()).collect();
        let theirs = blocks.iter().find_map(|b| extract_stage_in(b, &blocks)).map(|m| m.doc_class);
        let under: Vec<String> = model.descendants(&name("SSF2Stage")).iter().map(|c| short(&c.name).to_string()).collect();
        if theirs.as_ref().is_none_or(|t| !under.contains(t)) { wrong.push(format!("the stage reader's class is {theirs:?}, the model's {under:?}")) }
        match model.stage() {
            Some((class, _, clip)) if under.contains(&short(&class).to_string()) && model.sprites.contains_key(&clip) => {}
            other => wrong.push(format!("it registers {other:?}, and its stage classes are {under:?}")),
        }
        let want: BTreeSet<(String, String)> = blocks.iter().flat_map(|b| game_object_classes(&b.classes)).map(|g| (g.class_name, name(&g.base))).collect();
        let got: BTreeSet<_> = model.kinds_under(&roots).into_iter().collect();
        if got != want { wrong.push(format!("the stage reader's objects {want:?}\n  the model's {got:?}")) }
        got.len()
    });
    let mut wrong = wrong;
    if objects.iter().all(|n| *n == 0) { wrong.push("no objects in any of them".into()) }
    Said { counts: format!("{} stages, {} classes of objects", STAGES.len(), objects.iter().sum::<usize>()), wrong }
}

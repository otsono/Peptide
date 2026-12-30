//! A fighter written as plain Fraymakers code (`compile::native`).
//!
//! Its own class (the package's character class) runs as the fighter itself, and the classes of
//! the clips its animations show are its frame scripts. Its script is `runtime/native/fighter.hx`
//! filled in: that code, the rules the source's engine plays every fighter by
//! (`runtime/native/fighter_rules.hx`), and the tables they read, worked out from what it declares.
//! What it has no plain way to say is left out and said in its gaps.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{clip_tree, label_jumps, Piece, Units};
use crate::compile::{self, native, Runtime};
use crate::model::declare::{Fighter, Value};
use crate::model::SourceModel;

/// what the native writer needs of a fighter, worked out once
pub struct Parts<'a> {
    pub itself: Option<&'a crate::model::ClassModel>,
    pub classes: Vec<&'a crate::model::ClassModel>,
    pub root: u16,
}

/// the fighter's own class and the classes of its clips that have code
pub fn parts<'a>(model: &'a SourceModel, runtime: &Runtime, fighter: &Fighter) -> Result<Parts<'a>, String> {
    let class = fighter.class().unwrap_or_default();
    let itself = if class.is_empty() || compile::short(class) == "PeptideCharacter" { None } else {
        Some(model.classes.get(class).or_else(|| model.classes.values().find(|c| compile::short(&c.name) == compile::short(class)))
            .ok_or_else(|| format!("its class {class} is not in its package"))?)
    };
    let root = fighter.clip().and_then(|c| model.symbol_of(c)).ok_or("its clip is no symbol")?;
    let mut classes = Vec::new();
    let mut seen = BTreeSet::new();
    for sym in clip_tree(model, Some(root)) {
        let Some(c) = model.class_of(sym) else { continue };
        if runtime.provides(&c.name) || !seen.insert(c.name.clone()) { continue }
        if super::native_projectile::is_quiet(model, runtime, &c.name) { continue }
        // (a clip of another object's, placed in its art: its class asks for the projectile or item it is)
        if another_objects(c) { continue }
        classes.push(c);
    }
    Ok(Parts { itself, classes, root })
}

/// whether a class's code is another object's: it asks the API for the projectile or item it is
fn another_objects(c: &crate::model::ClassModel) -> bool {
    use crate::model::ast::Expr;
    let mut is = false;
    for f in c.methods.iter().map(|m| &m.function) {
        crate::model::ast::walk_exprs(&f.body, &mut |e| if let Expr::Call(g, a) = e {
            if matches!(a.as_slice(), [Expr::This]) && matches!(&**g, Expr::Member(_, m) if matches!(m.as_str(), "getProjectile" | "getItem" | "getEnemy")) { is = true }
        });
    }
    is
}

/// what the writer is handed about a fighter, besides its code
pub struct Fighting<'a> {
    pub model: &'a SourceModel,
    pub runtime: &'a Runtime,
    pub fighter: &'a Fighter,
    pub pieces: &'a [Piece],
    pub units: Units,
    pub effects: &'a BTreeMap<String, Vec<Piece>>,
    pub entities: &'a BTreeMap<String, String>,
    /// the animation each of its clip's labels is
    pub anim_of: &'a BTreeMap<String, String>,
    /// every projectile entity its package has, by its key (an enemy made by its class is one
    /// named as the class)
    pub entity_keys: &'a BTreeSet<String>,
    /// the animations the engine links at the same frame, each way (`frame_links`)
    pub frame_links: &'a BTreeSet<(String, String)>,
    /// its parts' frames and where each animation places them (`convert`'s fighter parts)
    pub parts: &'a [crate::entity_gen::ProjectilePartData],
    pub part_placements: &'a [crate::entity_gen::PartPlacement],
    /// the content its own animations are
    pub content: &'a str,
    /// its costumes' colours (`costumes.palettes`, as written)
    pub palette: Option<(Vec<u32>, Vec<Vec<u32>>)>,
    /// the clips each effect places that its code turns
    pub effect_inners: &'a BTreeMap<String, Vec<crate::entity_gen::InnerClip>>,
    /// the colour each frame of an animation puts on the whole fighter (`entity_gen::take_frame_tints`)
    pub tints: &'a BTreeMap<String, Vec<Option<[f64; 6]>>>,
    pub facts: &'a compile::facts::Facts,
    /// what the shots of the powers it takes ask of the one that fires them
    pub power_asks: &'a BTreeSet<String>,
}

/// the animations the engine links at the same frame, each way: what its animation stats give a
/// link-frames land or leave type, and the animation it links to
pub fn frame_links(stats: &str) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for line in stats.lines() {
        let (Some(o), Some(c)) = (line.find('{'), line.rfind('}')) else { continue };
        let Some(name) = line[..o].trim().strip_suffix(':').map(str::trim) else { continue };
        let props: BTreeMap<&str, &str> = line[o + 1..c].split(',').filter_map(|p| p.split_once(':')).map(|(k, v)| (k.trim(), v.trim().trim_matches('"'))).collect();
        for (kind, to) in [("landType", "landAnimation"), ("leaveGroundType", "leaveGroundAnimation")] {
            if props.get(kind).is_some_and(|t| t.ends_with(".LINK_FRAMES")) {
                if let Some(a) = props.get(to) { out.insert((name.to_string(), a.to_string())); out.insert((a.to_string(), name.to_string())); }
            }
        }
    }
    out
}

pub(super) fn plain(v: &Value) -> Option<String> {
    match v {
        Value::Num(n) => Some(num(*n)),
        Value::Bool(b) => Some(b.to_string()),
        Value::Str(s) => Some(compile::quote(s)),
        Value::Null => Some("null".into()),
        _ => None,
    }
}

/// every animation that shows a label of a clip, by the clip's class: (animation, label, whether
/// the label is the animation's first frame)
pub fn stance_labels(model: &SourceModel, pieces: &[Piece]) -> BTreeMap<String, Vec<(String, String, bool)>> {
    let mut out: BTreeMap<String, Vec<(String, String, bool)>> = BTreeMap::new();
    // (a piece cut under another label's name still shows the clip's own frames: its own first)
    let mut own: Vec<&Piece> = pieces.iter().filter(|p| p.head == 0).collect();
    own.sort_by_key(|p| p.borrowed);
    let syms: BTreeSet<u16> = own.iter().map(|p| p.sym).collect();
    for sym in syms {
        let Some(c) = model.class_of(sym) else { continue };
        let Some(sprite) = model.sprites.get(&sym) else { continue };
        let mine: Vec<&&Piece> = own.iter().filter(|p| p.sym == sym).collect();
        for (f0, label) in &sprite.labels {
            let f = *f0 as u32 + 1;
            let mut hit = false;
            for p in mine.iter().filter(|p| f >= p.from && f < p.from + p.frames) {
                out.entry(c.name.clone()).or_default().push((p.fm_name.clone(), label.clone(), f == p.from));
                hit = true;
            }
            // (a label between two of its animations: the clip plays on from it into the next)
            if !hit {
                if let Some(next) = mine.iter().filter(|p| p.from > f).min_by_key(|p| p.from) {
                    out.entry(c.name.clone()).or_default().push((next.fm_name.clone(), label.clone(), true));
                }
            }
        }
    }
    out
}

/// the clip frames each animation shows (its first, how many), by the clip's class
pub fn clip_frames_of(model: &SourceModel, pieces: &[Piece]) -> BTreeMap<String, Vec<(String, u32, u32)>> {
    let mut frames_of: BTreeMap<String, Vec<(String, u32, u32)>> = BTreeMap::new();
    let mut shown: Vec<&Piece> = pieces.iter().filter(|p| p.head == 0).collect();
    shown.sort_by_key(|p| p.borrowed);
    for p in shown {
        if let Some(c) = model.class_of(p.sym) { frames_of.entry(c.name.clone()).or_default().push((p.fm_name.clone(), p.from, p.frames)); }
    }
    frames_of
}

/// its costumes' colours from the palettes the conversion writes: the colours its art is drawn in
/// (in the source's order) and, per costume in the engine's order, what each turns into
pub fn palette_of(text: &str) -> Option<(Vec<u32>, Vec<Vec<u32>>)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let hex = |e: &serde_json::Value, k: &str| e.get(k).and_then(|s| s.as_str()).and_then(|s| u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok());
    let colors: Vec<u32> = v.get("colors")?.as_array()?.iter().filter_map(|e| hex(e, "color")).collect();
    let maps: Vec<Vec<u32>> = v.get("maps")?.as_array()?.iter().map(|m| {
        m.get("colors").and_then(|c| c.as_array()).map(|cs| cs.iter().filter_map(|e| hex(e, "targetColor")).collect()).unwrap_or_default()
    }).collect();
    (!colors.is_empty()).then_some((colors, maps))
}

/// its parts' art as effect animations (a jump of one by frame plays them as an effect's): the
/// whole timeline first, then each label's cut of it
fn part_pieces(parts: &[crate::entity_gen::ProjectilePartData]) -> Vec<(String, String, u32, u32)> {
    let mut out = Vec::new();
    for p in parts {
        let total = p.frame_count.max(1) as u32;
        out.push((p.anim.clone(), p.anim.clone(), 1, total));
        for (i, (label, at)) in p.labels.iter().enumerate() {
            let end = p.labels.get(i + 1).map(|(_, f)| *f as u32).unwrap_or(total + 1);
            out.push((p.anim.clone(), format!("{}_{}", p.anim, crate::haxe_gen::label_ident(label)), *at as u32, end.saturating_sub(*at as u32).max(1)));
        }
    }
    out
}

/// its parts, by name, as each animation places them (one with no art of its own shows nothing);
/// an animation cut into pieces (a smash's start, charge and attack) places them in each piece
fn shown_parts(placements: &[crate::entity_gen::PartPlacement], pieces: &[Piece], anim_of: &BTreeMap<String, String>) -> Vec<native::Part> {
    let mut by: BTreeMap<String, native::Part> = BTreeMap::new();
    for pl in placements.iter().filter(|p| !p.art.is_empty()) {
        let e = by.entry(pl.name.clone()).or_insert_with(|| native::Part { name: pl.name.clone(), placed: Vec::new() });
        let m = &pl.matrix;
        let mut shown: Vec<String> = Vec::new();
        if !pieces.iter().any(|p| p.fm_name == pl.fm_anim) {
            for (label, _) in anim_of.iter().filter(|(_, a)| **a == pl.fm_anim) {
                for p in pieces.iter().filter(|p| p.label == *label) { if !shown.contains(&p.fm_name) { shown.push(p.fm_name.clone()); } }
            }
        }
        if shown.is_empty() { shown.push(pl.fm_anim.clone()); }
        for a in shown {
            // (a moving one's track, by the frames of its clip this animation shows)
            let track: Vec<[f64; 6]> = match pieces.iter().find(|p| p.fm_name == a) {
                Some(p) if !pl.track.is_empty() => (0..(p.frames + p.head) as usize).map(|k| {
                    let at = if k < p.frames as usize { p.from as usize - 1 + k } else { k - p.frames as usize };
                    pl.track[at.min(pl.track.len() - 1)]
                }).collect(),
                _ => pl.track.clone(),
            };
            e.placed.push((a, pl.art.clone(), m.tx, m.ty, m.rotation, m.sx, m.sy, track));
        }
    }
    by.into_values().collect()
}

impl Fighting<'_> {
    /// an effect by its name, as the stats it is made with (its art and animation), and the frame
    /// one that takes itself off is gone by
    pub fn effect_made(&self, name: &str) -> Option<(String, Option<u32>)> {
        if let Some((_, c)) = crate::mappings::api_commands().global_vfx_map.iter().find(|(g, _)| g.as_str() == name) {
            return Some((format!("spriteContent: \"global::vfx.vfx\", animation: GlobalVfx.{c}"), None));
        }
        let ps = self.effects.get(name)?;
        let p = ps.iter().find(|p| p.from == 1)?;
        // (one whose clip's own frames turn it is kept playing, and its code done for it: `effect_code`)
        if super::effect_code(self.model, ps).is_some() && super::plays_once(self.model, p).is_none() {
            return Some((format!("spriteContent: self.getResource().getContent({}), animation: {}, loop: true", compile::quote(name), compile::quote(&p.fm_name)), None));
        }
        let gone = if ps.len() == 1 && (p.sym == 0 || self.model.class_of(p.sym).is_none()) { None } else { super::plays_once(self.model, p)? };
        Some((format!("spriteContent: self.getResource().getContent({}), animation: {}", compile::quote(name), compile::quote(&p.fm_name)), gone))
    }
}

/// the sounds these boxes' hits make that are the package's own (`own`)
pub(super) fn hit_sounds(boxes: &[&Value], own: &dyn Fn(&str) -> bool) -> Vec<String> {
    let t = &crate::mappings::character_hitbox_stats().named;
    let ids: BTreeSet<String> = boxes.iter().flat_map(|b| t.iter().filter(|n| n.what == crate::mappings::Named::Sound).filter_map(|n| b.get(&n.ssf2_key)?.str()).chain(b.get("meteorSFX").and_then(|v| v.str())))
        .filter(|s| !s.is_empty() && own(s)).map(String::from).collect();
    ids.into_iter().collect()
}

/// what a box's hit is heard and seen as, as its fields (`hitbox_stats.jsonc` `named`): none where the
/// box names none. a sound (`heard`) or an effect (`own`) is the package's own: one of the game's is
/// left to this engine's own
pub(super) fn hit_named(b: &Value, heard: &[String], own: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    crate::mappings::character_hitbox_stats().named.iter().filter_map(|n| {
        let of = match (b.get(&n.ssf2_key).and_then(|v| v.str()).filter(|s| !s.is_empty()), n.what) {
            (Some(s), crate::mappings::Named::Sound) => heard.iter().any(|x| x == s).then(|| format!("self.getResource().getContent({})", compile::quote(s)))?,
            (Some(s), crate::mappings::Named::Effect) => own(s)?,
            (None, _) => "\"#n/a\"".into(),
        };
        Some(format!("{}: {of}", n.fm_field))
    }).collect()
}

/// The fighter's code written natively, or why it cannot be yet (every reason, when `all`).
fn written<'a>(f: &Fighting<'a>, all: bool) -> Result<(native::Written, Parts<'a>), Vec<String>> {
    let parts = parts(f.model, f.runtime, f.fighter).map_err(|e| vec![e])?;
    let mut jumps = label_jumps(f.model, f.pieces);
    // (whether the attacks each clip shows leave their boxes' freezes unstated)
    let unstated = |a: &Value, key: &str| a.get("attackBoxes").map(|b| b.entries().to_vec()).unwrap_or_default().iter()
        .all(|(_, bx)| match bx.get(key) { Some(Value::Num(n)) => *n < 0.0 || *n == 255.0, None => true, _ => false });
    for (class, j) in jumps.iter_mut() {
        // (every attack the clip shows, a jab's too, whose clip is cut into animations of other names)
        j.shield = f.pieces.iter().filter(|p| f.model.class_of(p.sym).is_some_and(|c| c.name == *class)).filter_map(|p| f.fighter.attacks.get(&p.label)).flat_map(compile::shield_stated).collect();
        let attacks: Vec<&Value> = f.pieces.iter().filter(|p| j.anims.contains(&p.fm_name)).filter_map(|p| f.fighter.attacks.get(&p.label)).collect();
        if attacks.is_empty() { continue }
        j.freeze_unstated = (attacks.iter().all(|a| unstated(a, "hitStun")), attacks.iter().all(|a| unstated(a, "selfHitStun")));
    }
    let labels = stance_labels(f.model, f.pieces);
    let frames_of = clip_frames_of(f.model, f.pieces);
    let declares = |k: &str| -> Option<String> { f.fighter.stats.get(k).and_then(plain) };
    let no_stat = |_: &str| -> Option<(String, String)> { None };
    let model = f.model;
    let made = |name: &str| f.effect_made(name);
    let fired = |name: &str| -> Option<(String, [f64; 4], Option<String>)> {
        let key = f.entities.get(name).or_else(|| f.entity_keys.get(name))?;
        // (an enemy made by its class declares no launch)
        let Some(decl) = f.fighter.projectiles.get(name) else { return Some((crate::projectile_gen::projectile_content_id(key), [0.0; 4], None)) };
        let n = |ks: &[&str]| ks.iter().find_map(|k| match decl.get(k) { Some(Value::Num(v)) => Some(*v), _ => None }).unwrap_or(0.0);
        Some((crate::projectile_gen::projectile_content_id(key),
              [n(&["xoffset", "xOffset", "x_offset"]), n(&["yoffset", "yOffset", "y_offset"]), n(&["xspeed", "xSpeed", "x_speed"]), n(&["yspeed", "ySpeed", "y_speed"])],
              super::fired_record(&super::Decls::of(f.fighter), f.entities, name)))
    };
    let pkg = compile::Package::new(f.model, f.runtime);
    let stores = |n: &str| pkg.stored.contains(n);
    let anims: Vec<(String, String)> = f.pieces.iter().map(|p| (p.fm_name.clone(), p.label.clone())).collect();
    let switches = BTreeMap::new();
    let root_anim = |l: &str| f.anim_of.get(l).cloned();
    let stat = |k: &str| match f.fighter.stats.get(k) { Some(Value::Num(n)) => *n, _ => 0.0 };
    let start = stat("accel_start") * stat("norm_xSpeed") * f.units.speed;
    let mut clips: Vec<(String, u16, u32, u32)> = f.pieces.iter().filter(|p| p.head == 0).map(|p| (p.fm_name.clone(), p.sym, p.from, p.frames)).collect();
    clips.sort();
    let own_sound = |s: &str| model.classes.contains_key(s);
    let object = native::Object {
        model, itself: parts.itself, classes: parts.classes.clone(), jumps: &jumps, runtime: f.runtime, declared: &declares, switches: &switches,
        owner_stat: &no_stat, effect: &made, own_sound: &own_sound, owner_anims: &anims, fired: &fired, owner_declares: &declares, owner_stores: &stores,
        root: parts.root, size: f.units.size, speed: f.units.speed, accel: f.units.accel, fighter: true, item: false, stage: false, clip_parts: BTreeMap::new(), made_objects: BTreeMap::new(), particles: BTreeMap::new(), clip_bounds: BTreeMap::new(),
        root_anim: &root_anim, walk_start: Some(start), stance_labels: &labels, clip_frames: &frames_of, frame_links: f.frame_links, anim_clips: &clips, owner_native: false,
        effect_names: f.effects.keys().cloned().chain(crate::mappings::api_commands().global_vfx_map.keys().cloned()).collect(),
        effect_pieces: f.effects.iter().flat_map(|(n, ps)| ps.iter().map(move |p| (n.clone(), p.fm_name.clone(), p.from, p.frames)))
            .chain(part_pieces(f.parts))
            .chain(f.effect_inners.iter().flat_map(|(n, cs)| cs.iter().map(move |c| (format!("{n}/{}", c.name), c.art.clone(), 1, c.frames.max(1))))).collect(),
        parts: shown_parts(f.part_placements, f.pieces, f.anim_of),
        content: f.content.to_string(),
        palette: f.palette.clone(),
        effect_inners: f.effect_inners.clone(),
        effect_code: f.effects.iter().filter_map(|(n, ps)| {
            let p = ps.iter().find(|p| p.from == 1)?;
            if super::plays_once(model, p).is_some() { return None }
            super::effect_code(model, ps).map(|c| (n.clone(), c))
        }).collect(),
        instance: None, origin: (0.0, 0.0), power_record: power_of(f).is_some(), own_parts: Vec::new(), nested: Vec::new(), shots: Vec::new(), shares: shares(f), shot_stats: f.fighter.projectiles.entries().iter().map(|(n, d)| (n.clone(), d.entries().iter().filter_map(|(k, v)| plain(v).map(|v| (k.clone(), v))).collect())).collect(), facts: f.facts,
    };
    // (`all`: every statement it has no plain form for, as reasons, for the census)
    if all {
        let why = native::census(&object);
        if !why.is_empty() { return Err(why) }
    }
    let w = native::write(&object).map_err(|e| vec![e])?;
    Ok((w, parts))
}

/// every reason the fighter's code is not written natively yet
pub fn census(f: &Fighting) -> Vec<String> {
    match written(f, true) { Ok(_) => Vec::new(), Err(e) => e }
}

/// The fighter's script, written as Fraymakers code, with its entity's keyframes calling its
/// frames; or every reason it cannot be written.
pub fn write(char_dir: &Path, char_pascal: &str, title: &str, f: &Fighting, first_frame: &BTreeMap<String, String>, stat_code: &[String])
    -> Result<(String, BTreeSet<String>, BTreeMap<String, String>, BoxMeta), Vec<String>> {
    let (w, parts) = written(f, false)?;
    let rt = f.runtime;
    let skeleton = rt.native_files.get("fighter").ok_or_else(|| vec!["runtime/native/fighter.hx is missing".to_string()])?;
    let one = |e: String| vec![e];

    let code_text = stat_code.join("\n");

    // the rules every fighter is played by, and what its code calls of them
    let mut blocks: BTreeSet<String> = w.blocks.clone();
    let truthy = |v: Option<&Value>| matches!(v, Some(Value::Bool(true))) || matches!(v, Some(Value::Num(n)) if *n != 0.0) || matches!(v, Some(Value::Str(s)) if !s.is_empty());
    blocks.remove("refresh");
    // (what a box its attacks or its code states asks of the one it hits)
    let boxes_state = |k: &str| w.box_meta.iter().any(|(_, _, m)| m == k) || f.fighter.attacks.entries().iter().any(|(_, a)| a.get("attackBoxes").is_some_and(|b| b.entries().iter().any(|(_, b)| truthy(b.get(k)) || (k == "poison" && matches!(b.get(k), Some(Value::Num(n)) if *n > 0.0)))));
    let throws = boxes_state("bypassGrabbed") || boxes_state("bypassNonGrabbed");
    for (b, on) in [("throw_boxes", throws), ("air_boxes", boxes_state("onlyAffectsAir") || boxes_state("onlyAffectsGround")), ("turning_boxes", boxes_state("reverse_character")), ("poison_boxes", boxes_state("poison")), ("shake_boxes", boxes_state("camShake")), ("meteor_boxes", w.box_meta.iter().any(|(_, _, m)| m == "meteorSFX") || f.fighter.attacks.entries().iter().filter_map(|(_, a)| a.get("attackBoxes")).any(|b| b.entries().iter().any(|(_, b)| b.get("meteorSFX").and_then(|v| v.str()).is_some_and(|s| f.model.classes.contains_key(s)))))] { if on { blocks.insert(b.into()); } }
    // (a direction below 0, stated or written by its code, is worked out as the box lands)
    if f.fighter.attacks.entries().iter().any(|(_, a)| a.get("attackBoxes").is_some_and(|b| b.entries().iter().any(|(_, b)| matches!(b.get("direction"), Some(Value::Num(n)) if *n < 0.0))))
        || w.functions.iter().chain(w.frames.values()).any(|t| crate::re!(r"updateHitboxStats\([^\n]*\bangle: -\d").is_match(t)) { blocks.insert("aimed_boxes".into()); }
    if w.functions.iter().chain(w.frames.values()).chain(w.start.iter()).any(|t| t.contains("startNamed(")) { blocks.insert("start_named".into()); }
    if !f.tints.is_empty() { blocks.insert("frame_tint".into()); }
    // the attack a rocket rides in: the one whose clip has a `rocket` frame to start it at (its air
    // one where it has two)
    // (by the animations that show it: the attack is the one its label table says the animation
    // is, as an air piece of a clip it shares carries the clip's label)
    let mut rocketing: Vec<String> = f.pieces.iter().filter(|p| f.model.sprites.get(&p.sym).is_some_and(|sp| sp.labels.iter().any(|(_, l)| l == "rocket")))
        .filter_map(|p| f.anim_of.iter().find(|(_, a)| **a == p.fm_name).map(|(l, _)| l.clone()).or_else(|| (!p.label.is_empty()).then(|| p.label.clone()))).collect();
    rocketing.sort_by_key(|l| (!l.ends_with("_air"), l.to_string()));
    rocketing.dedup();
    let rocket = rocketing.first().map(|l| compile::quote(l));
    let rocket = rocket.filter(|_| ["rocketFighter", "rocketCharacter"].iter().any(|c| f.facts.calls.contains(*c)));
    if rocket.is_some() { blocks.insert("rocket".into()); }
    let mut functions = w.functions.clone();
    let order = ["pressed", "throw_boxes", "air_boxes", "turning_boxes", "aimed_boxes", "poison_boxes", "shake_boxes", "meteor_boxes", "walk_hold", "rocket", "start_named", "floor_hold", "effects", "items", "actions", "place_effect", "tint", "frame_tint", "tick_end", "last_used", "smash_timer", "char_stats", "ledges", "home", "own_floor", "nearest", "ground_test", "recover", "copy_power", "autolink", "move_listeners"];
    for b in order.iter().filter(|b| blocks.contains(**b)) {
        let words: Vec<(&str, String)> = match *b {
            "items" => vec![("POWER_ITEM", if blocks.contains("copy_power") { "powerItem(name)" } else { "null" }.to_string()),
                ("ITEM_NAMES", format!("[{}]", f.fighter.items.entries().iter().filter(|(n, _)| f.entities.get(n).is_some()).map(|(n, _)| compile::quote(n)).collect::<Vec<_>>().join(", ")))],
            "pressed" => {
                let read = |k: &&&str| { let t = format!(".{k}"); w.functions.iter().chain(w.frames.values()).chain(w.start.iter()).any(|c| c.match_indices(&t).any(|(i, _)| !c[i + t.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))) };
                vec![("KEYS", format!("{{ {} }}", ["UP", "DOWN", "LEFT", "RIGHT", "ATTACK", "SPECIAL", "GRAB", "SHIELD", "JUMP", "JUMP2", "JUMP3", "DASH", "EMOTE", "START", "TAP_JUMP"].iter().filter(read).map(|k| format!("{k}: now.{k} || was.{k}")).collect::<Vec<_>>().join(", ")))]
            }
            "ledges" | "own_floor" | "ground_test" => vec![("SIZE", num(f.units.size))],
            "copy_power" => {
                // (the move that swallows, read from the clip whose code takes the power)
                let m = copy_move(f);
                let field = |c: &str, n: &str| w.field_ids.get(&(c.to_string(), n.to_string())).cloned();
                let q = |v: Option<&String>| v.map(|t| compile::quote(t)).unwrap_or_else(|| "null".into());
                let moves = m.as_ref().map(|m| m.moves.iter().map(|x| compile::quote(x)).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                vec![("SIZE", num(f.units.size)), ("SPEED", num(f.units.speed)), ("COPY_MOVES", format!("[{moves}]")),
                     ("SWALLOW", q(m.as_ref().map(|m| &m.swallow))), ("SPIT_IT", m.as_ref().and_then(|m| m.spit.as_ref()).map(|s| format!("stanceJump({})", compile::quote(&s.0))).unwrap_or_default()),
                     ("SPIT_AT", m.as_ref().and_then(|m| m.spit.as_ref()).map_or(0, |s| s.1).to_string()),
                     ("SPIT_NEXT", if m.as_ref().is_some_and(|m| m.spit.is_some()) { "fullNext.set(\"spitting\")" } else { "letOut(foe, true)" }.to_string()),
                     ("SUCKING", q(m.as_ref().and_then(|m| m.sucking.as_ref()))), ("SUCKING_FIELD", m.as_ref().and_then(|m| field(&m.class, "xframe")).unwrap_or_else(|| "{ get: function() { return null; } }".into())),
                     ("POWER_FIELD", m.as_ref().and_then(|m| field(&m.class, &m.field)).unwrap_or_else(|| "{ set: function(v) {} }".into())),
                     ("COPY_START", m.as_ref().and_then(|m| m.moves.first()).and_then(|l| f.anim_of.get(l)).map(|a| native::attack_start(a)).unwrap_or_else(|| "return".into())),
                     ("STRIKE_FRAMES", strike_frames(&char_dir.join(format!("library/entities/{char_pascal}.entity")))),
                     // (the hats its package carries for the powers it takes, `hat_<power>`: by the
                     // name in lower case, the effect, its first animation)
                     ("HATS", format!("[{}]", f.effects.iter().filter(|(n, ps)| n.to_lowercase().starts_with(POWER_HAT) && !ps.is_empty())
                        .map(|(n, ps)| format!("[{}, {}, {}]", compile::quote(&n.to_lowercase()), compile::quote(n), compile::quote(&ps[0].fm_name))).collect::<Vec<_>>().join(", ")))]
            }
            "start_named" => vec![("NONE", if blocks.contains("copy_power") { "borrowedMove(label)".to_string() } else { "return".into() })],
            "home" => vec![("SPEED", num(f.units.speed))],
            "autolink" => vec![("SIZE", num(f.units.size)), ("SPEED", num(f.units.speed)), ("ACCEL", num(f.units.accel))],
            "rocket" => vec![("ATTACK", rocket.as_ref().and_then(|r| f.anim_of.get(r.trim_matches('"'))).map(|a| compile::quote(a)).unwrap_or_else(|| "null".into())), ("SPEED", num(f.units.speed)),
                ("BLOCKED", native::state_tests(rt, "self", &[10, 13, 14, 15, 19, 20])), ("ATTACKING", native::state_tests(rt, "self", &[9])),
                ("STOPS", native::state_tests(rt, "self", &[22, 16, 18]))],
            _ => Vec::new(),
        };
        // (a fighter that takes powers plays a power's own move where it has no animation for it)
        // (a throw's box with no effect hits the one held and keeps hold of it)
        let loose = *b == "throw_boxes" && (w.box_meta.iter().any(|(_, _, k)| k == "hasEffect") || f.fighter.attacks.entries().iter().any(|(_, a)| a.get("attackBoxes").is_some_and(|b| b.entries().iter().any(|(_, b)| truthy(b.get("bypassNonGrabbed")) && matches!(b.get("hasEffect"), Some(Value::Bool(false)))))));
        let cases: Vec<String> = if *b == "items" {
            f.fighter.items.entries().iter().filter_map(|(n, _)| f.entities.get(n).map(|k| format!("case {}: return match.createCustomGameObject(self.getResource().getContent({}), self);", compile::quote(n), compile::quote(&crate::projectile_gen::projectile_content_id(k))))).collect()
        } else if *b == "start_named" { f.anim_of.iter().filter(|(l, a)| l != a).map(|(l, a)| format!("case {}: anim = {};", compile::quote(l), compile::quote(a))).collect() 
        } else if *b == "copy_power" { stat_code.iter().any(|l| l.contains(" emptyCharge(")).then(|| "emptyCharge();".to_string()).into_iter().collect()
        } else if loose { vec!["else if (held && stats.metadata.hasEffect == false) { stats.baseKnockback = 0; stats.knockbackGrowth = 0; }".into()] } else { Vec::new() };
        let mut block = native::helper(rt, "fighter_rules", b, "", &words, &cases).map_err(one)?;
        if *b == "actions" {
            let heard = w.functions.iter().chain(w.frames.values()).chain(w.start.iter()).any(|t| t.contains("attackEnabledHeard"));
            block = block.lines().filter(|l| heard || !l.contains("/*heard*/")).map(|l| l.replace(" /*heard*/", "")).collect::<Vec<_>>().join("\n");
        }
        functions.push(format!("// ---- {b}\n{block}"));
    }
    // (the colours its frames put on it, where its own code has not brought `tintOn` in already)
    if blocks.contains("frame_tint") && !functions.iter().any(|f| f.contains(" tintOn(t, was, ct) {")) { functions.push(native::helper(rt, "utils", "tintOn", "tintOn", &[], &[]).map_err(one)?); }
    // (one that takes powers draws a power's move in poses of its own, `poses`)
    if blocks.contains("copy_power") { functions.push(format!("// ---- poses\n{}", native::helper(rt, "utils", "poses", "", &[], &[]).map_err(one)?)); }
    // the tables the rules read: the attack each animation is, and what each attack declares
    let attacks = &f.fighter.attacks;
    let table = |key: &str, lines: &[String]| native::helper(rt, "fighter_tables", key, "", &[], lines).map_err(|e| vec![e]);
    let mut cases: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in f.pieces { if !p.label.is_empty() && attacks.get(&p.label).is_some() { cases.entry(p.label.clone()).or_default().push(compile::quote(&p.fm_name)); } }
    let keys: BTreeSet<String> = w.stat_keys.iter().filter(|k| !k.contains(':') && !k.ends_with('*')).cloned().collect();
    // (and what a box declares that this engine keeps no field for, which its code may read back)
    // (with every box stat this engine has no field for, `hitbox_stats.jsonc` `no_counterpart`)
    let box_keys = box_meta_keys(f.facts);
    // (each animation carries what the source says of it as its metadata: the label it shows, the
    // class of its clip, the labels inside it; an attack's, the attack, what it declares that this
    // engine has no stat for, and its boxes' by the source's box number)
    let mut fields_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in f.pieces {
        if fields_of.contains_key(&p.fm_name) { continue }
        let mut fs = Vec::new();
        if !p.label.is_empty() { fs.push(format!("label: {}", compile::quote(&p.label))); }
        if let Some(c) = f.model.class_of(p.sym) { fs.push(format!("clip: {}", compile::quote(&c.name))); }
        if let Some((before, inside)) = clip_label_data(f.model, p) {
            fs.push(format!("clipLabel: {}", before.map(|b| compile::quote(&b)).unwrap_or_else(|| "null".into())));
            if !inside.is_empty() { fs.push(format!("clipLabels: [{}]", inside.iter().map(|(k, l)| format!("[{k}, {}]", compile::quote(l))).collect::<Vec<_>>().join(", "))); }
        }
        fields_of.insert(p.fm_name.clone(), fs);
    }
    let mut meta: BTreeMap<String, String> = BTreeMap::new();
    let mut boxes = BoxMeta::default();
    // (what each box's hit is heard and seen as)
    let shown_boxes: Vec<&Value> = attacks.entries().iter().filter(|(l, _)| cases.contains_key(l)).filter_map(|(_, a)| a.get("attackBoxes")).flat_map(|b| b.entries().iter().map(|(_, b)| b)).collect();
    let own_sound = |s: &str| f.model.classes.contains_key(s);
    let heard = if crate::kept::on() { Vec::new() } else { hit_sounds(&shown_boxes, &own_sound) };
    let own = |n: &str| { f.model.classes.get(n)?; native::hit_effect(&f.effect_made(n)?.0) };
    for (label, a) in attacks.entries() {
        let Some(anims) = cases.get(label) else { continue };
        // (a sound numbered as it runs reads any of the attack's numbered ones)
        let mut ks: BTreeSet<String> = keys.clone();
        for pre in ["attackSound", "attackVoice"] {
            if w.stat_keys.contains(&format!("{pre}*")) { ks.extend(a.entries().iter().map(|(k, _)| k.clone()).filter(|k| k.starts_with(pre) && k.ends_with("_id"))); }
        }
        let mut fields = vec![format!("attack: {}", compile::quote(label))];
        fields.extend(ks.iter().filter(|k| compile::ident(k) == **k).filter_map(|k| a.get(k).and_then(plain).filter(|v| v != "null").map(|v| format!("{k}: {v}"))));
        // (each box's own metadata: what it declares that this engine has no stat for, and a key its
        // attack's code changes, which the engine merges there and its animations put back as they start)
        let mut per: BTreeMap<u32, String> = BTreeMap::new();
        let mut named: BTreeMap<u32, String> = BTreeMap::new();
        let mut back: Vec<String> = Vec::new();
        for (bn, b) in a.get("attackBoxes").map(|b| b.entries().to_vec()).unwrap_or_default() {
            let i = if bn == "attackBox" { 1 } else { match bn.strip_prefix("attackBox").and_then(|n| n.parse::<u32>().ok()) { Some(n) => n, None => continue } };
            let declared = |k: &String| b.get(k).filter(|v| k != "meteorSFX" || v.str().is_some_and(own_sound)).and_then(plain).filter(|v| v != "null");
            let st: Vec<String> = box_keys.iter().filter_map(|k| declared(k).map(|v| format!("{k}: {v}"))).collect();
            // (what a clip's code changes, while the attack shows that clip; its own class's, any attack)
            let changed: BTreeSet<&String> = w.box_meta.iter().filter(|(c, n, _)| (*n == i || *n == 0) && {
                let mut shown = f.pieces.iter().filter(|p| f.model.class_of(p.sym).is_some_and(|k| k.name == *c)).peekable();
                shown.peek().is_none() || shown.any(|p| p.label == *label)
            }).map(|(_, _, k)| k).collect();
            let put: Vec<String> = changed.iter().map(|k| format!("{k}: {}", declared(k).unwrap_or_else(|| "null".into()))).collect();
            let mut all = st.clone();
            all.extend(put.iter().filter(|p| !st.contains(p)).cloned());
            if !all.is_empty() { per.insert(i, format!("{{ {} }}", all.join(", "))); }
            if !crate::kept::on() { named.insert(i, hit_named(&b, &heard, &own).join(", ")); }
            if !put.is_empty() { back.push(format!("if (self.getHitboxStats({}) != null) self.getHitboxStats({}).updateMetadata({{ {} }});", i - 1, i - 1, put.join(", "))); }
        }
        for anim in anims {
            let anim = anim.trim_matches('"').to_string();
            if !per.is_empty() { boxes.metadata.insert(anim.clone(), per.clone()); }
            boxes.named.insert(anim.clone(), named.clone());
            if !back.is_empty() { boxes.reset.insert(anim, back.join("\n")); }
        }
        for anim in anims {
            let own = fields_of.remove(anim.trim_matches('"')).unwrap_or_default();
            let all: Vec<String> = own.into_iter().chain(fields.iter().cloned()).collect();
            meta.insert(anim.trim_matches('"').to_string(), format!("{{ {} }}", all.join(", ")));
        }
    }
    for (anim, fs) in fields_of { if !fs.is_empty() { meta.insert(anim, format!("{{ {} }}", fs.join(", "))); } }
    // what other objects' code asks of its clips' fields: each published under its name, one several
    // of its clips keep as the one of the clip it shows
    let mut asked: Vec<String> = Vec::new();
    let mut by_field: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for ((class, field), id) in &w.field_ids { if f.facts.gets.contains(field) || f.facts.sets.contains(field) { by_field.entry(field).or_default().push((class, id)); } }
    for (field, of) in &by_field {
        let ids: BTreeSet<&str> = of.iter().map(|(_, id)| *id).collect();
        let name = compile::ident(field);
        if let (1, Some(id)) = (ids.len(), ids.first()) { asked.push(format!("self.exports.{name} = {id}; /*asked*/")); continue }
        let cases: Vec<String> = ids.iter().map(|id| format!("\t\tcase {}: return {id};", of.iter().filter(|(_, i)| i == id).map(|(c, _)| compile::quote(c)).collect::<Vec<_>>().join(", "))).collect();
        functions.push(format!("// the {name} of the clip it shows\nfunction {name}Shown() {{\n\tswitch (self.getAnimationStatsMetadata().clip) {{\n{}\n\t}}\n\treturn {};\n}}", cases.join("\n"), ids.first().unwrap_or(&"null")));
        asked.push(format!("self.exports.{name} = {{ get: function() {{ return {name}Shown().get(); }}, set: function(v) {{ {name}Shown().set(v); }} }}; /*asked*/"));
    }
    // (a clip class with nothing to run here, whose frames only set its fields to plain values: each
    // field is what the frame of the label it shows set it to, as another object's code reads it)
    if let Some(rc) = f.model.class_of(parts.root).filter(|c| !w.field_ids.keys().any(|(k, _)| k == &c.name)) {
        for (field, by_label) in root_fields(f.model, rc, parts.root) {
            if !f.facts.gets.contains(&field) || by_field.contains_key(field.as_str()) { continue }
            // (a field each frame sets to its own label is the label)
            let labels: BTreeSet<&str> = f.model.sprites.get(&parts.root).map(|sp| sp.labels.iter().map(|(_, l)| l.as_str()).collect()).unwrap_or_default();
            let get = if by_label.iter().all(|(l, v)| *v == compile::quote(l)) && labels.iter().all(|l| by_label.iter().any(|(b, _)| b == l)) {
                "return self.getAnimationStatsMetadata().label;".to_string()
            } else {
                let cases: Vec<String> = by_label.iter().map(|(l, v)| format!("case {}: return {v};", compile::quote(l))).collect();
                format!("switch (self.getAnimationStatsMetadata().label) {{ {} }} return null;", cases.join(" "))
            };
            asked.push(format!("self.exports.{} = {{ get: function() {{ {get} }} }}; /*asked*/", compile::ident(&field)));
        }
    }
    // (the label its clip is on, for its own code and for another object's that reads it)
    let read_by_others = native::reads_others_label(f.model);
    if read_by_others || code_text.contains("clipLabel(") || functions.iter().any(|t| t.contains("clipLabel(")) { functions.push(table("clip_label_meta", &[])?); }
    if !stat_code.is_empty() {
        functions.push(format!("// ---- its attacks' own rules\n{code_text}"));
    }

    let mut slots: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    slots.insert("fields", w.fields.clone());
    let mut functions_extra: Vec<String> = Vec::new();
    let mut publish = w.publish.clone();
    publish.extend(asked);
    if rocket.is_some() { publish.push("self.exports.rocket = rocketAsked;".into()); }
    // (one that takes powers and gives none lends no move: its own is the taking)
    let lends = power_of(f).is_some() || !blocks.contains("copy_power");
    publish.push(if lends { "self.exports.__moveCode = moveCode;" } else { "self.exports.__kirbyPower = { id: \"\" };" }.into());
    // the power it gives a fighter that swallows it, where it declares one: its name, its own
    // files, and what it declares there for that one to make (its projectiles, its items, and the
    // effects that play another animation than the usual)
    if let Some(power) = power_of(f) {
        let mut shots = Vec::new();
        let shared = shares(f);
        for (name, decl) in f.fighter.projectiles.entries() {
            let Some(key) = f.entities.get(name) else { continue };
            let n = |ks: &[&str]| ks.iter().find_map(|k| match decl.get(k) { Some(Value::Num(v)) => Some(*v), _ => None }).unwrap_or(0.0);
            // (one that shares its files with another is told its speed as it is fired)
            let speed = if shared.contains(name) { format!(", {}, {}", num(r4(n(&["xspeed", "xSpeed", "x_speed"]) * f.units.speed)), num(r4(n(&["yspeed", "ySpeed", "y_speed"]) * f.units.speed))) } else { String::new() };
            shots.push(format!("[{}, {}, {}, {}{speed}]", compile::quote(name), compile::quote(&crate::projectile_gen::projectile_content_id(key)),
                num(r4(n(&["xoffset", "xOffset", "x_offset"]) * f.units.size)), num(r4(n(&["yoffset", "yOffset", "y_offset"]) * f.units.size))));
        }
        let mut record = vec![format!("id: {}", compile::quote(&power)), "files: self.getResource()".to_string()];
        if !shots.is_empty() { record.push(format!("shots: [{}]", shots.join(", "))); }
        let items: Vec<String> = f.fighter.items.entries().iter().filter_map(|(n, _)| f.entities.get(n).map(|k| format!("[{}, {}]", compile::quote(n), compile::quote(&crate::projectile_gen::projectile_content_id(k))))).collect();
        if !items.is_empty() { record.push(format!("items: [{}]", items.join(", "))); }
        let arts: Vec<String> = f.effects.iter().filter_map(|(n, ps)| ps.iter().find(|p| p.from == 1).filter(|p| p.fm_name != "active").map(|p| format!("[{}, {}]", compile::quote(n), compile::quote(&p.fm_name)))).collect();
        if !arts.is_empty() { record.push(format!("arts: [{}]", arts.join(", "))); }
        let written: Vec<String> = functions.iter().flat_map(|t| compile::plain::functions(t)).map(|f| f.0).collect();
        if ["innerClip", "effectFrame"].iter().all(|n| written.iter().any(|w| w == n)) {
            functions_extra.push(native::helper(f.runtime, "fighter_rules", "kirby_power_inner", "", &[], &[]).map_err(|e| vec![e])?);
            record.push("effect: namedEffect".into());
            record.push("inner: powerInnerFor".into());
        }
        publish.push(format!("self.exports.__kirbyPower = {{ {} }};", record.join(", ")));
    }
    if read_by_others { publish.push("self.exports.clipLabel = clipLabel; /*asked*/".into()); }
    // (published for the shots of the powers it takes, which are in other projects: always)
    for l in publish.iter_mut() { if crate::re!(r"^self\.exports\.(\w+) =").captures(l).is_some_and(|c| f.power_asks.contains(&c[1])) { *l = l.replace(" /*asked*/", ""); } }
    slots.insert("publish", publish);
    functions.extend(functions_extra);
    slots.insert("functions", functions.join("\n\n").lines().map(String::from).collect());
    let connected = |b: &str, h: &str| blocks.contains(b).then(|| format!("self.addEventListener(GameObjectEvent.{}, {h}, {{ persistent: true }});", if matches!(b, "poison_boxes" | "shake_boxes" | "meteor_boxes") { "HIT_DEALT" } else { "HITBOX_CONNECTED" }));
    let mut start: Vec<String> = [connected("throw_boxes", "throwBoxConnected"), connected("air_boxes", "airBoxConnected"), connected("turning_boxes", "turnBoxConnected"), connected("aimed_boxes", "aimBoxConnected"), connected("poison_boxes", "poisonFoe"), connected("shake_boxes", "shakeBoxHit"), connected("meteor_boxes", "meteorBoxHit")].into_iter().flatten().collect();
    if blocks.contains("actions") { start.push("self.addEventListener(GameObjectEvent.LAND, actionsBack, { persistent: true });".into()); }
    slots.insert("start", start);
    slots.insert("own_start", w.start.clone());
    let mut update: Vec<String> = Vec::new();
    if blocks.contains("last_used") { update.push("usedFrame();".into()); }
    if blocks.contains("smash_timer") {
        update.push("var held = self.getHeldControls();".into());
        update.push("if (held.LEFT || held.RIGHT || held.UP || held.DOWN) stickHeld.inc(); else stickHeld.set(0);".into());
    }
    if blocks.contains("own_floor") { update.push("ownFloorFrame();".into()); }
    if blocks.contains("items") {
        publish_items(f, &mut slots);
    }
    if blocks.contains("copy_power") { update.push("powerFrame();".into()); }
    if blocks.contains("move_listeners") { update.push("dropMoveListeners();".into()); }
    // (last: the end of the frame, after everything else its update does)
    let tick_end = blocks.contains("tick_end");
    if blocks.contains("frame_links") {
        let block = native::helper(rt, "fighter_rules", "frame_links", "", &[], &[]).map_err(one)?;
        if let Some(fs) = slots.get_mut("functions") { fs.push(String::new()); fs.extend(block.lines().map(String::from)); }
        if let Some(st) = slots.get_mut("start") { st.push("listenForLinks();".into()); }
        update.push("linkFrame();".into());
    }
    update.extend(w.every_frame.iter().cloned());
    if blocks.contains("pressed") { update.push("keepPressed();".into()); }
    if blocks.contains("frame_tint") {
        if let Some(st) = slots.get_mut("start") {
            st.push("self.addEventListener(EntityEvent.STATE_CHANGE, function(e) { if (frameTintShown.get() != null && self.getAnimation() != frameTintIn.get()) frameTint(null); }, { persistent: true });".into());
        }
    }
    // (the source's air dodge: a shield press out of a jump or a fall. the engine's own is off in its stats)
    if f.pieces.iter().any(|p| p.fm_name == "airdodge") {
        update.push("// air dodge: a shield press out of a jump or a fall".into());
        update.push("var airborne = self.inState(CState.JUMP_IN) || self.inState(CState.JUMP_LOOP) || self.inState(CState.JUMP_OUT) || self.inState(CState.JUMP_MIDAIR) || self.inState(CState.FALL);".into());
        update.push("if (airborne && !self.isOnFloor() && self.getPressedControls().SHIELD) self.toState(CState.FALL_SPECIAL, \"airdodge\");".into());
    }
    if tick_end { update.push("tickEndFrame();".into()); }
    slots.insert("update", update);
    slots.insert("own_tick", w.tick.clone());
    let script = native::fill_slots(skeleton, &slots)
        .replace("{title}", title)
        .replace("\t// every second frame, the source's frame rate\n\tif (frames.get() % 2 == 1) {\n\t}\n", "")
        .replace("\nfunction onTeardown() {\n}\n", "");
    // (a jump of a clip record or a drawn body, where no code of its makes one)
    let script = ["clipGo", "bodyLabel"].iter().filter(|n| !script.contains(&format!("function {n}("))).fold(script.clone(), |s, n| crate::dyn_re(&format!(r"(?m)^(?:\t// [^\n]*\n)?\tif \(\w+ != null && [^\n]*\b{n}\([^\n]*return; \}}\n")).replace_all(&s, "").into_owned());
    if let Some(n) = native::declared_twice(&script) { if let Ok(p) = std::env::var("PEPTIDE_DUMP_TWICE") { let _ = std::fs::write(p, &script); } return Err(vec![format!("its script declares {n} twice")]) }

    // its entity: each frame with code calls it, and what each animation's attack declares runs on its first
    let entity = char_dir.join(format!("library/entities/{char_pascal}.entity"));
    let mut frames = w.frames.clone();
    for code in frames.values_mut() { *code = code.replace(native::FRAME_RETURN, "return;"); }
    walk_starts(f, &mut frames);
    let labels = stance_labels(f.model, f.pieces);
    // what its attacks' animations run on their first frame, with their clips' own values
    let field_ref = crate::re!(r"\{field:(\w+)\}");
    let mut first: BTreeMap<String, String> = first_frame.iter().map(|(anim, code)| {
        // (a field of the clip the animation shows: its container, or none where its code keeps none)
        let class = f.pieces.iter().find(|p| &p.fm_name == anim).and_then(|p| f.model.class_of(p.sym)).map(|c| c.name.clone()).unwrap_or_default();
        let code = field_ref.replace_all(code, |c: &regex::Captures| w.field_ids.get(&(class.clone(), c[1].to_string())).cloned().unwrap_or_else(|| "null".into())).to_string();
        // (a clip with no such value is told nothing)
        (anim.clone(), code.lines().filter(|l| !l.contains("watchCombo(null")).collect::<Vec<_>>().join("\n"))
    }).filter(|(_, c)| !c.is_empty()).collect();
    let mut script = script;
    let stat_names: Vec<String> = crate::re!(r"(?m)^(?:function|var) (\w+)").captures_iter(&code_text).map(|c| c[1].to_string()).collect();
    // (a frame that may run twice while what it started goes on: a label its clip is sent back to at
    // or before it, in the same animation or another the engine plays in one state)
    let sent: BTreeSet<(String, String)> = {
        let mark = crate::re!(r#"stanceJump\("([^"]*)"(?:, "([^"]*)")?\)"#);
        std::iter::once(&script).chain(frames.values()).flat_map(|t| mark.captures_iter(t).map(|c| (c[1].to_string(), c.get(2).map(|m| m.as_str().to_string()).unwrap_or_default())).collect::<Vec<_>>()).collect()
    };
    let by_number = std::iter::once(&script).chain(frames.values()).any(|t| t.contains("toClipFrame("));
    let piece_of = |sym: u16, n: u32| f.pieces.iter().find(|p| p.sym == sym && p.head == 0 && n >= p.from && n < p.from + p.frames).map(|p| p.fm_name.as_str()).unwrap_or("");
    let twice = |sym: u16, n: u32| -> bool {
        let Some(c) = f.model.class_of(sym) else { return true };
        let here = piece_of(sym, n);
        by_number || f.model.sprites.get(&sym).is_some_and(|sp| sp.labels.iter().any(|(at, l)| {
            let to = *at as u32 + 1;
            let there = piece_of(sym, to);
            to <= n && (here == there || (here.starts_with("special") && there.starts_with("special"))) && sent.iter().any(|(s, k)| s == l && (k.is_empty() || k.split('|').any(|k| k == c.name)))
        }))
    };
    let again: Vec<bool> = frames.keys().map(|(s, n)| twice(*s, *n)).chain(first.keys().map(|_| false)).collect();
    let decl_ids: BTreeSet<String> = w.frame_fields.values().flatten().filter_map(|d| d.split(".set(").next()).map(String::from).collect();
    let mut text = super::trim::Text { script: &mut script, frames: frames.values_mut().chain(first.values_mut()).collect() };
    text.notes();
    text.timers(&again);
    let unread = text.unread_values(&decl_ids);
    text.unused(&stat_names);
    drop(text);
    // a rate its code sets partway through keeps the count the attack began with: it starts where that comes round
    for ((sym, n), line, rate) in frames.iter().filter_map(|(at, c)| c.lines().find_map(|l| refresh_every(l).map(|r| (*at, l.to_string(), r)))).collect::<Vec<_>>() {
        let Some(p) = f.pieces.iter().find(|p| p.sym == sym && p.head == 0 && p.from == 1 && n <= p.frames) else { continue };
        let to = n + (rate - (n - 1) % rate) % rate;
        if to == n || to > p.frames || twice(sym, n) || (n + 1..=to).filter_map(|k| frames.get(&(sym, k))).any(|c| c.contains("refreshTimer.")) { continue }
        if let Some(c) = frames.get_mut(&(sym, n)) { *c = c.lines().filter(|l| *l != line).collect::<Vec<_>>().join("\n"); }
        let e = frames.entry((sym, to)).or_default();
        *e = format!("self.reactivateHitboxes();\n{line}{}{e}", if e.is_empty() { "" } else { "\n" });
    }
    // a listener one animation of a clip adds is the clip's: added again as the clip's next one starts,
    // but for one that is done once it is told (it takes itself off, or moves the fighter on)
    {
        let of = super::jumps::Uses::of(&script);
        let adds = crate::re!(r"(?m)^self\.addEventListener\((\w+\.\w+), (\w+)\);$");
        let done = |h: &str| of.bodies.get(h).is_none_or(|b| ["stanceJump(", "self.playAnimation(", "self.toState(", "self.endAnimation("].iter().any(|k| b.contains(k)) || b.contains(&format!(", {h})")));
        let mut again: Vec<((u16, u32), String)> = Vec::new();
        for p in f.pieces.iter().filter(|p| p.head == 0) {
            let own: Vec<&String> = (p.from..p.from + p.frames).filter_map(|n| frames.get(&(p.sym, n))).collect();
            for c in own.iter().flat_map(|c| adds.captures_iter(c)).filter(|c| !done(&c[2])) {
                let off = format!("self.removeEventListener({}, {})", &c[1], &c[2]);
                if own.iter().any(|t| t.contains(&off)) { continue }
                for q in f.pieces.iter().filter(|q| q.sym == p.sym && q.head == 0 && q.from > p.from && q.label == p.label) {
                    if (q.from..q.from + q.frames).filter_map(|n| frames.get(&(q.sym, n))).any(|t| t.contains(&c[0])) { continue }
                    let e = ((q.sym, q.from), c[0].to_string());
                    if !again.contains(&e) { again.push(e); }
                }
            }
        }
        for (at, line) in again { let e = frames.entry(at).or_default(); *e = if e.is_empty() { line } else { format!("{e}\n{line}") }; }
    }
    // a listener that only plays the animation the engine plays there itself, as a crouch ends
    {
        let of = super::jumps::Uses::of(&script);
        let up = |label: &str, class: &str| labels.get(class).is_some_and(|v| v.iter().any(|(a, l, start)| l == label && *start && a == "crouch_out"));
        let mark = crate::re!(r#"^stanceJump\("([^"]*)", "([^"]*)"\);$"#);
        let only: Vec<String> = of.bodies.iter().filter(|(_, b)| {
            let mut plays = false;
            b.lines().skip(1).map(str::trim).filter(|l| !l.is_empty()).all(|l| {
                if let Some(c) = mark.captures(l) { plays = up(&c[1], c[2].split('|').next().unwrap_or("")); return plays }
                l.starts_with("//") || l.starts_with("if (") || l.starts_with('}') || crate::re!(r"^\w+\.set\((?:true|false)\);$").is_match(l) || l.starts_with("self.removeEventListener(EntityEvent.STATE_CHANGE,")
            }) && plays
        }).map(|(n, _)| n.clone()).collect();
        for n in only {
            let listens = crate::dyn_re(&format!(r"(?m)^\t*(?:listenInMove\(EntityEvent\.STATE_CHANGE, {n}\)|{n}Listening\.set\((?:true|false)\));\n?"));
            let asks = crate::dyn_re(&format!(r"(?m)^\t*if \(!?{n}Listening\.get\(\)\) \{{\n\t*\}}\n?"));
            for c in frames.values_mut().filter(|c| c.contains(&n)) { *c = asks.replace_all(&listens.replace_all(c, ""), "").trim_end_matches('\n').to_string(); }
        }
    }
    let first_frame = &first;
    // a clip's values, set back as the fighter comes to it
    let functions_now = super::jumps::Uses::of(&script).bodies;
    let entries = clip_entries(f, &w, &unread, &frames, &functions_now);
    if entries.iter().any(|e| e.guard.is_some()) {
        script = format!("{script}\n{}\n", native::helper(rt, "fighter_rules", "shown_clip", "", &[], &[]).map_err(one)?);
        script = script.replacen("\nfunction update() {\n\tframes.inc();\n", "\nfunction update() {\n\tframes.inc();\n\tshownClip.set(self.getAnimationStatsMetadata().clip);\n", 1);
    }
    // a timer's first tick, run by the frame that makes it, comes once that frame's code is done: where
    // it reads what the rest of that code sets, it goes last
    for c in frames.values_mut() {
        let mut lines: Vec<String> = c.lines().map(String::from).collect();
        let mut last = Vec::new();
        let mut i = 1;
        while i < lines.len() {
            let tick = lines[i].strip_suffix("();").filter(|n| !n.is_empty() && n.chars().all(|x| x.is_ascii_alphanumeric() || x == '_') && lines[i - 1].contains("addTimer("));
            let waits = tick.and_then(|n| functions_now.get(n)).is_some_and(|b| crate::re!(r"\b(\w+)\.get\(\)").captures_iter(b).any(|v| lines[i + 1..].iter().any(|l| l.contains(&format!("{}.set(", &v[1])))));
            if waits { last.push(lines.remove(i)); } else { i += 1; }
        }
        if !last.is_empty() { lines.extend(last); *c = lines.join("\n"); }
    }
    // its jumps, written for the animation each is in: a frame's code for its own, a function's for
    // the ones whose code runs it (`emit::jumps`)
    let clip_frames = clip_frames_of(f.model, f.pieces);
    // (or fires, makes or throws something: that is the frame's own, not the label's)
    let moves_on = |c: &str| ["stanceJump(", "self.endAnimation(", "self.toState(", "startNamed(", "self.playAnimation(", "match.createProjectile(", "match.createCustomGameObject(", "generateItem(", "self.setXSpeed(", "self.setYSpeed("].iter().any(|k| c.contains(k));
    let risky: BTreeSet<String> = f.pieces.iter().filter(|p| p.head == 0 && (frames.get(&(p.sym, p.from)).is_some_and(|c| moves_on(c)) || first_frame.get(&p.fm_name).is_some_and(|c| moves_on(c)))).map(|p| p.fm_name.clone()).collect();
    let uses = super::jumps::Uses::of(&script);
    let jumps = super::jumps::Jumps { labels: &labels, frames: &clip_frames, risky, past: Default::default(), landings: super::jumps::Landings::of(&uses), landed: Default::default(),
        attacks: f.pieces.iter().filter(|p| attacks.get(&p.label).is_some()).map(|p| p.fm_name.clone()).collect() };
    // (every frame's code, by the animation and the engine frame it is on)
    let on_frames: Vec<(&super::Piece, u32, &String)> = f.pieces.iter().flat_map(|p| (0..p.frames).filter_map(|k| Some((p, 2 * k, frames.get(&(p.sym, p.from + k))?))).collect::<Vec<_>>())
        .chain(f.pieces.iter().filter_map(|p| Some((p, 0, first_frame.get(&p.fm_name)?)))).collect();
    for (p, at, c) in &on_frames { jumps.frame(c, &p.fm_name, *at); }
    let always: BTreeSet<String> = ["initialize", "update", "afterPopState"].iter().filter_map(|n| uses.bodies.get(*n)).flat_map(|b| uses.reached(b.split_once('\n').map(|(_, r)| r).unwrap_or(""))).map(|(n, _)| n).collect();
    let mut runs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (p, _, c) in &on_frames {
        for (n, later) in uses.reached(&jumps.landed_frame(c, &p.fm_name)) {
            let e = runs.entry(n).or_default();
            e.insert(p.fm_name.clone());
            // (a timer or a listener goes on into the clip's later animations)
            if later { e.extend(f.pieces.iter().filter(|q| q.sym == p.sym && q.from > p.from).map(|q| q.fm_name.clone())); }
        }
    }
    let timed: BTreeSet<String> = std::iter::once(script.as_str()).chain(on_frames.iter().map(|x| x.2.as_str())).flat_map(|t| t.lines().filter(|l| l.contains("addTimer(")))
        .flat_map(|l| uses.reached(l)).map(|(n, _)| n).collect();
    // (what a landing's own function listens with is written where each call of it is)
    let lasting = jumps.landings.swap.keys().filter_map(|n| uses.bodies.get(n)).fold(script.clone(), |t, b| t.replace(b.as_str(), ""));
    for (n, body) in &uses.bodies {
        let any = BTreeSet::new();
        // (one kept listening whatever plays may be told in any animation)
        let kept = |t: &str| t.contains(&format!(", {n}, {{ persistent: true")) || t.contains(&format!("listenInMove(EntityEvent.STATE_CHANGE, {n})"));
        let known = !always.contains(n) && !kept(&lasting) && !on_frames.iter().any(|x| kept(x.2));
        let now = jumps.function(body, runs.get(n).filter(|_| known).unwrap_or(&any), timed.contains(n));
        if now != *body { script = script.replacen(body.as_str(), &now, 1); }
    }
    // (one that starts the animation whose first frame runs it: only from another)
    let uses = super::jumps::Uses::of(&script);
    for (p, _, c) in on_frames.iter().filter(|x| x.1 == 0) {
        for n in uses.reached(c).into_iter().filter(|(_, later)| !later).map(|(n, _)| n) {
            let Some(body) = uses.bodies.get(&n) else { continue };
            let play = format!("self.playAnimation({});", compile::quote(&p.fm_name));
            let test = format!("if (self.getAnimation() != {}) ", compile::quote(&p.fm_name));
            if !body.contains(&play) || body.contains(&format!("{test}{play}")) { continue }
            script = script.replacen(body.as_str(), &body.replace(&play, &format!("{test}{play}")), 1);
        }
    }
    // (a move ended on its first frame ends on the next: the press that starts it is still there to start it
    // again from the stance, over and over inside the one frame)
    let at_once: BTreeSet<String> = on_frames.iter().filter(|x| x.1 == 0).flat_map(|(_, _, c)| uses.reached(c)).filter(|(_, later)| !later).map(|(n, _)| n).collect();
    drop(on_frames);
    let next_frame = |c: &str| c.lines().map(|l| if l.contains("function(") { l.to_string() } else {
        l.replace("self.endAnimation();", "self.addTimer(1, 1, self.endAnimation);").replace("self.toState(CState.STAND);", "self.addTimer(1, 1, function() { self.toState(CState.STAND); });")
    }).collect::<Vec<_>>().join("\n");
    let bodies = super::jumps::Uses::of(&script).bodies;
    for body in at_once.iter().filter_map(|n| bodies.get(n)) { script = script.replacen(body.as_str(), &next_frame(body), 1); }
    for p in f.pieces.iter().filter(|p| p.head == 0) { if let Some(c) = frames.get_mut(&(p.sym, p.from)) { *c = next_frame(c); } }
    for c in first.values_mut() { *c = next_frame(c); }
    let first_frame = &first;
    // (every second frame, and code that asks whether its clip is on its first frame has to see that
    // one: an animation's first is run too where it falls between two)
    let tick = "\tif (frames.get() % 2 == 1) {\n";
    if let Some(body) = script.find(tick).and_then(|i| script[i + tick.len()..].split("\n\t}\n").next()) {
        if std::iter::once(body).chain(uses.reached(body).keys().filter_map(|n| uses.bodies.get(n).map(|b| b.as_str()))).any(|b| b.contains("clipFrame() == 1")) {
            script = script.replacen(tick, "\tif (frames.get() % 2 == 1 || self.getCurrentFrame() == 2) {\n", 1);
        }
    }
    let past = jumps.past.borrow().clone();
    if !past.is_empty() { script = format!("{script}\n{}\n", native::helper(rt, "fighter_rules", "mid_jump", "", &[], &[]).map_err(one)?); }
    if script.contains("clipFrame()") {
        script = format!("{script}\n{}\n", native::helper(rt, "helpers", "clip_frame_meta", "", &[], &[]).map_err(one)?);
        for p in f.pieces.iter().filter(|p| p.from != 1 && p.head == 0) { if let Some(m) = meta.get_mut(&p.fm_name).filter(|m| !m.contains("clipFrame:")) { *m = m.replacen("{ ", &format!("{{ clipFrame: {}, ", p.from), 1); } }
    }
    // (an animation its code goes past the first frame of: that frame's own code waits that out,
    // its clip's declarations do not)
    for p in f.pieces.iter().filter(|p| past.contains(&p.fm_name) && p.head == 0) {
        let at = (p.sym, p.from);
        if let Some(code) = frames.get_mut(&at).filter(|c| !c.trim().is_empty()) {
            *code = format!("if (!midJump.get()) {{\n{}\n}}", code.lines().map(|l| format!("\t{l}")).collect::<Vec<_>>().join("\n"));
        }
    }
    for e in &entries {
        let decl = match &e.guard {
            None => e.decls.join("\n"),
            Some(clip) => {
                format!("if (shownClip.get() != {}) {{\n{}\n}}", compile::quote(clip), e.decls.iter().map(|d| format!("\t{d}")).collect::<Vec<_>>().join("\n"))
            }
        };
        let code = frames.entry((e.sym, e.frame)).or_default();
        // (a block's close followed by a line opening with `(` reads as a call of the block)
        let sep = if decl.trim_end().ends_with('}') && super::native_projectile::opens_with_paren(code) { ";\n" } else { "\n" };
        *code = if code.is_empty() { decl } else { format!("{decl}{sep}{code}") };
    }
    let mut extra: BTreeMap<(String, u32), String> = BTreeMap::new();
    for (anim, code) in first_frame { extra.insert((anim.clone(), 0), code.clone()); }
    // a move that can be interrupted can be from its second source frame: open to it on the first, the
    // press that starts it starts it again, over and over inside the one frame
    let stats_file = char_dir.join(format!("library/scripts/{char_pascal}/AnimationStats.hx"));
    if let (false, Ok(text)) = (crate::kept::on(), std::fs::read_to_string(&stats_file)) {
        let open = crate::re!(r"interruptible:\s*true(?:,\s*)?");
        let own: BTreeSet<&str> = f.pieces.iter().filter(|p| p.head == 0).map(|p| p.fm_name.as_str()).collect();
        let out: Vec<String> = text.lines().map(|l| {
            let name = l.trim_start().split(':').next().unwrap_or("").trim();
            if !l.starts_with('\t') || !own.contains(name) || !open.is_match(l) { return l.to_string() }
            extra.insert((name.to_string(), 2), "self.updateAnimationStats({ interruptible: true });".into());
            open.replace(l, "").into_owned()
        }).collect();
        std::fs::write(&stats_file, out.join("\n") + "\n").map_err(|e| vec![e.to_string()])?;
    }
    // its attacks that hit again every so many of the source's frames, from the first frame each hits on
    let hits = box_frames(&entity, "hitbox");
    let grabs = box_frames(&entity, "grabbox");
    let mut hitting: BTreeSet<String> = BTreeSet::new();
    for p in f.pieces.iter().filter(|p| p.head == 0) {
        let Some(Value::Num(rate)) = attacks.get(&p.label).and_then(|a| a.get("refreshRate")) else { continue };
        let every = ((rate * 2.0) as u32).max(4);
        let Some((from, _)) = hits.get(&p.fm_name).filter(|(from, to)| *rate >= 1.0 && *rate < 999.0 && to - from >= every) else { continue };
        // (one timer to a state: a special goes on in the next of its animations)
        let state = if p.fm_name.starts_with("special") { p.fm_name.split('_').take(2).collect::<Vec<_>>().join("_") + if p.fm_name.contains("_air") { "_air" } else { "" } } else { p.fm_name.clone() };
        if !hitting.insert(state) { continue }
        // (its own code has set another rate by then, or none)
        if (p.from..=p.from + from / 2).filter_map(|k| frames.get(&(p.sym, k))).any(|c| c.contains("refreshTimer.")) { continue }
        let make = format!("self.addTimer({every}, -1, function() {{ self.reactivateHitboxes(); }}, {{ pauseCondition: function() {{ return self.getHitstop() > 0; }} }})");
        let again = twice(p.sym, p.from + from / 2);
        let kept = again || std::iter::once(&script).chain(frames.values()).any(|t| t.contains("refreshTimer"));
        let mut code = if kept { format!("self.removeTimer(refreshTimer.get());\nrefreshTimer.set({make});") } else { format!("{make};") };
        // (a loop back to that frame starts the count over: what it has hit is hit again from there)
        if again { code.insert_str(0, "self.reactivateHitboxes();\n"); }
        // (one that pulls a foe into its grab box takes hold as it gets there: a box that hit is
        // done with that foe until the next refresh, and by then it can be past)
        if grabs.get(&p.fm_name).is_some_and(|(first, last)| first < &(from + every) && last >= from) {
            code.push_str("\nself.addTimer(1, -1, function() { for (foe in match.getCharacters()) if (foe != self && !foe.inState(CState.HELD) && self.hitTestEntity(foe, CollisionBoxType.GRAB, CollisionBoxType.HURT).length > 0) { self.reactivateHitboxes(); self.attemptGrab(foe); break; } });");
        }
        let e = extra.entry((p.fm_name.clone(), from & !1)).or_default();
        *e = if e.is_empty() { code } else { format!("{e}\n{code}") };
    }
    // (what a smash's code does to its boxes before it is let go, where this engine shows an animation
    // with none: done as the one that has them starts)
    let of_boxes = |l: &str| l.ends_with(';') && !l.starts_with(char::is_whitespace) && (l.contains("self.getHitboxStats(") || l.starts_with("self.updateHitboxStats(")
        || l.split_once('(').and_then(|(n, _)| uses.bodies.get(n)).is_some_and(|b| b.contains("updateHitboxStats(") && ![".set(", "addTimer(", "AudioClip."].iter().any(|k| b.contains(k))));
    for p in f.pieces.iter().filter(|p| p.head == 0) {
        let Some(attack) = ["_in", "_charge"].iter().find_map(|e| p.fm_name.strip_suffix(e)).filter(|b| b.contains("strong_")).map(|b| format!("{b}_attack")).filter(|a| hits.contains_key(a) && !hits.contains_key(&p.fm_name)) else { continue };
        let own: Vec<_> = frames.keys().filter(|(s, n)| *s == p.sym && *n >= p.from && *n < p.from + p.frames).copied().collect();
        let mut moved = Vec::new();
        let mut take = |c: &mut String| { let (out, stay): (Vec<&str>, Vec<&str>) = c.lines().partition(|l| of_boxes(l)); moved.extend(out.iter().map(|l| l.to_string())); let stay = stay.join("\n"); *c = stay; };
        if let Some(c) = extra.get_mut(&(p.fm_name.clone(), 0)) { take(c); }
        for k in own { if let Some(c) = frames.get_mut(&k) { take(c); } }
        let e = extra.entry((attack, 0)).or_default();
        for l in moved { if !e.lines().any(|x| x == l) { if !e.is_empty() { e.push('\n'); } e.push_str(&l); } }
    }
    // its clip playing on past an animation's last frame into the one that shows its next
    for p in f.pieces.iter().filter(|p| p.head == 0) {
        let Some(next) = &p.on else { continue };
        let at = 2 * (p.frames.max(1) - 1);
        // (unless that frame's own code has gone elsewhere)
        let goes = frames.get(&(p.sym, p.from + p.frames - 1)).is_some_and(|c| ["self.play", "stanceJump(", "endAnimation(", "toState(", "goToFrame("].iter().any(|k| c.contains(k)));
        let e = extra.entry((p.fm_name.clone(), at)).or_default();
        let code = format!("{}self.playAnimation({});", if goes { format!("if (self.getCurrentFrame() == {}) ", at + 1) } else { String::new() }, compile::quote(next));
        *e = if e.is_empty() { code } else { format!("{e}\n{code}") };
    }
    // the colour its frames put on the whole fighter, set on each frame it changes on (two engine
    // frames to each of the source's)
    for (anim, tints) in f.tints {
        // (a smash charging shows Fraymakers' own glow, which stands in for the source's charge flash)
        if crate::re!(r"(^|__)strong_(forward|up|down)_charge$").is_match(anim) { continue }
        let mut last = None;
        for (k, t) in tints.iter().enumerate() {
            if *t == last { continue }
            last = *t;
            let code = match t {
                Some(t) => format!("frameTint(new RgbaColorShader({}, {}, {}, 1, {}, {}, {}, 0));",
                    num(t[0]), num(t[1]), num(t[2]), num(t[3]), num(t[4]), num(t[5])),
                None => "frameTint(null);".into(),
            };
            let at = extra.entry((anim.clone(), 2 * k as u32)).or_default();
            *at = if at.is_empty() { code } else { format!("{code}\n{at}") };
        }
    }
    // (an attack turned off with no count: back on after what it declares, as read here)
    let reenable = crate::re!(r#"allowAttack\(([^;]*?), "([^"]*)" /\*reenable\*/\)"#);
    let by_label = crate::re!(r#"(allowAttack\(|attackAllowed\()([^;"]*?)"([^"]*)""#);
    let labelled = |c: &str| {
        let c = reenable.replace_all(c, |m: &regex::Captures| {
            let d = attacks.get(&m[2]).and_then(|a| a.get("reenableTimer")).and_then(|v| match v { Value::Num(n) if *n > 0.0 => Some(num(*n)), _ => None });
            match d { Some(d) => format!("allowAttack({}, \"{}\", {d})", &m[1], &m[2]), None => format!("allowAttack({}, \"{}\")", &m[1], &m[2]) }
        }).into_owned();
        // (an attack turned off or asked of by its label: the label's animations, written in)
        by_label.replace_all(&c, |m: &regex::Captures| {
            // (by the source's name for the move, else the clip label its animations show)
            let mut a: Vec<String> = f.anim_of.get(&m[3]).map(|x| compile::quote(x)).into_iter()
                .chain(f.pieces.iter().filter(|p| p.label == m[3]).map(|p| compile::quote(&p.fm_name))).collect();
            a.dedup();
            // (turned off or on: with the source's name for it, which its `attackEnabled` listeners hear)
            // (the action each starts: the longest state's name that begins it)
            let mut acts: Vec<String> = Vec::new();
            for x in &a { if let Some(s) = ACTIONS.iter().filter(|s| x.trim_matches('"').starts_with(**s)).max_by_key(|s| s.len()) { let s = format!("CharacterActions.{}", s.to_uppercase()); if !acts.contains(&s) { acts.push(s); } } }
            let a = acts;
            if &m[1] == "allowAttack(" { format!("{}{}{{ label: {}, actions: [{}] }}", &m[1], &m[2], compile::quote(&m[3]), a.join(", ")) }
            else { format!("{}{}[{}]", &m[1], &m[2], a.join(", ")) }
        }).into_owned()
    };
    // what its code asks of the attack it is in, answered where the answer is known
    let clip = |sym: u16| super::attack_reads::Attacks::new(attacks, f.pieces, &[]).of_clip(sym);
    let anim_in = |a: &str| super::attack_reads::Attacks::new(attacks, f.pieces, &[]).of_anim(a);
    let asked = {
        let code: Vec<(super::attack_reads::In, &str)> = frames.iter().map(|((s, _), c)| (clip(*s), c.as_str()))
            .chain(extra.iter().map(|((a, _), c)| (anim_in(a), c.as_str()))).chain([(None, script.as_str())]).collect();
        super::attack_reads::Attacks::new(attacks, f.pieces, &code)
    };
    for ((sym, _), code) in frames.iter_mut() { *code = labelled(&asked.resolve(code, &clip(*sym))); }
    for ((anim, _), code) in extra.iter_mut() { *code = labelled(&asked.resolve(code, &anim_in(anim))); }
    for (anim, start) in asked.starts() {
        let at = extra.entry((anim, 0)).or_default();
        *at = if at.is_empty() { start } else { format!("{start}\n{at}") };
    }
    let mut script = labelled(&asked.resolve(&script, &None));
    if frames.values().chain(extra.values()).any(|c| c.contains("playToEnd(")) {
        script.push_str(&format!("\n{}\n", native::helper(rt, "fighter_rules", "sounds_end", "", &[], &[]).map_err(one)?));
        if let Some((_, from, to)) = compile::plain::functions(&script).into_iter().find(|f| f.0 == "initialize") {
            let first = script[from..to].find('\n').map_or(to, |n| from + n + 1);
            script.insert_str(first, "\tself.addEventListener(EntityEvent.STATE_CHANGE, stopSounds, { persistent: true });\n");
        }
    }
    // (a listener for a change of state added on a state's first frame would hear the change into it, and
    // the source's does not: added a frame on)
    let heard = crate::re!(r"(?m)^(\t*)((?:self\.addEventListener|listenInMove)\(EntityEvent\.STATE_CHANGE, (\w+)(?:, \{[^}]*\})?\);)$");
    let next_frame = |c: &str| heard.replace_all(c, |m: &regex::Captures| if m[3].ends_with("AfterAttack") { m[0].to_string() } else { format!("{}self.addTimer(1, 1, function() {{ {} }});", &m[1], &m[2]) }).into_owned();
    let bodies = super::jumps::Uses::of(&script);
    let mut run: BTreeSet<String> = BTreeSet::new();
    for p in f.pieces.iter().filter(|p| p.head == 0) {
        for c in [frames.get_mut(&(p.sym, p.from)), extra.get_mut(&(p.fm_name.clone(), 0))].into_iter().flatten() {
            run.extend(bodies.reached(c).into_iter().filter(|(_, later)| !later).map(|(n, _)| n));
            *c = next_frame(c);
        }
    }
    for b in run.iter().filter_map(|n| bodies.bodies.get(n)) { script = script.replacen(b.as_str(), &next_frame(b), 1); }
    let reset: BTreeMap<(String, u32), String> = boxes.reset.iter().map(|(a, c)| ((a.clone(), 0), c.clone())).collect();
    super::native_projectile::keyframes_with(&entity, title, f.model, f.pieces, &frames, false, &extra, &reset).map_err(|e| vec![e.to_string()])?;
    let by_number = frame_jumps(&entity, &jumps).map_err(|e| vec![e.to_string()])? || script.contains("goToFrame(");
    if by_number && !compile::plain::functions(&script).iter().any(|f| f.0 == "goToFrame") {
        script = format!("{script}\n{}\n", native::helper(rt, "helpers", "go_to_frame", "", &[], &[]).map_err(one)?);
    }
    if f.pieces.iter().any(|p| !p.item_box.is_empty()) { item_box_layers(&entity, title, f.pieces, f.units.size).map_err(|e| vec![e.to_string()])?; }
    if tidy_entity(&entity, &script).map_err(|e| vec![e.to_string()])? {
        script = format!("{script}\n{}\n", native::helper(rt, "fighter_rules", "refresh", "", &[], &[]).map_err(one)?);
    } else { script = refresh_off(&script); }
    // (a project kept in ssf2's format keeps every frame its package plays)
    if !crate::kept::on() { boxes.stats = cut_ends(&entity, f, &std::fs::read_to_string(char_dir.join(format!("library/scripts/{char_pascal}/AnimationStats.hx"))).unwrap_or_default()).map_err(|e| vec![e.to_string()])?; }
    for (anim, to) in jumps.landed.borrow().iter() {
        let s = boxes.stats.entry(anim.clone()).or_default();
        s.push(("landType".into(), "LandType.NORMAL".into()));
        s.push(("landAnimation".into(), compile::quote(to)));
        for l in jumps.landings.swap.values() { if let Some((_, _, stats)) = jumps.landings.on.get(&l.0) { boxes.stats.entry(to.clone()).or_default().extend(stats.iter().cloned()); } }
    }
    // (an attack on the floor that never leaves it by itself is the engine's to end off an edge)
    for p in f.pieces.iter().filter(|p| ["jab", "dash_attack", "tilt_", "strong_", "special_"].iter().any(|k| p.fm_name.starts_with(k)) && !p.fm_name.contains("_air")) {
        let Some(a) = attacks.get(&p.label) else { continue };
        if matches!(a.get("cancelWhenAirborne"), Some(Value::Bool(false))) || matches!(a.get("cancelWhenAirborne"), Some(Value::Num(n)) if *n == 0.0) { continue }
        let leaves = |t: &str| { let t = t.replace("setYSpeed(0)", ""); ["setYSpeed(", "setYVelocity(", "unattachFromFloor(", "GameObjectEvent.LAND,"].iter().any(|k| t.contains(k)) };
        let code: Vec<&String> = frames.iter().filter(|((s, _), _)| *s == p.sym).map(|(_, c)| c).collect();
        if code.iter().any(|c| leaves(c) || uses.reached(c).keys().any(|n| uses.bodies.get(n).is_some_and(|b| leaves(b)))) { continue }
        boxes.floor_only.insert(p.fm_name.clone());
    }
    let act_as = if lends { native::helper(rt, "fighter_rules", "act_as", "", &[], &move_code(&entity)).map_err(one)? } else { String::new() };
    // (what its neutral special reaches finds its content in its own files, whoever it acts as)
    let (script, act_as) = own_content(&script, &act_as, &native::helper(rt, "fighter_rules", "as_played", "", &[], &[]).map_err(one)?);
    let kept = asked.fields();
    let script = if kept.is_empty() { script } else { script.replacen("var frames = ", &format!("{}\nvar frames = ", kept.join("\n")), 1) };
    let script = if lends { format!("{}\n\n// ---- its neutral special, run by a fighter that copies him\n{act_as}\n", script.trim_end()) } else { script };
    let mut gaps = w.gaps.clone();
    // the sounds its code plays and its moves declare, brought from the package that carries each
    let mut sounds: BTreeSet<String> = w.sounds.clone();
    for p in f.pieces {
        for (k, v) in attacks.get(&p.label).map(|a| a.entries()).unwrap_or_default() {
            if let (true, Some(s)) = ((k.starts_with("attackSound") || k.starts_with("attackVoice")) && k.ends_with("_id"), v.str()) { sounds.insert(s.to_string()); }
        }
    }
    for id in crate::sound_extractor::ensure_project_sounds(char_dir, &sounds.into_iter().collect::<Vec<_>>(), title) {
        crate::shared_packages::note_missing(Some(&id));
        gaps.insert(format!("the sound {id} it plays: no package carries it"));
    }
    // what the attacks its animations show declare that nothing here takes and its code never reads
    let shown: Vec<&Value> = attacks.entries().iter().filter(|(l, _)| f.pieces.iter().any(|p| p.label == *l)).map(|(_, a)| a).collect();
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    for (k, v) in shown.iter().flat_map(|a| a.entries()) {
        if stated(v) && !compile::attack_stats::table().takes(k) && !w.stat_keys.contains(k) { *left.entry(k.as_str()).or_default() += 1; }
    }
    gaps.extend(left.into_iter().map(|(k, n)| format!("declares {k} on {n} of its attacks, which nothing here takes")));
    gaps.extend(boxes_left(shown.into_iter()));
    // (one that only reads the power it holds, writing none anywhere, never takes one: it reads none,
    // as the source's does)
    if blocks.contains("copy_power") && copy_move(f).is_none() && writes_power(f.model, f.runtime) { gaps.insert("takes powers, but no clip of its says where it swallows (its code writes no KirbyPower in a frame)".into()); }
    Ok((script, gaps, meta, boxes))
}

/// each frame's code in the entity with its jumps written for its animation, and whether any goes to
/// a frame by a number worked out as it runs
fn frame_jumps(entity: &Path, jumps: &super::jumps::Jumps) -> anyhow::Result<bool> {
    let hits = box_frames(entity, "hitbox");
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(entity)?)?;
    let at = frame_places(&json);
    let mut by_number = false;
    for k in json["keyframes"].as_array_mut().into_iter().flatten() {
        let (Some((anim, n)), Some(code)) = (k["$id"].as_str().and_then(|i| at.get(i)), k["code"].as_str().filter(|c| !c.is_empty())) else { continue };
        let mut now = jumps.frame(code, anim, *n);
        // (an animation with no hitbox is never held by a hit of its own)
        if !hits.contains_key(anim) { now = now.replace(", { pauseCondition: function() { return self.getHitstop() > 0; } })", ")").replace(", pauseCondition: function() { return self.getHitstop() > 0; } })", " })"); }
        by_number |= now.contains("goToFrame(");
        if now != code { k["code"] = serde_json::Value::String(now); }
    }
    std::fs::write(entity, serde_json::to_string_pretty(&json)?)?;
    Ok(by_number)
}

/// the states a fighter's attacks and specials start, by the animation each is played from
const ACTIONS: [&str; 17] = ["jab", "dash_attack", "tilt_forward", "tilt_up", "tilt_down", "strong_forward", "strong_up", "strong_down", "aerial_neutral", "aerial_forward", "aerial_back", "aerial_up", "aerial_down",
    "special_neutral", "special_side", "special_up", "special_down"];

/// its attacks' boxes' metadata, as `write` works it out
#[derive(Default)]
pub struct BoxMeta {
    /// each animation's boxes' metadata, by the source's box number (1 its `attackBox`)
    pub metadata: BTreeMap<String, BTreeMap<u32, String>>,
    /// what each of those boxes' hits is heard and seen as, as its fields
    pub named: BTreeMap<String, BTreeMap<u32, String>>,
    /// what each animation puts back of its boxes' metadata as it starts
    reset: BTreeMap<String, String>,
    /// what each animation's stats gain
    pub stats: BTreeMap<String, Vec<(String, String)>>,
    /// the attacks whose leaving the floor is the engine's to answer
    pub floor_only: BTreeSet<String>,
}

/// the source frames between an attack's hits, off a line that has it hit again and again
fn refresh_every(line: &str) -> Option<u32> { crate::re!(r"^refreshTimer\.set\(self\.addTimer\((\d+), -1, ").captures(line).and_then(|c| c[1].parse::<u32>().ok()).map(|n| n / 2).filter(|n| *n > 0) }

/// a timer that has an attack hit again, taken off where none is made
fn refresh_off(code: &str) -> String { crate::re!(r"(?m)^\t*self\.removeTimer\(refreshTimer\.get\(\)\);\n?").replace_all(code, "").trim_end_matches('\n').to_string() + if code.ends_with('\n') { "\n" } else { "" } }

/// the timers that have an attack hit again, but for the ones that come due once its boxes are gone;
/// whether any is left
fn tidy_entity(entity: &Path, script: &str) -> anyhow::Result<bool> {
    let hits = box_frames(entity, "hitbox");
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(entity)?)?;
    let at = frame_places(&json);
    let make = crate::re!(r"(?m)^\t*refreshTimer\.set\(self\.addTimer\((\d+), [^\n]*\n?");
    let mut left = script.contains("refreshTimer.set(");
    for k in json["keyframes"].as_array_mut().into_iter().flatten() {
        let (Some((anim, n)), Some(code)) = (k["$id"].as_str().and_then(|i| at.get(i)), k["code"].as_str().filter(|c| c.contains("refreshTimer.set("))) else { continue };
        let last = hits.get(anim).map(|h| h.1).unwrap_or(0);
        let now = make.replace_all(code, |c: &regex::Captures| if n + c[1].parse::<u32>().unwrap_or(0) > last { String::new() } else { c[0].to_string() }).into_owned();
        left |= now.contains("refreshTimer.set(");
        k["code"] = serde_json::Value::String(now);
    }
    if !left { for k in json["keyframes"].as_array_mut().into_iter().flatten() { if let Some(c) = k["code"].as_str().filter(|c| c.contains("refreshTimer")).map(refresh_off) { k["code"] = serde_json::Value::String(c); } } }
    std::fs::write(entity, serde_json::to_string_pretty(&json)?)?;
    Ok(left)
}


/// each frame script keyframe's animation and the engine frame (from 0) it is on
fn frame_places(json: &serde_json::Value) -> BTreeMap<String, (String, u32)> {
    let len: BTreeMap<&str, u64> = json["keyframes"].as_array().into_iter().flatten().filter_map(|k| Some((k["$id"].as_str()?, k["length"].as_u64().unwrap_or(1)))).collect();
    let layers: BTreeMap<&str, &serde_json::Value> = json["layers"].as_array().into_iter().flatten().filter(|l| l["type"] == "FRAME_SCRIPT").filter_map(|l| Some((l["$id"].as_str()?, l))).collect();
    let mut at = BTreeMap::new();
    for a in json["animations"].as_array().into_iter().flatten() {
        for l in a["layers"].as_array().into_iter().flatten().filter_map(|l| layers.get(l.as_str()?)) {
            let mut n = 0;
            for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str()) { at.insert(k.to_string(), (a["name"].as_str().unwrap_or("").to_string(), n as u32)); n += len.get(k).copied().unwrap_or(1); }
        }
    }
    at
}

/// the engine frames (from 0) each animation first and last shows a box of a kind on (`hitbox`, `grabbox`)
pub fn box_frames(entity: &Path, kind: &str) -> BTreeMap<String, (u32, u32)> {
    let json: serde_json::Value = std::fs::read(entity).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let keys: BTreeMap<&str, &serde_json::Value> = json["keyframes"].as_array().into_iter().flatten().filter_map(|k| Some((k["$id"].as_str()?, k))).collect();
    let layers: BTreeMap<&str, &serde_json::Value> = json["layers"].as_array().into_iter().flatten().filter_map(|l| Some((l["$id"].as_str()?, l))).collect();
    let mut out: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    for anim in json["animations"].as_array().into_iter().flatten() {
        let Some(name) = anim["name"].as_str() else { continue };
        for l in anim["layers"].as_array().into_iter().flatten().filter_map(|id| layers.get(id.as_str()?)).filter(|l| l["name"].as_str().is_some_and(|n| n.starts_with(kind))) {
            let mut at = 0;
            for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|id| keys.get(id.as_str()?)) {
                let n = k["length"].as_u64().unwrap_or(1) as u32;
                if k["symbol"].is_string() { let e = out.entry(name.to_string()).or_insert((at, at)); e.0 = e.0.min(at); e.1 = e.1.max(at + n - 1); }
                at += n;
            }
        }
    }
    out
}

/// an animation whose last source frame's code only plays it again, or only ends it, with that frame
/// cut off: the engine loops it (the stat that says so), or ends it, as the frame before runs out
fn cut_ends(entity: &Path, f: &Fighting, stats: &str) -> anyhow::Result<BTreeMap<String, Vec<(String, String)>>> {
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(entity)?)?;
    let keys: BTreeMap<String, usize> = json["keyframes"].as_array().into_iter().flatten().enumerate().filter_map(|(i, k)| Some((k["$id"].as_str()?.to_string(), i))).collect();
    let layers: BTreeMap<String, usize> = json["layers"].as_array().into_iter().flatten().enumerate().filter_map(|(i, l)| Some((l["$id"].as_str()?.to_string(), i))).collect();
    let mut uses: BTreeMap<String, usize> = BTreeMap::new();
    for l in json["animations"].as_array().into_iter().flatten().flat_map(|a| a["layers"].as_array().into_iter().flatten()).filter_map(|l| l.as_str()) { *uses.entry(l.to_string()).or_default() += 1; }
    let mut out = BTreeMap::new();
    let anims: Vec<(String, Vec<String>)> = json["animations"].as_array().into_iter().flatten()
        .filter_map(|a| Some((a["name"].as_str()?.to_string(), a["layers"].as_array()?.iter().filter_map(|l| l.as_str().map(String::from)).collect()))).collect();
    for (name, ls) in anims {
        let Some(p) = f.pieces.iter().find(|p| p.fm_name == name && p.head == 0 && p.on.is_none()) else { continue };
        // (a label on that frame is somewhere to go)
        if p.frames < 2 || f.model.sprites.get(&p.sym).is_some_and(|s| s.labels.iter().any(|(at, _)| *at as u32 + 1 == p.from + p.frames - 1)) { continue }
        if ls.iter().any(|l| uses.get(l) != Some(&1)) { continue }
        let line = stats.lines().find(|l| l.starts_with('\t') && l.trim_start().split(':').next().map(str::trim) == Some(name.as_str()));
        if line.is_some_and(|l| l.contains("endType")) { continue }
        let cut = 2 * (p.frames - 1);
        let keyed = |l: &str| -> Vec<(u32, usize)> {
            let mut at = 0;
            layers.get(l).map(|i| json["layers"][*i]["keyframes"].as_array().into_iter().flatten().filter_map(|k| keys.get(k.as_str()?)).map(|k| { let s = at; at += json["keyframes"][*k]["length"].as_u64().unwrap_or(1) as u32; (s, *k) }).collect()).unwrap_or_default()
        };
        let coded: Vec<(u32, String)> = ls.iter().flat_map(|l| keyed(l)).filter_map(|(at, k)| Some((at, json["keyframes"][k]["code"].as_str().filter(|c| !c.trim().is_empty())?.trim().to_string()))).collect();
        let last: Vec<&(u32, String)> = coded.iter().filter(|(at, _)| *at >= cut).collect();
        let [(at, code)] = last.as_slice() else { continue };
        let again = *code == format!("self.playAnimation({});", compile::quote(&name));
        if *at != cut || !(again || code == "self.endAnimation();") { continue }
        // (ended by its code it only falls; run out, it goes on to the state its stats name, helpless
        // for an up special: that is for one whose code says so)
        if !again && line.is_some_and(|l| l.contains("nextState")) && !coded.iter().any(|(_, c)| c.contains("nextState: CState.")) { continue }
        if again { out.insert(name.clone(), vec![("endType".to_string(), "AnimationEndType.LOOP".to_string())]); }
        // (for the timing check: `parse_splits`)
        if std::env::var("PEPTIDE_DUMP_ANIM_SPLITS").is_ok() { eprintln!("[anim-trim] {name} 1"); }
        let trims: Vec<(String, Vec<(u32, usize)>)> = ls.iter().map(|l| (l.clone(), keyed(l))).collect();
        for (l, ks) in trims {
            let keep: Vec<serde_json::Value> = ks.iter().filter(|(at, _)| *at < cut).map(|(_, k)| json["keyframes"][*k]["$id"].clone()).collect();
            for (at, k) in &ks {
                let n = json["keyframes"][*k]["length"].as_u64().unwrap_or(1) as u32;
                if *at < cut && at + n > cut { json["keyframes"][*k]["length"] = serde_json::json!(cut - at); }
            }
            let Some(i) = layers.get(&l) else { continue };
            json["layers"][*i]["keyframes"] = serde_json::Value::Array(keep);
        }
    }
    let kept: BTreeSet<String> = json["layers"].as_array().into_iter().flatten().flat_map(|l| l["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(String::from)).collect::<Vec<_>>()).collect();
    if let Some(a) = json["keyframes"].as_array_mut() { a.retain(|k| k["$id"].as_str().is_some_and(|i| kept.contains(i))); }
    std::fs::write(entity, serde_json::to_string_pretty(&json)?)?;
    Ok(out)
}

/// its attacks' boxes with what their hits are heard and seen as and their metadata: each animation's
/// `hitboxN` (the source's box N + 1)
pub fn write_box_meta(stats: &std::path::Path, boxes: &BoxMeta) -> anyhow::Result<()> {
    let of = |t: &BTreeMap<String, BTreeMap<u32, String>>, anim: &str, n: u32| t.get(anim).and_then(|per| per.get(&(n + 1))).cloned();
    fill_boxes(stats, &|anim, n| {
        let meta = of(&boxes.metadata, anim, n).map(|m| format!("metadata: {m}"));
        of(&boxes.named, anim, n).into_iter().filter(|f| !f.is_empty()).chain(meta).collect()
    })
}

/// a `HitboxStats.hx` with fields added to its boxes, each asked for by its animation and its number
pub(super) fn fill_boxes(stats: &std::path::Path, fields: &dyn Fn(&str, u32) -> Vec<String>) -> anyhow::Result<()> {
    let Ok(text) = std::fs::read_to_string(stats) else { return Ok(()) };
    let mut anim = String::new();
    let head = crate::re!(r"^(?:\t| {4})(\w+): \{");
    let boxes = crate::re!(r"\bhitbox(\d+): \{\s*");
    let out: Vec<String> = text.lines().map(|l| {
        if let Some(c) = head.captures(l) { anim = c[1].to_string(); }
        if l.trim_start().starts_with("//") { return l.to_string() }
        boxes.replace_all(l, |c: &regex::Captures| {
            let more = c[1].parse::<u32>().map(|n| fields(&anim, n)).unwrap_or_default();
            if more.is_empty() { return c[0].to_string() }
            let sep = if l[c.get(0).map_or(0, |m| m.end())..].starts_with('}') { " " } else { ", " };
            format!("hitbox{}: {{ {}{sep}", &c[1], more.join(", "))
        }).into_owned()
    }).collect();
    std::fs::write(stats, out.join("\n") + "\n")?;
    Ok(())
}

/// the label its clip is on (the last one at or before the frame it shows), as the source reads it
pub fn clip_labels(model: &SourceModel, pieces: &[Piece]) -> Vec<String> {
    let mut t = Vec::new();
    for p in pieces.iter().filter(|p| p.head == 0) {
        let Some(sprite) = model.sprites.get(&p.sym) else { continue };
        let mut labels: Vec<(u32, &str)> = sprite.labels.iter().map(|(f0, l)| (*f0 as u32 + 1, l.as_str())).collect();
        labels.sort();
        let before = labels.iter().rfind(|(fr, _)| *fr <= p.from).map(|(_, l)| *l);
        let inside: Vec<(u32, &str)> = labels.iter().filter(|(fr, _)| *fr > p.from && *fr < p.from + p.frames).map(|(fr, l)| (fr - p.from, *l)).collect();
        if before.is_none() && inside.is_empty() { continue }
        t.push(format!("case {}:", compile::quote(&p.fm_name)));
        for (k, l) in inside.iter().rev() { t.push(format!("\tif (k >= {k}) return {};", compile::quote(l))); }
        t.push(format!("\treturn {};", before.map(compile::quote).unwrap_or_else(|| "null".into())));
    }
    t
}

/// what a fighter that makes items publishes for them: the one it holds, how it makes one another
/// of its asks for, and how hard it throws where that is its own
fn publish_items(f: &Fighting, slots: &mut BTreeMap<&str, Vec<String>>) {
    let by = |k: &str, d: f64| match f.fighter.stats.get(k) { Some(Value::Num(n)) => *n, _ => d };
    let (tilt, smash) = (by("tiltTossMultiplier", 1.0), by("smashTossMultiplier", 1.2));
    let Some(p) = slots.get_mut("publish") else { return };
    p.push("self.exports.itemHeld = itemHeld;".into());
    p.push("self.exports.makeItem = makeItem; /*asked*/".into());
    if tilt != 1.0 || smash != 1.2 { p.push(format!("self.exports.tossBy = [{}, {}];", num(tilt), num(smash))); }
}

/// the projectiles whose entity another declaration that states something else is written as too
fn shares(f: &Fighting) -> BTreeSet<String> {
    let all = f.fighter.projectiles.entries();
    let link = |d: &Value| d.get("linkage_id").and_then(|v| v.str()).map(String::from);
    all.iter().filter(|(n, d)| all.iter().any(|(m, e)| m != n && format!("{e:?}") != format!("{d:?}") && {
        let (a, b) = (link(d).unwrap_or_else(|| n.clone()), link(e).unwrap_or_else(|| m.clone()));
        a == b || (f.entities.get(n).is_some() && f.entities.get(n) == f.entities.get(m))
    })).map(|(n, _)| n.clone()).collect()
}

fn r4(n: f64) -> f64 { (n * 1e4).round() / 1e4 }

fn num(n: f64) -> String { if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") } }

/// the move a fighter that takes powers swallows with, as its own clip states it: the clip whose
/// frame code takes the power (`KirbyPower = this.power`) is the move (each animation showing it,
/// by its label); the label over that frame is where it swallows, the label over the frame that
/// lets the one it holds out (`ejectOpponent`) where it spits, the `xframe` its first frame sets
/// what it is while it draws one in, and the field the power is read from is the one the source's
/// game hands it the swallowed one's power in
/// (`spit`: the label it spits from, and the frame of that animation it lets go on)
pub struct CopyMove { pub class: String, pub moves: Vec<String>, pub swallow: String, pub spit: Option<(String, u32)>, pub sucking: Option<String>, pub field: String }

/// the moves a fighter that copies another runs the code of (the ones `copy_power` rehearses)
const COPIED_MOVES: [&str; 2] = ["special_neutral", "special_neutral_air"];
/// how the clip a copied power wears is named, the power's name after it: the game asks a package
/// for it by that name itself, so no code of the package's writes it
pub(crate) const POWER_HAT: &str = "hat_";

/// a script and its copied move's code, with the content every function that code reaches looks up
/// found in the fighter's own files: `self` is another fighter while it runs
fn own_content(script: &str, moved: &str, as_played: &str) -> (String, String) {
    const HERE: &str = "self.getResource()";
    let word = crate::re!(r"[A-Za-z_]\w*");
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut open = false;
    for l in script.split_inclusive('\n') {
        let name = l.strip_prefix("function ").map(|r| r.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>());
        if let Some(n) = name { parts.push((n, String::new())); open = true; }
        else if !open || parts.is_empty() { parts.push((String::new(), String::new())); open = true; }
        if let Some(p) = parts.last_mut() { p.1.push_str(l); }
        if l.starts_with('}') || (l.starts_with("function ") && l.trim_end().ends_with('}')) { open = false; }
    }
    let mut reached: BTreeSet<&str> = word.find_iter(moved).map(|m| m.as_str()).collect();
    loop {
        let n = reached.len();
        for (name, t) in &parts { if !name.is_empty() && name != "initialize" && name != "update" && reached.contains(name.as_str()) { reached.extend(word.find_iter(t).map(|m| m.as_str())); } }
        if reached.len() == n { break }
    }
    let uses = moved.contains(HERE) || parts.iter().any(|(n, t)| !n.is_empty() && reached.contains(n.as_str()) && t.contains(HERE));
    // (and what it leaves to a timer or a listener is run as that fighter too, `asPlayed`)
    let theirs = |t: &str| [("self.addTimer", 2), ("self.addEventListener", 1), ("self.removeEventListener", 1), ("listenInMove", 1)].iter().fold(t.replace(HERE, "ownResource"), |t, (call, i)|
        compile::attack_calls::calls(&t, call, &mut |a| Some(format!("{call}({})", a.iter().enumerate().map(|(k, x)| if k == *i { format!("asPlayed({x})") } else { x.clone() }).collect::<Vec<_>>().join(", ")))));
    let out: String = parts.iter().map(|(n, t)| if !n.is_empty() && reached.contains(n.as_str()) { theirs(t) } else { t.clone() }).collect();
    let moved = theirs(moved);
    let moved = if out.contains("asPlayed(") || moved.contains("asPlayed(") { format!("{moved}\n\n{}", as_played.trim_end()) } else { moved };
    (out, if uses { format!("var ownResource = self.getResource();\n{moved}") } else { moved })
}

/// the code each frame of its copied moves runs, read back off its entity, as the cases of one
/// switch by animation and frame (a frame from 1, as the engine counts it)
fn move_code(entity: &Path) -> Vec<String> {
    let json: serde_json::Value = std::fs::read(entity).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let keys: BTreeMap<&str, &serde_json::Value> = json["keyframes"].as_array().map(|a| a.iter().filter_map(|k| Some((k["$id"].as_str()?, k))).collect()).unwrap_or_default();
    let layers: BTreeMap<&str, &serde_json::Value> = json["layers"].as_array().map(|a| a.iter().filter_map(|l| Some((l["$id"].as_str()?, l))).collect()).unwrap_or_default();
    let mut cases = Vec::new();
    for anim in json["animations"].as_array().into_iter().flatten() {
        let Some(name) = anim["name"].as_str().filter(|n| COPIED_MOVES.contains(n)) else { continue };
        for l in anim["layers"].as_array().into_iter().flatten().filter_map(|id| layers.get(id.as_str()?)).filter(|l| l["type"] == "FRAME_SCRIPT") {
            let mut at = 0;
            for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|id| keys.get(id.as_str()?)) {
                if let Some(code) = k["code"].as_str().filter(|c| !c.trim().is_empty()) {
                    cases.push(format!("\tcase {}:", compile::quote(&format!("{name}#{}", at + 1))));
                    cases.extend(code.lines().map(|c| format!("\t\t{c}")));
                }
                at += k["length"].as_u64().unwrap_or(1);
            }
        }
    }
    if cases.is_empty() { return cases }
    let mut out = vec!["switch (anim + \"#\" + frame) {".to_string()];
    out.extend(cases);
    out.push("}".into());
    out
}

/// the frame each animation of the entity first shows a hitbox on (from 1), as a script list of
/// [animation, frame] pairs: where a pose of its own lands its blow
fn strike_frames(entity: &Path) -> String {
    let json: serde_json::Value = std::fs::read(entity).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let keys: BTreeMap<&str, &serde_json::Value> = json["keyframes"].as_array().map(|a| a.iter().filter_map(|k| Some((k["$id"].as_str()?, k))).collect()).unwrap_or_default();
    let layers: BTreeMap<&str, &serde_json::Value> = json["layers"].as_array().map(|a| a.iter().filter_map(|l| Some((l["$id"].as_str()?, l))).collect()).unwrap_or_default();
    let mut out = Vec::new();
    for anim in json["animations"].as_array().into_iter().flatten() {
        let Some(name) = anim["name"].as_str() else { continue };
        let first = anim["layers"].as_array().into_iter().flatten().filter_map(|id| layers.get(id.as_str()?))
            .filter(|l| l["name"].as_str().is_some_and(|n| n.starts_with("hitbox")))
            .filter_map(|l| {
                let mut at = 0;
                for k in l["keyframes"].as_array()?.iter().filter_map(|id| keys.get(id.as_str()?)) {
                    if k["symbol"].is_string() { return Some(at + 1) }
                    at += k["length"].as_u64().unwrap_or(1);
                }
                None
            }).min();
        if let Some(n) = first { out.push(format!("[{}, {n}]", compile::quote(name))); }
    }
    format!("[{}]", out.join(", "))
}

/// whether its own code takes a power anywhere (`KirbyPower` written; the API's classes it carries
/// write it for whoever calls them)
fn writes_power(model: &crate::model::SourceModel, runtime: &crate::compile::runtime::Runtime) -> bool {
    use crate::model::ast::{Place, Stmt};
    let mut found = false;
    for c in model.classes.values().filter(|c| !runtime.provides(&c.name)) {
        for body in c.methods.iter().map(|m| &m.function.body).chain([&c.constructor.body]) {
            crate::compile::native::walk(body, &mut |st| if matches!(st, Stmt::Assign(Place::Member(_, n), _) if n == "KirbyPower") { found = true; });
        }
    }
    found
}

pub fn copy_move(f: &Fighting) -> Option<CopyMove> {
    use crate::model::ast::{Expr, Place, Stmt};
    for c in f.model.classes.values() {
        let Some(sym) = c.symbol else { continue };
        let labels = f.model.sprites.get(&sym).map(|sp| sp.labels.clone()).unwrap_or_default();
        let label_at = |frame: u32| labels.iter().filter(|(f0, _)| *f0 as u32 <= frame).max_by_key(|(f0, _)| *f0).map(|(_, l)| l.clone());
        let body_of = |m: &str| c.methods.iter().find(|x| x.name == m).map(|x| &x.function.body);
        let mut take: Option<(u32, String)> = None;
        let mut spit = None;
        let mut sucking = None;
        for fs in &c.frame_scripts {
            let Some(body) = body_of(&fs.method) else { continue };
            crate::compile::native::walk(body, &mut |st| match st {
                Stmt::Assign(Place::Member(_, n), Expr::Member(_, v)) if n == "KirbyPower" && take.is_none() => take = Some((fs.frame, v.clone())),
                Stmt::Assign(Place::Member(t, n), Expr::Str(v)) if fs.frame == 0 && n == "xframe" && matches!(t, Expr::This) => sucking = Some(v.clone()),
                _ => {}
            });
            crate::model::ast::walk_exprs(body, &mut |e| if let Expr::Call(g, _) = e {
                if matches!(&**g, Expr::Member(_, m) if matches!(m.as_str(), "ejectOpponent" | "shootOutOpponent")) && spit.is_none() {
                    let from = f.pieces.iter().filter(|p| p.sym == sym && p.head == 0 && p.from <= fs.frame + 1).map(|p| p.from).max().unwrap_or(1);
                    spit = label_at(fs.frame).map(|l| (l, 2 * (fs.frame + 1 - from) + 1));
                }
            });
        }
        let Some((frame, field)) = take else { continue };
        let swallow = label_at(frame)?;
        let mut moves: Vec<String> = Vec::new();
        for p in f.pieces.iter().filter(|p| p.sym == sym && !p.label.is_empty()) { if !moves.contains(&p.label) { moves.push(p.label.clone()); } }
        if moves.is_empty() { continue }
        return Some(CopyMove { class: c.name.clone(), moves, swallow, spit, sucking, field });
    }
    None
}

/// the power a fighter gives one that swallows it: the name its stats declare (`power`)
fn power_of(f: &Fighting) -> Option<String> {
    f.fighter.stats.get("power").and_then(|v| v.str()).filter(|p| !p.is_empty()).map(String::from)
}

/// what each labelled frame of a clip's code sets its own fields to, where it sets a plain value:
/// field -> (label, value as written)
fn root_fields(model: &SourceModel, class: &crate::model::ClassModel, sym: u16) -> BTreeMap<String, Vec<(String, String)>> {
    use crate::model::ast::{Expr, Place, Stmt};
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let Some(sprite) = model.sprites.get(&sym) else { return out };
    for (frame, label) in &sprite.labels {
        let Some(fs) = class.frame_scripts.iter().find(|fs| fs.frame as usize == *frame) else { continue };
        let Some(m) = class.methods.iter().find(|m| m.name == fs.method) else { continue };
        for st in &m.function.body {
            let Stmt::Assign(Place::Member(t, name), v) = st else { continue };
            if !matches!(t, Expr::This) { continue }
            let v = match v { Expr::Str(x) => compile::quote(x), Expr::Num(n) => n.to_string(), Expr::Int(n) => n.to_string(), Expr::Bool(b) => b.to_string(), Expr::Null => "null".into(), _ => continue };
            out.entry(name.clone()).or_default().push((label.clone(), v));
        }
    }
    out
}

/// where a clip its animations show starts, and what its frame code declares there
struct Entry { sym: u16, frame: u32, decls: Vec<String>, guard: Option<String> }

/// each clip class's fields, set back to what they start at on the first frame of each animation the
/// fighter comes to the clip in: not one nothing reads (`unread`), one its own code sets first, or one
/// that only the clip's earlier animation leads to. a clip its code sends back to its start, or shown
/// in one of the engine's own states, keeps what it has while it is still the one shown
fn clip_entries(f: &Fighting, w: &native::Written, unread: &BTreeSet<String>, frames: &BTreeMap<(u16, u32), String>, functions: &BTreeMap<String, String>) -> Vec<Entry> {
    let mut out = Vec::new();
    for (class, decls) in &w.frame_fields {
        let Some(c) = f.model.classes.get(class) else { continue };
        let Some(sym) = c.symbol else { continue };
        let pieces: Vec<&super::Piece> = f.pieces.iter().filter(|p| p.sym == sym).collect();
        // (a move's next animation: `strong_up_in` leads to `strong_up_attack`, `aerial_up` to its landing)
        let follows = |p: &super::Piece| pieces.iter().any(|q| q.from < p.from && q.label == p.label && {
            let base = q.fm_name.strip_suffix("_in").unwrap_or(&q.fm_name);
            p.fm_name.strip_prefix(base).is_some_and(|r| r.starts_with('_'))
        });
        let attack = pieces.iter().all(|p| f.fighter.attacks.get(&p.label).is_some());
        let sent_back = pieces.iter().filter(|p| !follows(p)).any(|p| {
            let starts: Vec<String> = f.model.sprites.get(&sym).map(|s| s.labels.iter().filter(|(at, _)| *at as u32 + 1 == p.from).map(|(_, l)| format!("stanceJump({}", compile::quote(l))).collect()).unwrap_or_default();
            frames.iter().filter(|((s, _), _)| *s == sym).map(|(_, c)| c).chain(functions.values()).any(|c| c.contains("toClipFrame(") || starts.iter().any(|s| c.contains(s)))
        });
        let at: BTreeSet<u32> = pieces.iter().filter(|p| !(attack && follows(p))).map(|p| p.from).collect();
        for frame in at {
            let code = frames.get(&(sym, frame)).map(String::as_str).unwrap_or("");
            let decls: Vec<String> = decls.iter().filter(|d| { let id = d.split(".set(").next().unwrap_or(""); !unread.contains(id) && !super::trim::sets_first(code, id, functions) }).cloned().collect();
            if decls.is_empty() { continue }
            out.push(Entry { sym, frame, decls, guard: (!attack || sent_back).then(|| class.clone()) });
        }
    }
    out
}

/// a zero x speed its frame code writes: in an animation it walks or runs in, the walk's own
/// starting speed (its declared accel_start of norm_xSpeed), as the source's walk applies it after
/// the code; anywhere else, zero
fn walk_starts(f: &Fighting, frames: &mut BTreeMap<(u16, u32), String>) {
    let walks: BTreeSet<&str> = crate::mappings::character_animation_template().iter().filter(|t| t.walks).map(|t| t.name.as_str()).collect();
    let stat = |k: &str| match f.fighter.stats.get(k) { Some(Value::Num(n)) => *n, _ => 0.0 };
    let start = num(stat("accel_start") * stat("norm_xSpeed") * f.units.speed);
    let pattern = regex::Regex::new(r"self\.setXSpeed\(([^;]*?) /\*walk\*/\)").expect("walk pattern");
    for ((sym, frame), code) in frames.iter_mut() {
        if !code.contains("/*walk*/") { continue }
        let walking = f.pieces.iter().any(|p| p.sym == *sym && *frame >= p.from && *frame < p.from + p.frames && walks.contains(p.fm_name.as_str()));
        *code = pattern.replace_all(code, |c: &regex::Captures| {
            let v = &c[1];
            // (one written anywhere lets a held zero go, which nothing holds otherwise)
            if !walking && start == "0" && v.parse::<f64>().is_ok_and(|n| n != 0.0) { format!("walkHold(false); self.setXSpeed({v})") }
            else if !walking { format!("self.setXSpeed({v})") }
            // (a walk that starts from nothing: a zero holds it still until the next write)
            else if start == "0" && v.parse::<f64>().is_ok_and(|n| n == 0.0) { "walkHold(true); self.setXSpeed(0)".to_string() }
            else if start == "0" && v.parse::<f64>().is_ok() { format!("walkHold(false); self.setXSpeed({v})") }
            else if start == "0" { format!("walkHold({v} == 0); self.setXSpeed({v})") }
            else if v.parse::<f64>().is_ok_and(|n| n == 0.0) { format!("self.setXSpeed({start})") }
            else { format!("self.setXSpeed({v} == 0 ? {start} : {v})") }
        }).into_owned();
    }
    // (a walk that starts from nothing and holds a zero somewhere: any speed written outright lets
    // that zero go)
    if start == "0" && frames.values().any(|c| c.contains("walkHold(true)")) {
        let outright = regex::Regex::new(r"(^|[;{}\s])self\.setXSpeed\((-?[0-9.]+)\)").expect("speed pattern");
        for ((sym, frame), code) in frames.iter_mut() {
            let walking = f.pieces.iter().any(|p| p.sym == *sym && *frame >= p.from && *frame < p.from + p.frames && walks.contains(p.fm_name.as_str()));
            *code = outright.replace_all(code, |c: &regex::Captures| {
                if !c[2].parse::<f64>().is_ok_and(|n| n != 0.0) { return c[0].to_string() }
                // (in a walk, the speed takes the step the source's walk adds the frame it is written,
                // as the walk's own start does: a frame and a half of its acceleration, its way)
                if walking { format!("{}walkHold(false); self.setXSpeed({} + {}1.5 * self.getCharacterStat(\"walkSpeedAcceleration\"))", &c[1], &c[2], if c[2].starts_with('-') { "-" } else { "" }) }
                else { format!("{}walkHold(false); self.setXSpeed({})", &c[1], &c[2]) }
            }).into_owned();
        }
    }
}

/// its animations' stats with their attack metadata set: the last pass over the file, as the
/// others rewrite its lines field by field
/// (`meta`: each animation's metadata as `write` worked it out, the animation's name to its literal)
pub fn write_attack_meta(stats: &std::path::Path, meta: &BTreeMap<String, String>) -> anyhow::Result<()> {
    if meta.is_empty() { return Ok(()) }
    let Ok(text) = std::fs::read_to_string(stats) else { return Ok(()) };
    let out: Vec<String> = text.lines().map(|l| {
        let name = l.trim_start().split(':').next().unwrap_or("").trim();
        let Some(m) = meta.get(name).filter(|_| l.starts_with('\t') && !l.starts_with("\t\t")) else { return l.to_string() };
        let Some(c) = l.rfind('}') else { return l.to_string() };
        let body = l[..c].trim_end();
        let sep = if body.ends_with('{') { " " } else { ", " };
        format!("{body}{sep}metadata: {m} {}", &l[c..])
    }).collect();
    std::fs::write(stats, out.join("\n") + "\n")?;
    Ok(())
}

/// where it holds an item, frame by frame, as the engine's own box: a custom box (`CUSTOM_BOX_A`)
/// on each animation that places one, a box a pixel each way around the source's item box from
/// the frame it moves to on (`getCollisionBoxes(CollisionBoxType.CUSTOMA)`)
fn item_box_layers(entity: &std::path::Path, key: &str, pieces: &[Piece], size: f64) -> anyhow::Result<()> {
    let Ok(bytes) = std::fs::read(entity) else { return Ok(()) };
    let mut json: serde_json::Value = serde_json::from_slice(&bytes)?;
    let id = |s: String| crate::uuid_gen::det_uuid(&s);
    let lens: BTreeMap<String, u64> = json["keyframes"].as_array().map(|a| a.iter().filter_map(|k| Some((k["$id"].as_str()?.to_string(), k["length"].as_u64().unwrap_or(1)))).collect()).unwrap_or_default();
    let layer_len: BTreeMap<String, u64> = json["layers"].as_array().map(|a| a.iter().filter_map(|l| {
        Some((l["$id"].as_str()?.to_string(), l["keyframes"].as_array()?.iter().filter_map(|k| lens.get(k.as_str()?)).sum()))
    }).collect()).unwrap_or_default();
    let (mut keyframes, mut symbols, mut layers) = (Vec::new(), Vec::new(), Vec::new());
    let mut added: BTreeMap<String, String> = BTreeMap::new();
    for p in pieces.iter().filter(|p| !p.item_box.is_empty()) {
        if added.contains_key(&p.fm_name) { continue }
        let Some(anim) = json["animations"].as_array().and_then(|a| a.iter().find(|x| x["name"] == p.fm_name.as_str())) else { continue };
        let total = anim["layers"].as_array().map(|ls| ls.iter().filter_map(|l| layer_len.get(l.as_str()?)).copied().max().unwrap_or(0)).unwrap_or(0);
        if total == 0 { continue }
        let tag = format!("{key}::{}::itembox", p.fm_name);
        // (turned as the source's item box is on each frame, which turns the item it holds: the
        // engine reads it back as the box's `rotation`; a box held still is cut where it turns)
        let turn = turn_by_frame(&json, anim, "itembox0", &lens);
        let mut ids = Vec::new();
        for (n, (k, x, y)) in p.item_box.iter().enumerate() {
            let from = if n == 0 { 0 } else { (2 * k) as u64 };
            let to = p.item_box.get(n + 1).map(|(k, _, _)| (2 * k) as u64).unwrap_or(total).min(total);
            if to <= from { continue }
            let mut cut = from;
            while cut < to {
                let deg = turn.get(cut as usize).copied().unwrap_or(0.0);
                let mut end = cut + 1;
                while end < to && turn.get(end as usize).copied().unwrap_or(0.0) == deg { end += 1; }
                let part = if cut == from { String::new() } else { format!("@{cut}") };
                let sym = id(format!("{tag}::sym{n}{part}"));
                symbols.push(serde_json::json!({ "$id": sym, "alpha": 0.5, "color": "0x00ff00", "pivotX": 1.0, "pivotY": 1.0, "pluginMetadata": {},
                    "rotation": deg, "scaleX": 2.0, "scaleY": 2.0, "type": "COLLISION_BOX", "x": x * size - 1.0, "y": y * size - 1.0 }));
                let k = id(format!("{tag}::{n}{part}"));
                keyframes.push(serde_json::json!({ "$id": k, "length": end - cut, "pluginMetadata": {}, "symbol": sym, "tweenType": "LINEAR", "tweened": false, "type": "COLLISION_BOX" }));
                ids.push(k);
                cut = end;
            }
        }
        if ids.is_empty() { continue }
        let layer = id(format!("{tag}::layer"));
        // (beside a custom box a of the source's own)
        let on: Vec<&str> = anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).collect();
        let named: std::collections::BTreeSet<&str> = json["layers"].as_array().into_iter().flatten().filter(|l| l["$id"].as_str().is_some_and(|i| on.contains(&i))).filter_map(|l| l["name"].as_str()).collect();
        let index = (0..).find(|n| !named.contains(format!("customboxa{n}").as_str())).unwrap_or(0);
        layers.push(serde_json::json!({ "$id": layer, "defaultAlpha": 0.5, "defaultColor": "0x00ff00", "hidden": false, "locked": false, "name": format!("customboxa{index}"),
            "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "collisionBoxType": "CUSTOM_BOX_A", "index": index } }, "type": "COLLISION_BOX", "keyframes": ids }));
        added.insert(p.fm_name.clone(), layer);
    }
    if added.is_empty() { return Ok(()) }
    if let Some(a) = json["keyframes"].as_array_mut() { a.extend(keyframes); }
    if let Some(a) = json["symbols"].as_array_mut() { a.extend(symbols); }
    if let Some(a) = json["layers"].as_array_mut() { a.extend(layers); }
    if let Some(anims) = json["animations"].as_array_mut() {
        for a in anims.iter_mut() {
            let Some(l) = a["name"].as_str().and_then(|n| added.get(n)).cloned() else { continue };
            if let Some(ls) = a["layers"].as_array_mut() { ls.push(serde_json::Value::String(l)); }
        }
    }
    std::fs::write(entity, serde_json::to_string_pretty(&json)?)?;
    Ok(())
}

/// the label a piece's clip is on as it starts (the last at or before its first frame) and the ones
/// inside it, by the piece's own frame; none for a piece shown backwards or after a head
fn clip_label_data(model: &SourceModel, p: &Piece) -> Option<(Option<String>, Vec<(u32, String)>)> {
    if p.head != 0 { return None }
    let sprite = model.sprites.get(&p.sym)?;
    let mut labels: Vec<(u32, &str)> = sprite.labels.iter().map(|(f0, l)| (*f0 as u32 + 1, l.as_str())).collect();
    labels.sort();
    let before = labels.iter().rfind(|(fr, _)| *fr <= p.from).map(|(_, l)| l.to_string());
    let inside: Vec<(u32, String)> = labels.iter().filter(|(fr, _)| *fr > p.from && *fr < p.from + p.frames).map(|(fr, l)| (fr - p.from, l.to_string())).collect();
    if before.is_none() && inside.is_empty() { return None }
    Some((before, inside))
}

/// the turn of a box layer of an animation on each engine frame, in degrees from -180 to 180 (the
/// layer by its name; none, an empty list)
fn turn_by_frame(d: &serde_json::Value, anim: &serde_json::Value, layer: &str, lens: &BTreeMap<String, u64>) -> Vec<f64> {
    let find = |k: &str, id: &str| d[k].as_array().and_then(|a| a.iter().find(|x| x["$id"] == id)).cloned();
    let Some(l) = anim["layers"].as_array().into_iter().flatten().filter_map(|i| find("layers", i.as_str()?)).find(|l| l["name"] == layer) else { return Vec::new() };
    let mut out = Vec::new();
    for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|i| i.as_str()) {
        let deg = find("keyframes", k).and_then(|k| k["symbol"].as_str().and_then(|s| find("symbols", s)))
            .and_then(|s| s["rotation"].as_f64()).unwrap_or(0.0);
        let deg = (((deg + 180.0).rem_euclid(360.0) - 180.0) * 10.0).round() / 10.0;
        for _ in 0..lens.get(k).copied().unwrap_or(1) { out.push(deg); }
    }
    out
}

/// the box stats this engine has no field for that the fighter's own rules judge a hit by
/// (`fighter_rules.hx` `hits`), and the shield damage a box states, which a damage its code writes
/// later is a share of
pub(crate) const BOX_RULES: [&str; 15] = ["camShake", "hurtSelf", "hurtSelfShield", "meteorSFX", "shieldDamage", "hitLag", "bypassGrabbed", "bypassNonGrabbed", "hasEffect", "reverse_character", "poison", "poisonInterval", "poisonLength", "onlyAffectsAir", "onlyAffectsGround"];

/// whether a declared value states anything: a list or an object is not a stat, and false, 0 and -1 are
/// how the source says none
pub(super) fn stated(v: &Value) -> bool {
    match v { Value::Num(n) => *n != 0.0 && *n != -1.0, Value::Bool(b) => *b, Value::Str(s) => !s.is_empty(), _ => false }
}

/// the stats the boxes of these attacks state that nothing here takes, as gaps: each with how many
/// boxes state it (`hitbox_stats.jsonc`: no field, flag, rule or `unsaid`)
pub(super) fn boxes_left<'a>(attacks: impl Iterator<Item = &'a Value>) -> Vec<String> {
    let t = crate::mappings::character_hitbox_stats();
    let taken = |k: &str| BOX_RULES.contains(&k) || t.fields.iter().any(|f| f.ssf2_keys.iter().any(|s| s == k))
        || t.flags.iter().any(|f| f.ssf2_key == k) || t.same.iter().any(|f| f.ssf2_key == k) || t.named.iter().any(|f| f.ssf2_key == k)
        || t.stun.iter().any(|s| s.ssf2_key == k) || t.nothing(k) || t.bury.as_ref().is_some_and(|b| b.ssf2_key == k);
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, b) in attacks.filter_map(|a| a.get("attackBoxes")).flat_map(|b| b.entries()) {
        for (k, _) in b.entries().iter().filter(|(k, v)| stated(v) && !taken(k)) { *left.entry(k.as_str()).or_default() += 1; }
    }
    left.into_iter().map(|(k, n)| format!("declares {k} on {n} of its boxes, which this engine keeps none of")).collect()
}

/// what a fighter's box metadata carries: what its rules judge a hit by, and each stat this engine
/// has no field for (`hitbox_stats.jsonc` `no_counterpart`, `named`) that some code reads back
pub(crate) fn box_meta_keys(facts: &crate::compile::facts::Facts) -> Vec<String> {
    let t = crate::mappings::character_hitbox_stats();
    let mut box_keys: Vec<String> = BOX_RULES.iter().map(|k| k.to_string()).collect();
    for k in t.no_counterpart.iter().chain(t.named.iter().map(|n| &n.ssf2_key)) { if !box_keys.contains(k) && facts.reads_box(k) { box_keys.push(k.clone()); } }
    box_keys
}

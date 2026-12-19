//! What a clip placed inside another clip shows, at any depth.
//!
//! Every placed clip is an instance with a playhead of its own, run the way the player runs it.
//! Placed, it starts on its first frame and runs that frame's script; each frame after, it moves
//! on one (looping at its end) unless stopped, and the clips placed in it follow the frame it is
//! on: one still placed by the same placement carries on, one placed anew starts over. A
//! placement's `ratio` picks no frame (over the whole corpus it is the frame the clip was placed
//! on). What picks a frame or pauses a clip is code, and every frame script call that does so is
//! run here in the order the script makes it: `stop`, `play`, `gotoAndStop` and `gotoAndPlay` (by
//! label, by frame, or a step from `currentFrame`), `nextFrame`, `prevFrame`, showing, hiding or
//! removing itself, and the same calls made by a clip on a child it placed under a name. A call
//! whose argument is only known as the game runs (a field, a stat) moves nothing here.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use crate::abc_parser::AbcFile;
use crate::image_extractor::{ImageLocalMatrix, Level};
use crate::swf_timeline::{self, Placed, Tint};

/// Where a goto sends a playhead.
#[derive(Clone, Debug, PartialEq)]
enum To {
    Label(String),
    /// a frame, 1-based
    Frame(usize),
    /// a step from the frame it is on
    Step(i64),
}

/// One timeline call a frame script makes.
#[derive(Clone, Debug, PartialEq)]
enum Call {
    Stop,
    Play,
    Goto(To, bool),
    Shown(bool),
    Removed,
}

/// A clip's frame scripts: by 0-based frame, the calls made, each on the clip itself (`None`) or
/// on the child it placed under that name.
type Scripts = HashMap<usize, Vec<(Option<String>, Call)>>;

/// The calls a frame script makes, in order.
fn calls_of(code: &str) -> Option<Vec<(Option<String>, Call)>> {
    // a frame that decides by what it reads is the game's to run; a roll of the RNG is taken when
    // it goes the likelier way
    let roll = crate::re!(r"safeRandom\(\)\s*([<>])\s*([0-9]*\.?[0-9]+)");
    // (a test only of whether the clip is on the display list holds for every clip drawn)
    let placed = crate::re!(r"if \(\s*(?:(?:self\.|this\.)?(?:root|parent|stage)\s*!=\s*null\s*(?:&&\s*)?)+\)");
    let code = &placed.replace_all(code, "");
    if code.contains("if (") {
        let m = roll.captures(code)?;
        let t: f64 = m[2].parse().ok()?;
        if (if &m[1] == ">" { 1.0 - t } else { t }) < 0.5 { return Some(Vec::new()) }
    }
    let call = crate::re!(r#"(?:(?:self|this)\.)*(?:([A-Za-z_][A-Za-z0-9_]*)\.)?(gotoAndStop|gotoAndPlay|stop|play|nextFrame|prevFrame)\(([^()]*(?:\([^()]*\))?[^()]*)\)|(?:^|[\s;{(])(?:(?:self|this)\.)?visible\s*=\s*(true|false)\b|removeChild\(\s*(?:this|self)\s*\)"#);
    let step = crate::re!(r"^(?:(?:self|this)\.)?currentFrame\s*([+-])\s*(\d+)$");
    let mut out = Vec::new();
    for m in call.captures_iter(code) {
        if let Some(v) = m.get(4) { out.push((None, Call::Shown(v.as_str() == "true"))); continue }
        let Some(verb) = m.get(2) else { out.push((None, Call::Removed)); continue };
        let who = m.get(1).map(|w| w.as_str().to_string()).filter(|w| w != "parent" && w != "root");
        if m.get(1).is_some_and(|w| w.as_str() == "parent" || w.as_str() == "root") { continue }
        let arg = m[3].trim();
        let to = || -> Option<To> {
            if let Some(l) = arg.strip_prefix('"').and_then(|a| a.strip_suffix('"')) { return Some(To::Label(l.to_string())) }
            if let Ok(n) = arg.parse::<usize>() { return Some(To::Frame(n)) }
            let s = step.captures(arg)?;
            let k: i64 = s[2].parse().ok()?;
            Some(To::Step(if &s[1] == "-" { -k } else { k }))
        };
        let c = match verb.as_str() {
            "stop" => Call::Stop,
            "play" => Call::Play,
            "nextFrame" => Call::Goto(To::Step(1), true),
            "prevFrame" => Call::Goto(To::Step(-1), true),
            g => match to() { Some(t) => Call::Goto(t, g == "gotoAndStop"), None => continue },
        };
        out.push((who, c));
    }
    Some(out)
}

/// What a caller reads a placement as.
pub enum Kind {
    /// a picture, under this name
    Art(String),
    /// a clip to look inside
    Clip,
    /// nothing drawn
    Skip,
}

/// A picture a nested clip draws: the placed id, its name, where it lands (through every clip
/// above it, alpha included), its colour through those clips, each placement it goes through to
/// get there (outermost first; the last is a mask where it masks) and the mask it is drawn
/// through: the mask's id, its picture and where it lands.
pub struct Leaf {
    pub id: u16,
    pub name: String,
    pub matrix: ImageLocalMatrix,
    pub tint: Tint,
    pub path: Vec<Level>,
    pub mask: Option<Box<(u16, String, ImageLocalMatrix)>>,
}

/// A placed clip as it runs.
#[derive(Clone, Debug)]
pub struct Inst {
    id: u16,
    pos: usize,
    stopped: bool,
    shown: bool,
    /// taken off the display list by a call
    gone: bool,
    /// the clips it places now, by depth: (the placed id, the frame that placement was made on,
    /// the instance)
    kids: BTreeMap<u16, (u16, usize, Inst)>,
}

impl Inst {
    /// the clip it is
    pub fn id(&self) -> u16 { self.id }
    /// the frame it is on
    pub fn pos(&self) -> usize { self.pos }
    /// drawn (no call of its own or its parent's has hidden or removed it)
    pub fn shown(&self) -> bool { self.shown && !self.gone }
    /// taken off the display list by a call of its own or its parent's
    pub fn gone(&self) -> bool { self.gone }
    /// the clip `id` it places at `depth` now
    pub fn kid(&self, depth: u16, id: u16) -> Option<&Inst> {
        self.kids.get(&depth).filter(|(c, ..)| *c == id).map(|(_, _, k)| k)
    }
}

/// how many gotos one frame's scripts may chain (a script sending to a frame whose script sends on)
const MAX_CHAIN: u32 = 8;
const MAX_NEST: u32 = 16;

/// The package's clips, their timelines and their frame scripts.
pub struct Clips<'a> {
    sprites: BTreeMap<u16, &'a [swf::Tag<'a>]>,
    classes: HashMap<u16, String>,
    abcs: Cow<'a, [AbcFile]>,
    timelines: RefCell<HashMap<u16, Rc<Vec<Vec<Placed>>>>>,
    scripts: RefCell<HashMap<u16, Rc<(Scripts, HashMap<String, usize>)>>>,
    /// each clip's run from its placement, a state per frame since; and as an animation the
    /// fighter's own frames step (its own calls on itself left to the animation's cutting)
    runs: RefCell<HashMap<(u16, bool), Vec<Inst>>>,
}

impl<'a> Clips<'a> {
    pub fn new(swf: &'a swf::Swf<'a>, abcs: Cow<'a, [AbcFile]>) -> Self {
        let mut c = Clips {
            sprites: BTreeMap::new(), classes: HashMap::new(), abcs,
            timelines: Default::default(), scripts: Default::default(), runs: Default::default(),
        };
        for tag in &swf.tags {
            match tag {
                swf::Tag::DefineSprite(s) => { c.sprites.insert(s.id, &s.tags[..]); }
                swf::Tag::SymbolClass(links) => for k in links {
                    c.classes.insert(k.id, k.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string());
                },
                _ => {}
            }
        }
        c
    }

    /// The clips of a package already read apart: each clip's tags, the classes linked to them
    /// and the package's code.
    pub fn from_tags(sprites: impl IntoIterator<Item = (u16, &'a [swf::Tag<'a>])>,
                     classes: &BTreeMap<u16, String>, abcs: Cow<'a, [AbcFile]>) -> Self {
        Clips {
            sprites: sprites.into_iter().collect(),
            classes: classes.iter().map(|(k, v)| (*k, v.clone())).collect(),
            abcs, timelines: Default::default(), scripts: Default::default(), runs: Default::default(),
        }
    }

    /// As `new`, reading the package's code out of the same file.
    pub fn of(swf: &'a swf::Swf<'a>) -> Self {
        let abcs: Vec<AbcFile> = swf.tags.iter().filter_map(|t| match t {
            swf::Tag::DoAbc(d) => crate::abc_parser::parse(d).ok(),
            swf::Tag::DoAbc2(a) => crate::abc_parser::parse(a.data).ok(),
            _ => None,
        }).collect();
        Self::new(swf, Cow::Owned(abcs))
    }

    pub fn is_clip(&self, id: u16) -> bool { self.sprites.contains_key(&id) }

    pub fn class_of(&self, id: u16) -> Option<String> { self.classes.get(&id).cloned() }

    pub fn frames_of(&self, id: u16) -> Option<Rc<Vec<Vec<Placed>>>> {
        let sprite = self.sprites.get(&id)?;
        Some(self.timelines.borrow_mut().entry(id)
            .or_insert_with(|| Rc::new(swf_timeline::frames(sprite))).clone())
    }

    fn len_of(&self, id: u16) -> usize { self.frames_of(id).map(|f| f.len()).unwrap_or(1).max(1) }

    fn scripts_of(&self, id: u16) -> Rc<(Scripts, HashMap<String, usize>)> {
        if let Some(s) = self.scripts.borrow().get(&id) { return s.clone() }
        let mut scripts = Scripts::new();
        if let Some(class) = self.classes.get(&id) {
            for abc in self.abcs.iter() {
                for (f, code) in crate::abc_parser::extract_frame_scripts(abc, class) {
                    if let Some(c) = calls_of(&code) { scripts.entry((f as usize).saturating_sub(1)).or_default().extend(c) }
                }
            }
        }
        let mut labels = HashMap::new();
        let mut frame = 0usize;
        for tag in self.sprites.get(&id).copied().unwrap_or(&[]) {
            match tag {
                swf::Tag::FrameLabel(fl) => { labels.entry(fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string()).or_insert(frame); }
                swf::Tag::ShowFrame => frame += 1,
                _ => {}
            }
        }
        let s = Rc::new((scripts, labels));
        self.scripts.borrow_mut().insert(id, s.clone());
        s
    }

    /// a clip just placed: its first frame, the clips on it placed, its first frame's script run
    fn fresh(&self, id: u16, nest: u32) -> Inst {
        let mut i = Inst { id, pos: 0, stopped: false, shown: true, gone: false, kids: BTreeMap::new() };
        self.follow(&mut i, false, nest);
        self.script(&mut i, false, nest, 0);
        i
    }

    /// the clips `i` places on the frame it is on now: one still placed by the same placement
    /// carries on (stepped a frame when `step`), one placed anew starts over
    fn follow(&self, i: &mut Inst, step: bool, nest: u32) {
        if nest > MAX_NEST { return }
        let Some(tl) = self.frames_of(i.id) else { return };
        let mut kids = BTreeMap::new();
        for p in &tl[i.pos.min(tl.len() - 1)] {
            if !self.is_clip(p.char_id) { continue }
            let kid = match i.kids.remove(&p.depth) {
                Some((c, b, mut k)) if c == p.char_id && b == p.born => { if step { self.step(&mut k, false, nest + 1) } k }
                _ => self.fresh(p.char_id, nest + 1),
            };
            kids.insert(p.depth, (p.char_id, p.born, kid));
        }
        i.kids = kids;
    }

    /// a frame on: the playhead moves (unless stopped), its clips follow, its frame's script runs.
    /// `pinned` moves it one frame on whatever its own script says (an animation the fighter's
    /// frames step), so only its calls on its children are run.
    fn step(&self, i: &mut Inst, pinned: bool, nest: u32) {
        let len = self.len_of(i.id);
        if pinned || !i.stopped { i.pos = (i.pos + 1) % len }
        self.follow(i, true, nest);
        self.script(i, pinned, nest, 0);
    }

    /// the frame `i` is on runs its script
    fn script(&self, i: &mut Inst, pinned: bool, nest: u32, chain: u32) {
        let s = self.scripts_of(i.id);
        let Some(calls) = s.0.get(&i.pos) else { return };
        // a goto lets the rest of this script run, then the script of the frame it landed on
        let mut moved = false;
        for (who, call) in calls.clone() {
            match who {
                None if pinned => {}
                None => moved |= self.apply(i, &call, nest) == Some(true),
                Some(name) => {
                    let Some(tl) = self.frames_of(i.id) else { continue };
                    let Some(depth) = tl[i.pos.min(tl.len() - 1)].iter().find(|p| p.name.as_deref() == Some(name.as_str())).map(|p| p.depth) else { continue };
                    if let Some((_, _, kid)) = i.kids.get_mut(&depth) {
                        if self.apply(kid, &call, nest + 1) == Some(true) { self.script(kid, false, nest + 1, chain + 1) }
                    }
                }
            }
        }
        if moved && chain < MAX_CHAIN { self.script(i, false, nest, chain + 1) }
    }

    /// one call on `i`; `Some(true)` when it moved the playhead (its clips then follow the new frame)
    fn apply(&self, i: &mut Inst, call: &Call, nest: u32) -> Option<bool> {
        match call {
            Call::Stop => i.stopped = true,
            Call::Play => i.stopped = false,
            Call::Shown(v) => i.shown = *v,
            Call::Removed => { i.gone = true; i.stopped = true }
            Call::Goto(to, stop) => {
                let len = self.len_of(i.id);
                let at = match to {
                    To::Label(l) => *self.scripts_of(i.id).1.get(l)?,
                    To::Frame(n) => n.saturating_sub(1).min(len - 1),
                    To::Step(k) => (i.pos as i64 + k).clamp(0, len as i64 - 1) as usize,
                };
                i.stopped = *stop;
                i.pos = at;
                self.follow(i, false, nest);
                return Some(true);
            }
        }
        Some(false)
    }

    /// clip `id`'s instance `age` frames after it was placed (`pinned`: stepped as an animation)
    fn state(&self, id: u16, age: usize, pinned: bool) -> Inst {
        let mut runs = self.runs.borrow_mut();
        let run = runs.entry((id, pinned)).or_default();
        if run.is_empty() { run.push(self.fresh_as(id, pinned)) }
        while run.len() <= age {
            let mut next = run.last().cloned().unwrap();
            self.step(&mut next, pinned, 0);
            run.push(next);
        }
        run[age].clone()
    }

    fn fresh_as(&self, id: u16, pinned: bool) -> Inst {
        if !pinned { return self.fresh(id, 0) }
        let mut i = Inst { id, pos: 0, stopped: false, shown: true, gone: false, kids: BTreeMap::new() };
        self.follow(&mut i, false, 0);
        self.script(&mut i, true, 0, 0);
        i
    }

    /// Clip `id` as it runs `age` frames after it was placed (`pinned`: stepped one frame a frame
    /// whatever its own calls on itself say, its calls on its children still run).
    pub fn run(&self, id: u16, age: usize, pinned: bool) -> Inst { self.state(id, age, pinned) }

    /// The clips animation `anim` places that keep a clock of their own: each placed on every one of
    /// its frames by one placement in one colour, that is not where a bake of the animation's
    /// frames would put it. the animation is run as it plays, its own calls followed, and a clip is
    /// one when the animation shows one of its frames twice with the clip in two states: it ran on
    /// through a loop its animation's code did not start it over at, or it played on while that
    /// code held the animation on a frame. (the depth, the placement on each frame)
    pub fn own_clocks(&self, anim: u16) -> Vec<(u16, Vec<Placed>)> {
        let Some(tl) = self.frames_of(anim) else { return Vec::new() };
        let len = tl.len();
        if len == 0 { return Vec::new() }
        let look = |p: &Placed| format!("{} {} {:?} {}", p.char_id, p.born, p.tint, p.visible);
        let mut out = Vec::new();
        for p in &tl[0] {
            if !self.is_clip(p.char_id) || p.clip_depth.is_some() { continue }
            let track: Vec<Placed> = tl.iter().filter_map(|fr| fr.iter().find(|q| q.depth == p.depth && look(q) == look(p)).cloned()).collect();
            if track.len() != len { continue }
            // (long enough for the animation to come round again, and the clip twice over)
            let span = 2 * len + 2 * self.len_of(p.char_id);
            let mut seen: BTreeMap<usize, String> = BTreeMap::new();
            let own = (0..span).any(|age| {
                let i = self.state(anim, age, false);
                let kid = i.kids.get(&p.depth).map(|(_, _, k)| format!("{k:?}")).unwrap_or_default();
                seen.entry(i.pos).or_insert_with(|| kid.clone()) != &kid
            });
            if own { out.push((p.depth, track)) }
        }
        out
    }

    /// Where clip `id`'s playhead is `age` frames after it was placed, and whether it is shown.
    pub fn playhead(&self, id: u16, age: usize) -> (usize, bool) {
        let i = self.state(id, age, false);
        (i.pos, i.shown())
    }

    /// The pictures clip `id` draws `age` frames after it was placed, through `at` and `tint`,
    /// back to front. `kind` says what each placement is to the caller.
    pub fn leaves(&self, id: u16, age: usize, at: &ImageLocalMatrix, tint: &Tint,
                  kind: &dyn Fn(&Placed) -> Kind, out: &mut Vec<Leaf>) {
        let i = self.state(id, age, false);
        self.emit(&i, at, tint, kind, 0, &[], None, out)
    }

    /// The pictures the clip at `depth` of animation `anim` draws on the animation's frame
    /// `frame`, the animation stepped one frame a frame and its scripts' calls on its children run.
    #[allow(clippy::too_many_arguments)]
    pub fn kid_leaves(&self, anim: u16, frame: usize, depth: u16, at: &ImageLocalMatrix, tint: &Tint,
                      kind: &dyn Fn(&Placed) -> Kind, out: &mut Vec<Leaf>) {
        let i = self.state(anim, frame, true);
        if let Some((_, _, kid)) = i.kids.get(&depth) { self.emit(kid, at, tint, kind, 1, &[], None, out) }
    }

    /// (a mask that is a picture is drawn as a leaf of its own, its path's last placement saying
    /// what it masks; every other leaf names the mask over it, in its own clip or the nearest
    /// clip above it that has one)
    #[allow(clippy::too_many_arguments)]
    fn emit(&self, i: &Inst, at: &ImageLocalMatrix, tint: &Tint, kind: &dyn Fn(&Placed) -> Kind, nest: u32,
            path: &[Level], outer: Option<&(u16, String, ImageLocalMatrix)>, out: &mut Vec<Leaf>) {
        if nest > MAX_NEST || !i.shown() { return }
        let Some(tl) = self.frames_of(i.id) else { return };
        let frame = &tl[i.pos.min(tl.len() - 1)];
        let local = |p: &Placed| ImageLocalMatrix::from_abcd(p.matrix.a, p.matrix.b, p.matrix.c, p.matrix.d, p.matrix.tx, p.matrix.ty);
        for p in frame {
            if !p.visible || p.name.as_deref().is_some_and(|n| crate::sprite_parser::BoxType::from_instance_name(n).is_some()) { continue }
            let own = local(p);
            let mut m = at.compose(&own);
            m.alpha = at.alpha * p.alpha;
            let t = p.tint.unwrap_or(Tint::ID).under(tint);
            let here: Vec<Level> = path.iter().copied().chain(std::iter::once(Level {
                clip: i.id, frame: i.pos as u16, depth: p.depth, matrix: [own.a, own.b, own.c, own.d, own.tx, own.ty], clips: p.clip_depth,
            })).collect();
            let mask = if p.clip_depth.is_some() { None } else {
                frame.iter().find(|q| q.clip_depth.is_some_and(|to| q.depth < p.depth && p.depth <= to))
                    .and_then(|q| match kind(q) { Kind::Art(n) => Some(Box::new((q.char_id, n, at.compose(&local(q))))), _ => None })
                    .or_else(|| outer.map(|o| Box::new(o.clone())))
            };
            match kind(p) {
                Kind::Skip => {}
                Kind::Art(name) => out.push(Leaf { id: p.char_id, name, matrix: m, tint: t, path: here, mask }),
                Kind::Clip if p.clip_depth.is_none() => if let Some((_, _, kid)) = i.kids.get(&p.depth) {
                    self.emit(kid, &m, &t, kind, nest + 1, &here, mask.as_deref(), out)
                },
                Kind::Clip => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_script_reads_as_its_calls_in_order() {
        let c = calls_of("self.stop();\nspark.gotoAndStop(3);\nself.gotoAndPlay(\"loop\");").unwrap();
        assert_eq!(c, vec![
            (None, Call::Stop),
            (Some("spark".into()), Call::Goto(To::Frame(3), true)),
            (None, Call::Goto(To::Label("loop".into()), false)),
        ]);
        let c = calls_of("self.gotoAndStop(self.currentFrame - 1);").unwrap();
        assert_eq!(c, vec![(None, Call::Goto(To::Step(-1), true))]);
        let c = calls_of("self.stop();\nself.parent.removeChild(self);").unwrap();
        assert_eq!(c, vec![(None, Call::Stop), (None, Call::Removed)]);
    }

    #[test]
    fn a_frame_deciding_by_what_it_reads_moves_nothing() {
        assert_eq!(calls_of("if (self.x > 3) {\n self.gotoAndStop(2);\n}"), None);
        // a test of being on the display list passes for a clip that is drawn
        assert_eq!(calls_of("if (root != null && parent != null) {\n parent.removeChild(self);\n}").unwrap(), vec![(None, Call::Removed)]);
        // a roll taken the likelier way runs
        assert_eq!(calls_of("if (safeRandom() > 0.2) {\n self.gotoAndPlay(\"a\");\n}").unwrap(),
                   vec![(None, Call::Goto(To::Label("a".into()), false))]);
    }

    fn place(id: u16, depth: u16) -> swf::Tag<'static> {
        swf::Tag::PlaceObject(Box::new(swf::PlaceObject {
            version: 2, action: swf::PlaceObjectAction::Place(id), depth, matrix: None,
            color_transform: None, ratio: None, name: None, clip_depth: None, class_name: None,
            filters: None, background_color: None, blend_mode: None, clip_actions: None,
            has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None,
        }))
    }

    fn frames(n: usize) -> Vec<swf::Tag<'static>> { (0..n).map(|_| swf::Tag::ShowFrame).collect() }

    #[test]
    fn a_clip_out_of_step_with_its_animations_loop_keeps_its_own_clock() {
        // kids of 7, 4 and 2 frames, each placed through a 4-frame animation of its own; and a
        // 7-frame kid the animation takes away before its end
        let mut a = vec![place(10, 1)]; a.extend(frames(4));
        let mut b = vec![place(11, 1)]; b.extend(frames(4));
        let mut c = vec![place(12, 1)]; c.extend(frames(4));
        let mut d = vec![place(10, 1), swf::Tag::ShowFrame, swf::Tag::ShowFrame,
                         swf::Tag::RemoveObject(swf::RemoveObject { depth: 1, character_id: None }), swf::Tag::ShowFrame];
        d.push(swf::Tag::ShowFrame);
        let (k7, k4, k2) = (frames(7), frames(4), frames(2));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (2, &b), (3, &c), (4, &d), (10, &k7), (11, &k4), (12, &k2)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let own = |anim| clips.own_clocks(anim).into_iter().map(|(depth, track)| (depth, track.len())).collect::<Vec<_>>();
        assert_eq!(own(1), vec![(1, 4)]);
        assert_eq!(own(2), vec![]);
        assert_eq!(own(3), vec![]);
        assert_eq!(own(4), vec![]);
    }

    #[test]
    fn a_goto_by_a_value_known_only_in_play_is_left_out() {
        assert_eq!(calls_of("food.gotoAndStop(self.foodstuff);").unwrap(), vec![]);
    }
}


//! What a clip placed inside another clip shows, at any depth.
//!
//! Every placed clip is an instance with a playhead of its own, run the way the player runs it.
//! Placed, it starts on its first frame; each frame after, it moves on one (looping at its end)
//! unless stopped, and the clips placed in it follow the frame it is on: one still placed by the
//! same placement carries on, one placed anew starts over. A frame's script runs when the playhead
//! arrives on the frame (placed on it, stepped or looped round to it, sent to it), a clip's before
//! the scripts of the clips it places, and not again while the playhead stays there: a clip of
//! one frame runs its script once. A placement's `ratio` picks no frame (over the whole corpus it
//! is the frame the clip was placed on). What picks a frame or pauses a clip is code, and every
//! frame script call that does so is run here in the order the script makes it: `stop`, `play`,
//! `gotoAndStop` and `gotoAndPlay` (by label, by frame, or a step from `currentFrame`),
//! `nextFrame`, `prevFrame`, showing, hiding or removing a clip, each made on the clip itself, on
//! a child it placed under a name, on a clip further down a chain of such names, or on the clip
//! above (`parent`), which makes it once the script that asked has run. The calls are read from
//! the script's statements, each with the test it sits under: a test of being on the display
//! list holds, a roll of the RNG goes the likelier way, and a branch only the game can pick is
//! not run, nor is anything after a `return` such a branch may make. A call whose argument is
//! only known as the game runs (a field, a stat) moves nothing here, nor does one on anything
//! that is not a clip of this timeline.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use crate::abc_parser::{odds, AbcFile, Rolls};
use crate::decompiler::{Expr, Stmt};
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

/// Who a call is made on: the names down to it from the clip whose script makes it (none: that
/// clip itself).
type Who = Vec<String>;

/// A clip's frame scripts: by 0-based frame, the calls made and who each is made on.
type Scripts = HashMap<usize, Vec<(Who, Call)>>;

/// What the reading of a script holds so far: the clip each local is, and the rolls made.
#[derive(Clone, Default)]
struct Held { clips: HashMap<u32, Who>, rolls: Rolls }

/// The clip an expression names. (a child's `parent` is the clip that placed it; the clip's own
/// stays in the names, a call on it being one made on the clip above) `methods`: the methods and
/// functions the package's own code declares.
fn clip_of(e: &Expr, held: &Held, methods: &HashSet<String>) -> Option<Who> {
    match e {
        Expr::This => Some(Vec::new()),
        Expr::GetLex(n) => Some(vec![n.clone()]),
        Expr::GetProperty(o, n) => {
            let mut who = clip_of(o, held, methods)?;
            if n == "parent" && who.last().is_some_and(|l| l != "parent") { who.pop(); } else { who.push(n.clone()) }
            Some(who)
        }
        Expr::Local(n) => held.clips.get(n).cloned(),
        // a clip read as a type is that clip: `x as T`, and `T(x)`, which is written as a call of
        // one argument: a call of the package's own method or function is no type
        Expr::BinOp("as", x, _) => clip_of(x, held, methods),
        Expr::Call(o, n, args) => match (&**o, args.as_slice()) {
            (_, [Expr::Str(name)]) if n == "getChildByName" => {
                let mut who = clip_of(o, held, methods)?;
                who.push(name.clone());
                Some(who)
            }
            (Expr::This, [x]) if !methods.contains(n) => clip_of(x, held, methods),
            _ => None,
        },
        _ => None,
    }
}

/// The timeline calls a frame script makes, in the order it makes them, onto `out`; true when
/// the script has ended, or may have (a `return` under a test only the game can settle).
fn calls_of(stmts: &[Stmt], held: &mut Held, methods: &HashSet<String>, out: &mut Vec<(Who, Call)>) -> bool {
    // a clip that is drawn is on the display list
    let listed = |e: &Expr| match e {
        Expr::GetLex(n) => matches!(n.as_str(), "parent" | "root" | "stage"),
        Expr::GetProperty(o, n) => matches!(**o, Expr::This) && matches!(n.as_str(), "parent" | "root" | "stage"),
        _ => false,
    };
    let known = |e: &Expr| match e {
        Expr::BinOp(op @ ("==" | "!="), a, b)
            if (listed(a) && matches!(**b, Expr::Null)) || (listed(b) && matches!(**a, Expr::Null)) => Some(op.starts_with('!')),
        e => listed(e).then_some(true),
    };
    for s in stmts {
        held.rolls.note(s);
        match s {
            Stmt::Return(_) => return true,
            Stmt::VarDecl(n, e) => match clip_of(e, held, methods) { Some(clip) => { held.clips.insert(*n, clip); } None => { held.clips.remove(n); } },
            Stmt::SetProp(o, prop, Expr::Bool(v)) if prop == "visible" => {
                if let Some(who) = clip_of(o, held, methods) { out.push((who, Call::Shown(*v))) }
            }
            Stmt::Expr(Expr::Call(o, verb, args)) => {
                let Some(who) = clip_of(o, held, methods) else { continue };
                // the frame the called clip is on, read off that same clip
                let here = |e: &Expr| clip_of(e, held, methods).is_some_and(|mut w| w.pop().as_deref() == Some("currentFrame") && w == who);
                let whole = |k: &f64| (k.fract() == 0.0 && k.abs() < 1e9).then_some(*k as i64);
                let call = match (verb.as_str(), args.as_slice()) {
                    ("stop", []) => Call::Stop,
                    ("play", []) => Call::Play,
                    ("nextFrame", []) => Call::Goto(To::Step(1), true),
                    ("prevFrame", []) => Call::Goto(To::Step(-1), true),
                    ("gotoAndStop" | "gotoAndPlay", [to, ..]) => {
                        let to = match to {
                            Expr::Str(l) => Some(To::Label(l.clone())),
                            Expr::Num(n) => whole(n).filter(|n| *n >= 0).map(|n| To::Frame(n as usize)),
                            Expr::BinOp(op @ ("+" | "-"), a, b) => match (&**a, &**b) {
                                (f, Expr::Num(k)) if here(f) => whole(k).map(|k| To::Step(if *op == "-" { -k } else { k })),
                                (Expr::Num(k), f) if *op == "+" && here(f) => whole(k).map(To::Step),
                                _ => None,
                            },
                            f if here(f) => Some(To::Step(0)),
                            _ => None,
                        };
                        match to { Some(to) => Call::Goto(to, verb == "gotoAndStop"), None => continue }
                    }
                    ("removeChild", [gone]) => {
                        // (a clip is taken off the list by the clip it is placed in)
                        let Some(gone) = clip_of(gone, held, methods) else { continue };
                        let mut placed_in = gone.clone();
                        if placed_in.last().is_some_and(|l| l != "parent") { placed_in.pop(); } else { placed_in.push("parent".to_string()) }
                        if who == placed_in { out.push((gone, Call::Removed)) }
                        continue
                    }
                    _ => continue,
                };
                out.push((who, call));
            }
            Stmt::If(test, then, other) => match odds(test, &held.rolls, &known) {
                // (a roll goes the likelier way)
                Some(p) => if calls_of(if p >= 0.5 { then } else { other }, held, methods, out) { return true },
                // a branch only the game can pick is not run: where one may end the script,
                // nothing after it is known to run, and what it leaves held is not known either
                None => {
                    if calls_of(then, &mut held.clone(), methods, &mut Vec::new()) || calls_of(other, &mut held.clone(), methods, &mut Vec::new()) { return true }
                    *held = Held::default();
                }
            },
            Stmt::While(_, body) => {
                if calls_of(body, &mut held.clone(), methods, &mut Vec::new()) { return true }
                *held = Held::default();
            }
            _ => {}
        }
    }
    false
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
/// get there (outermost first; one of them is a mask where it is a mask's picture) and every mask
/// it is drawn through, outermost first: it shows where all of them let it. A mask is each
/// picture it cuts with (the id, the picture and where it lands), and lets through what any of
/// them covers.
pub struct Leaf {
    pub id: u16,
    pub name: String,
    pub matrix: ImageLocalMatrix,
    pub tint: Tint,
    pub path: Vec<Level>,
    pub masks: Vec<Vec<(u16, String, ImageLocalMatrix)>>,
}

/// A placed clip as it runs.
#[derive(Clone, Debug)]
pub struct Inst {
    id: u16,
    pos: usize,
    stopped: bool,
    shown: bool,
    /// taken off the display list by a call: its placement puts a new clip there when the clip it
    /// is in goes back to a frame that has it
    gone: bool,
    /// arrived on its frame, that frame's script still to run
    due: bool,
    /// whether it was shown once the scripts of the frame it was placed on had run (none: they
    /// have yet to)
    seen: Option<bool>,
    /// the clips it places now, by depth: (the placed id, the frame that placement was made on,
    /// the instance)
    kids: BTreeMap<u16, (u16, usize, Inst)>,
}

/// (how a clip was when it was placed is no part of how it is now: two clips alike but for that
/// are in one state)
impl PartialEq for Inst {
    fn eq(&self, o: &Self) -> bool {
        let Inst { id, pos, stopped, shown, gone, due, seen: _, kids } = self;
        (id, pos, stopped, shown, gone, due, kids) == (&o.id, &o.pos, &o.stopped, &o.shown, &o.gone, &o.due, &o.kids)
    }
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
    /// shown when it was placed: no call made on the frame it was placed on, its own or one of
    /// the clips around it, hid or removed it
    pub fn shown_as_placed(&self) -> bool { self.seen.unwrap_or(true) }
    /// every script of the frame has run: a clip placed on it, here or under, was placed as it is
    fn settle(&mut self) {
        self.seen.get_or_insert(self.shown && !self.gone);
        for (_, _, kid) in self.kids.values_mut() { kid.settle() }
    }
    /// the clip `id` it places at `depth` now
    pub fn kid(&self, depth: u16, id: u16) -> Option<&Inst> {
        self.kids.get(&depth).filter(|(c, ..)| *c == id).map(|(_, _, k)| k)
    }
}

/// how many gotos one frame's scripts may chain (a script sending to a frame whose script sends on)
const MAX_CHAIN: u32 = 8;
const MAX_NEST: u32 = 16;
/// how many frames apart a run's kept states are
const KEPT_EVERY: usize = 32;

/// A clip's run from its placement: its state every `KEPT_EVERY` frames, and the one last asked
/// for with its age. A later age is stepped to from that one, an earlier one from the kept state
/// before it.
struct Run {
    kept: Vec<Rc<Inst>>,
    age: usize,
    now: Rc<Inst>,
}

/// The package's clips, their timelines and their frame scripts.
pub struct Clips<'a> {
    sprites: BTreeMap<u16, &'a [swf::Tag<'a>]>,
    classes: HashMap<u16, String>,
    abcs: Cow<'a, [AbcFile]>,
    /// the methods and functions the package's code declares, by name
    methods: OnceCell<HashSet<String>>,
    timelines: RefCell<HashMap<u16, Rc<Vec<Vec<Placed>>>>>,
    scripts: RefCell<HashMap<u16, Rc<(Scripts, HashMap<String, usize>)>>>,
    /// each clip's run from its placement; and as an animation the fighter's own frames step
    /// (its own calls on itself left to the animation's cutting)
    runs: RefCell<HashMap<(u16, bool), Run>>,
}

impl<'a> Clips<'a> {
    pub fn new(swf: &'a swf::Swf<'a>, abcs: Cow<'a, [AbcFile]>) -> Self {
        let mut c = Clips {
            sprites: BTreeMap::new(), classes: HashMap::new(), abcs, methods: OnceCell::new(),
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
            abcs, methods: OnceCell::new(), timelines: Default::default(), scripts: Default::default(), runs: Default::default(),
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
            // (a trait of kind 1 is a method, of kind 5 a function)
            let methods = self.methods.get_or_init(|| self.abcs.iter().flat_map(|abc| {
                abc.classes.iter().flat_map(|c| c.instance_methods.iter().chain(&c.class_methods)).chain(abc.scripts.iter().flat_map(|s| &s.traits))
            }).filter(|t| matches!(t.kind, 1 | 5)).map(|t| t.name.clone()).collect());
            // (the class's method for a frame is named for it, 1-based)
            for abc in self.abcs.iter() {
                for t in abc.classes.iter().filter(|c| &c.name == class).flat_map(|c| &c.instance_methods) {
                    let Some(frame) = t.name.strip_prefix("frame").and_then(|n| n.parse::<usize>().ok()) else { continue };
                    let Some(body) = abc.method_bodies.iter().find(|b| b.method_idx == t.method_idx) else { continue };
                    let stmts = crate::decompiler::statements(body, abc, &t.name, &[]);
                    calls_of(&stmts, &mut Held::default(), methods, scripts.entry(frame.saturating_sub(1)).or_default());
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

    /// a clip just placed: on its first frame, the clips on it placed, each one's script to run
    fn placed(&self, id: u16, nest: u32) -> Inst {
        let mut i = Inst { id, pos: 0, stopped: false, shown: true, gone: false, due: true, seen: None, kids: BTreeMap::new() };
        self.follow(&mut i, false, false, nest);
        i
    }

    /// the clips `i` places on the frame it is on now: one still placed by the same placement
    /// carries on (moved a frame on when `step`), one placed anew starts over. `back`: the
    /// playhead came to this frame from a later one, which places anew a clip a call took away
    fn follow(&self, i: &mut Inst, step: bool, back: bool, nest: u32) {
        if nest > MAX_NEST { return }
        let Some(tl) = self.frames_of(i.id) else { return };
        let mut kids = BTreeMap::new();
        for p in &tl[i.pos.min(tl.len() - 1)] {
            if !self.is_clip(p.char_id) { continue }
            let kid = match i.kids.remove(&p.depth) {
                Some((c, b, mut k)) if c == p.char_id && b == p.born && !(back && k.gone) => { if step { self.advance(&mut k, false, nest + 1) } k }
                _ => self.placed(p.char_id, nest + 1),
            };
            kids.insert(p.depth, (p.char_id, p.born, kid));
        }
        i.kids = kids;
    }

    /// a frame on: the playhead moves unless stopped (a clip of one frame has nowhere to move
    /// to, so it arrives nowhere), and its clips follow. `pinned` moves it whatever its own
    /// script said (an animation the fighter's frames step).
    fn advance(&self, i: &mut Inst, pinned: bool, nest: u32) {
        let (len, was) = (self.len_of(i.id), i.pos);
        if (pinned || !i.stopped) && len > 1 {
            i.pos = (i.pos + 1) % len;
            i.due = true;
        }
        self.follow(i, true, i.pos < was, nest);
    }

    /// every script waiting at `i` and under it runs: its own frame's, then those of the clips
    /// it places, back to front; what those call on `i` is made after them, and a script that
    /// leaves waiting runs in turn. `pinned` runs no call on `i` itself. the calls made on the
    /// clips above `i` are handed back, each as the clip `i` is placed in would make it.
    fn scripts(&self, i: &mut Inst, pinned: bool, nest: u32) -> Vec<(Who, Call)> {
        let s = self.scripts_of(i.id);
        let mut up = Vec::new();
        // a goto lets the rest of its script run, then the script of the frame it landed on
        let mut chain = 0;
        loop {
            while std::mem::take(&mut i.due) && chain <= MAX_CHAIN {
                chain += 1;
                let Some(calls) = s.0.get(&i.pos) else { break };
                // (a call that threw ends the script there)
                for (who, call) in calls { if self.make(i, who, call, pinned, nest, &mut up).is_none() { break } }
            }
            i.due = false;
            let mut back = Vec::new();
            for (_, _, kid) in i.kids.values_mut() { back.extend(self.scripts(kid, false, nest + 1)) }
            if back.is_empty() || chain > MAX_CHAIN { break }
            chain += 1;
            for (who, call) in &back { self.make(i, who, call, pinned, nest, &mut up); }
        }
        up
    }

    /// one call a script of clip `i` makes on the clip `who` names from it: on `i` itself, on a
    /// clip above (onto `up`), or passed down to the clip placed under the first name on the
    /// frame `i` is on (nothing where there is none). `None` where it threw: a goto to a label
    /// the clip has not.
    fn make(&self, i: &mut Inst, who: &[String], call: &Call, pinned: bool, nest: u32, up: &mut Vec<(Who, Call)>) -> Option<()> {
        let Some((name, rest)) = who.split_first() else {
            if pinned { return Some(()) }
            match call {
                Call::Stop => i.stopped = true,
                Call::Play => i.stopped = false,
                Call::Shown(v) => i.shown = *v,
                Call::Removed => { i.gone = true; i.stopped = true }
                Call::Goto(to, stop) => {
                    let len = self.len_of(i.id);
                    let at = match to {
                        To::Label(l) => (*self.scripts_of(i.id).1.get(l)?).min(len - 1),
                        To::Frame(n) => n.saturating_sub(1).min(len - 1),
                        To::Step(k) => (i.pos as i64 + k).clamp(0, len as i64 - 1) as usize,
                    };
                    i.stopped = *stop;
                    // (sent to the frame it is on, it arrives nowhere)
                    if at != i.pos {
                        let back = at < i.pos;
                        i.pos = at;
                        i.due = true;
                        self.follow(i, false, back, nest);
                    }
                }
            }
            return Some(());
        };
        if name == "parent" {
            up.push((rest.to_vec(), call.clone()));
            return Some(());
        }
        let Some(tl) = self.frames_of(i.id) else { return Some(()) };
        let Some(p) = tl[i.pos.min(tl.len() - 1)].iter().find(|p| p.name.as_deref() == Some(name.as_str())) else { return Some(()) };
        let Some((_, _, kid)) = i.kids.get_mut(&p.depth) else { return Some(()) };
        let was = kid.pos;
        let mut back = Vec::new();
        self.make(kid, rest, call, false, nest + 1, &mut back)?;
        // (a clip sent to a frame by the clip it is in runs that frame's script there and then)
        if rest.is_empty() && kid.pos != was { back.extend(self.scripts(kid, false, nest + 1)) }
        for (who, call) in &back { self.make(i, who, call, pinned, nest, up); }
        Some(())
    }

    /// Clip `id` as it runs `age` frames after it was placed (`pinned`: stepped one frame a frame
    /// whatever its own calls on itself say, its calls on its children still run).
    pub fn run(&self, id: u16, age: usize, pinned: bool) -> Rc<Inst> {
        let mut runs = self.runs.borrow_mut();
        let run = runs.entry((id, pinned)).or_insert_with(|| {
            let mut first = self.placed(id, 0);
            self.scripts(&mut first, pinned, 0);
            first.settle();
            let first = Rc::new(first);
            Run { kept: vec![first.clone()], age: 0, now: first }
        });
        if age < run.age {
            run.age = age - age % KEPT_EVERY;
            run.now = run.kept[age / KEPT_EVERY].clone();
        }
        while run.age < age {
            // (in place, unless a kept state or a caller still holds this one)
            let i = Rc::make_mut(&mut run.now);
            self.advance(i, pinned, 0);
            self.scripts(i, pinned, 0);
            i.settle();
            run.age += 1;
            if run.age == run.kept.len() * KEPT_EVERY { run.kept.push(run.now.clone()) }
        }
        run.now.clone()
    }

    /// The clips animation `anim` places that keep a clock of their own: each placed on every one of
    /// its frames by one placement in one colour, that is not where a bake of the animation's
    /// frames would put it. the animation is run as it plays, its own calls followed, and a clip is
    /// one when the animation shows one of its frames twice with the clip in two states: it ran on
    /// through a loop its animation's code did not start it over at, or it played on while that
    /// code held the animation on a frame. (the depth, the placement on each frame)
    pub fn own_clocks(&self, anim: u16) -> Vec<(u16, Vec<Placed>)> {
        let Some(tl) = self.frames_of(anim) else { return Vec::new() };
        let len = tl.len();
        // each clip that could be one: its placements, how long to watch it (long enough for the
        // animation to come round again, and the clip twice over), and the state it was in on
        // each of the animation's frames when that frame was first shown
        let mut watched = Vec::new();
        for p in &tl[0] {
            if !self.is_clip(p.char_id) || p.clip_depth.is_some() { continue }
            let track: Vec<Placed> = tl.iter().filter_map(|fr| fr.iter().find(|q| {
                q.depth == p.depth && q.char_id == p.char_id && q.born == p.born && q.tint == p.tint && q.visible == p.visible
            }).cloned()).collect();
            if track.len() == len { watched.push((track, 2 * len + 2 * self.len_of(p.char_id), BTreeMap::<usize, Option<Inst>>::new(), false)) }
        }
        let span = watched.iter().map(|w| w.1).max().unwrap_or(0);
        for age in 0..span {
            if watched.iter().all(|(_, span, _, own)| *own || age >= *span) { break }
            let i = self.run(anim, age, false);
            for (track, _, seen, own) in watched.iter_mut().filter(|(_, span, _, own)| !*own && age < *span) {
                let kid = i.kids.get(&track[0].depth).map(|(_, _, k)| k);
                match seen.get(&i.pos) {
                    Some(first) => *own = first.as_ref() != kid,
                    None => { seen.insert(i.pos, kid.cloned()); }
                }
            }
        }
        watched.into_iter().filter(|w| w.3).map(|(track, ..)| (track[0].depth, track)).collect()
    }

    /// Where clip `id`'s playhead is `age` frames after it was placed, and whether it is shown.
    pub fn playhead(&self, id: u16, age: usize) -> (usize, bool) {
        let i = self.run(id, age, false);
        (i.pos, i.shown())
    }

    /// The pictures clip `id` draws `age` frames after it was placed, through `at` and `tint`,
    /// back to front. `kind` says what each placement is to the caller.
    pub fn leaves(&self, id: u16, age: usize, at: &ImageLocalMatrix, tint: &Tint,
                  kind: &dyn Fn(&Placed) -> Kind, out: &mut Vec<Leaf>) {
        self.emit(&self.run(id, age, false), at, tint, kind, 0, false, &[], &[], out);
    }

    /// The pictures clip `id` at `depth` of animation `anim` draws on the animation's frame
    /// `frame`, the animation stepped one frame a frame and its scripts' calls on its children run.
    /// `masks`: the animation places it as a mask, so it cuts whether hidden or not.
    #[allow(clippy::too_many_arguments)]
    pub fn kid_leaves(&self, anim: u16, frame: usize, depth: u16, id: u16, masks: bool, at: &ImageLocalMatrix, tint: &Tint,
                      kind: &dyn Fn(&Placed) -> Kind, out: &mut Vec<Leaf>) {
        if let Some(kid) = self.run(anim, frame, true).kid(depth, id) { self.emit(kid, at, tint, kind, 1, masks, &[], &[], out); }
    }

    /// (a mask's pictures are leaves of their own, the placement on their path that masks saying
    /// what it masks: the one picture it is, or every picture the clip it is draws. every other
    /// leaf names each mask over it: `through`, the ones over the clips it is in, then its own
    /// clip's.) true where every placement it came to was read
    #[allow(clippy::too_many_arguments)]
    fn emit(&self, i: &Inst, at: &ImageLocalMatrix, tint: &Tint, kind: &dyn Fn(&Placed) -> Kind, nest: u32, masking: bool,
            path: &[Level], through: &[Vec<(u16, String, ImageLocalMatrix)>], out: &mut Vec<Leaf>) -> bool {
        if nest > MAX_NEST { return false }
        // (a mask cuts by its shape, hidden or not, and so does everything inside it)
        let masking = masking || path.iter().any(|v| v.clips.is_some());
        if i.gone || !(i.shown || masking) { return true }
        let Some(tl) = self.frames_of(i.id) else { return false };
        let mut all = true;
        // this frame's masks so far (a mask is under what it masks): its depth, the last depth
        // it masks, its pictures and whether those are all of it
        let mut cuts: Vec<(u16, u16, Vec<(u16, String, ImageLocalMatrix)>, bool)> = Vec::new();
        for p in &tl[i.pos.min(tl.len() - 1)] {
            if p.name.as_deref().is_some_and(|n| crate::sprite_parser::BoxType::from_instance_name(n).is_some()) { continue }
            if !p.visible && !masking && p.clip_depth.is_none() { continue }
            let own = ImageLocalMatrix::from_abcd(p.matrix.a, p.matrix.b, p.matrix.c, p.matrix.d, p.matrix.tx, p.matrix.ty);
            let mut m = at.compose(&own);
            m.alpha = at.alpha * p.alpha;
            let t = p.tint.unwrap_or(Tint::ID).under(tint);
            let here: Vec<Level> = path.iter().copied().chain(std::iter::once(Level {
                clip: i.id, frame: i.pos as u16, depth: p.depth, matrix: [own.a, own.b, own.c, own.d, own.tx, own.ty], clips: p.clip_depth,
            })).collect();
            if let Some(to) = p.clip_depth {
                let first = out.len();
                // whether all of the mask was read; none where it is no mask
                let read = match kind(p) {
                    Kind::Skip => Some(false),
                    Kind::Art(name) => {
                        out.push(Leaf { id: p.char_id, name, matrix: m, tint: t, path: here.clone(), masks: Vec::new() });
                        Some(true)
                    }
                    // (a clip that is off the list, or has nothing placed on the frame it is on,
                    // masks nothing)
                    Kind::Clip => i.kids.get(&p.depth).map(|(_, _, kid)| kid)
                        .filter(|kid| !kid.gone && self.frames_of(kid.id).is_some_and(|f| !f[kid.pos.min(f.len() - 1)].is_empty()))
                        .map(|kid| self.emit(kid, &m, &t, kind, nest + 1, masking, &here, &[], out)),
                };
                // (a mask inside the masking clip is no picture of it; a mask cuts by its shape,
                // however faint its own placement draws it)
                if let Some(read) = read {
                    cuts.push((p.depth, to, out[first..].iter().filter(|l| l.path[here.len()..].iter().all(|v| v.clips.is_none()))
                        .map(|l| (l.id, l.name.clone(), ImageLocalMatrix { alpha: at.alpha, ..l.matrix })).collect(), read));
                }
                all &= read != Some(false);
                continue
            }
            let over = || cuts.iter().filter(|(from, to, ..)| *from < p.depth && p.depth <= *to);
            // (a mask that draws nothing lets nothing through; one nothing of is read cuts nothing)
            if over().any(|(_, _, pics, read)| pics.is_empty() && *read) { continue }
            let masks: Vec<Vec<(u16, String, ImageLocalMatrix)>> = through.iter().cloned()
                .chain(over().filter(|c| !c.2.is_empty()).map(|c| c.2.clone())).collect();
            all &= match kind(p) {
                Kind::Skip => false,
                Kind::Art(name) => { out.push(Leaf { id: p.char_id, name, matrix: m, tint: t, path: here, masks }); true }
                Kind::Clip => i.kids.get(&p.depth).is_some_and(|(_, _, kid)| self.emit(kid, &m, &t, kind, nest + 1, masking, &here, &masks, out)),
            };
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(names: &[&str]) -> Expr { names.iter().fold(Expr::This, |o, n| Expr::GetProperty(Box::new(o), n.to_string())) }
    fn call(o: Expr, verb: &str, args: Vec<Expr>) -> Stmt { Stmt::Expr(Expr::Call(Box::new(o), verb.into(), args)) }
    fn read(stmts: &[Stmt]) -> Vec<(Who, Call)> { read_in(stmts, &[]) }
    /// as `read`, in a package whose code declares `methods`
    fn read_in(stmts: &[Stmt], methods: &[&str]) -> Vec<(Who, Call)> {
        let mut out = Vec::new();
        calls_of(stmts, &mut Held::default(), &methods.iter().map(|m| m.to_string()).collect(), &mut out);
        out
    }
    fn who(names: &[&str]) -> Who { names.iter().map(|n| n.to_string()).collect() }
    fn lex(n: &str) -> Expr { Expr::GetLex(n.into()) }
    fn roll(op: &'static str, t: f64) -> Expr {
        Expr::BinOp(op, Box::new(Expr::Call(Box::new(lex("SSF2API")), "safeRandom".into(), vec![])), Box::new(Expr::Num(t)))
    }

    #[test]
    fn a_frame_script_reads_as_its_calls_in_order() {
        let c = read(&[
            call(Expr::This, "stop", vec![]),
            call(on(&["spark"]), "gotoAndStop", vec![Expr::Num(3.0)]),
            call(Expr::This, "gotoAndPlay", vec![Expr::Str("loop".into())]),
        ]);
        assert_eq!(c, vec![
            (who(&[]), Call::Stop),
            (who(&["spark"]), Call::Goto(To::Frame(3), true)),
            (who(&[]), Call::Goto(To::Label("loop".into()), false)),
        ]);
        let back = Expr::BinOp("-", Box::new(lex("currentFrame")), Box::new(Expr::Num(1.0)));
        assert_eq!(read(&[call(Expr::This, "gotoAndStop", vec![back])]), vec![(who(&[]), Call::Goto(To::Step(-1), true))]);
        let c = read(&[call(Expr::This, "stop", vec![]), call(on(&["parent"]), "removeChild", vec![Expr::This])]);
        assert_eq!(c, vec![(who(&[]), Call::Stop), (who(&[]), Call::Removed)]);
    }

    #[test]
    fn a_call_is_read_with_who_it_is_made_on() {
        // a method of another name, or one made on something that is no clip of this timeline, is no call here
        assert_eq!(read(&[call(Expr::This, "display", vec![]), call(Expr::This, "autostop", vec![])]), vec![]);
        let stage = Expr::Call(Box::new(on(&["x"])), "getStage".into(), vec![]);
        assert_eq!(read(&[call(stage, "play", vec![])]), vec![]);
        // a chain of names is a clip that far down; back up through `parent` is the clip above
        assert_eq!(read(&[call(on(&["a", "b"]), "stop", vec![])]), vec![(who(&["a", "b"]), Call::Stop)]);
        assert_eq!(read(&[call(on(&["a", "parent"]), "play", vec![])]), vec![(who(&[]), Call::Play)]);
        // hiding a child, and taking one off the list by the clip it is in (never by another)
        let hide = Stmt::SetProp(on(&["glow"]), "visible".into(), Expr::Bool(false));
        assert_eq!(read(&[hide]), vec![(who(&["glow"]), Call::Shown(false))]);
        assert_eq!(read(&[call(on(&["fx", "parent"]), "removeChild", vec![on(&["fx"])])]), vec![(who(&["fx"]), Call::Removed)]);
        assert_eq!(read(&[call(on(&["other"]), "removeChild", vec![on(&["fx"])])]), vec![]);
        // a clip held in a local is that clip
        let c = read(&[Stmt::VarDecl(1, on(&["spark"])), call(Expr::Local(1), "play", vec![])]);
        assert_eq!(c, vec![(who(&["spark"]), Call::Play)]);
        // a step from another clip's frame is not one from the called clip's
        let other = Expr::BinOp("+", Box::new(lex("currentFrame")), Box::new(Expr::Num(1.0)));
        assert_eq!(read(&[call(on(&["spark"]), "gotoAndStop", vec![other])]), vec![]);
        let own = Expr::BinOp("+", Box::new(on(&["spark", "currentFrame"])), Box::new(Expr::Num(1.0)));
        assert_eq!(read(&[call(on(&["spark"]), "gotoAndStop", vec![own])]), vec![(who(&["spark"]), Call::Goto(To::Step(1), true))]);
    }

    #[test]
    fn a_call_under_a_test_runs_where_the_test_is_known() {
        let goto = |l: &str| call(Expr::This, "gotoAndPlay", vec![Expr::Str(l.into())]);
        let to = |l: &str| (who(&[]), Call::Goto(To::Label(l.into()), false));
        // what only the game knows picks no branch, and the calls around it are still made
        let field = Expr::BinOp(">", Box::new(on(&["x"])), Box::new(Expr::Num(3.0)));
        let c = read(&[call(Expr::This, "stop", vec![]), Stmt::If(field, vec![goto("a")], vec![goto("b")]), call(on(&["fx"]), "play", vec![])]);
        assert_eq!(c, vec![(who(&[]), Call::Stop), (who(&["fx"]), Call::Play)]);
        // a test of being on the display list passes for a clip that is drawn
        let listed = Expr::BinOp("&&",
            Box::new(Expr::UnOp("!", Box::new(Expr::BinOp("==", Box::new(lex("root")), Box::new(Expr::Null))))),
            Box::new(Expr::UnOp("!", Box::new(Expr::BinOp("==", Box::new(lex("parent")), Box::new(Expr::Null))))));
        let c = read(&[Stmt::If(listed, vec![call(lex("parent"), "removeChild", vec![Expr::This])], vec![])]);
        assert_eq!(c, vec![(who(&[]), Call::Removed)]);
        assert_eq!(read(&[Stmt::If(lex("parent"), vec![goto("a")], vec![goto("b")])]), vec![to("a")]);
        // a roll goes the likelier way: one branch of the two, never both, and nothing else is lost
        assert_eq!(read(&[Stmt::If(roll(">", 0.2), vec![goto("a")], vec![goto("b")])]), vec![to("a")]);
        assert_eq!(read(&[Stmt::If(roll(">", 0.8), vec![goto("a")], vec![goto("b")])]), vec![to("b")]);
        let c = read(&[call(Expr::This, "stop", vec![]), Stmt::If(roll("<", 0.3), vec![goto("a")], vec![])]);
        assert_eq!(c, vec![(who(&[]), Call::Stop)]);
        assert_eq!(read(&[Stmt::If(Expr::UnOp("!", Box::new(roll("<=", 0.3))), vec![goto("a")], vec![])]), vec![to("a")]);
        // a script that returns makes no call after
        assert_eq!(read(&[Stmt::If(lex("parent"), vec![Stmt::Return(None)], vec![]), goto("a")]), vec![]);
    }

    #[test]
    fn a_return_under_a_test_only_the_game_settles_ends_what_is_known() {
        let goto = |l: &str| call(Expr::This, "gotoAndPlay", vec![Expr::Str(l.into())]);
        let field = || Expr::BinOp(">", Box::new(on(&["x"])), Box::new(Expr::Num(3.0)));
        let stop = (who(&[]), Call::Stop);
        // the calls before it are made; whether the script goes on past it is not known
        let c = read(&[call(Expr::This, "stop", vec![]), Stmt::If(field(), vec![Stmt::Return(None)], vec![]), goto("a")]);
        assert_eq!(c, vec![stop.clone()]);
        let c = read(&[call(Expr::This, "stop", vec![]), Stmt::If(field(), vec![], vec![Stmt::If(field(), vec![Stmt::Return(None)], vec![])]), goto("a")]);
        assert_eq!(c, vec![stop.clone()]);
        let c = read(&[call(Expr::This, "stop", vec![]), Stmt::While(field(), vec![Stmt::Return(None)]), goto("a")]);
        assert_eq!(c, vec![stop.clone()]);
        // a return on the branch a known test does not take ends nothing
        let c = read(&[Stmt::If(roll("<", 0.1), vec![Stmt::Return(None)], vec![]), goto("a")]);
        assert_eq!(c, vec![(who(&[]), Call::Goto(To::Label("a".into()), false))]);
    }

    #[test]
    fn a_clip_read_as_a_type_is_that_clip() {
        let cast = |e: Expr| Expr::Call(Box::new(Expr::This), "MovieClip".into(), vec![e]);
        // the three ways a script writes it, and `as`
        assert_eq!(read(&[call(cast(lex("parent")), "removeChild", vec![Expr::This])]), vec![(who(&[]), Call::Removed)]);
        assert_eq!(read(&[call(lex("parent"), "removeChild", vec![cast(Expr::This)])]), vec![(who(&[]), Call::Removed)]);
        assert_eq!(read(&[call(cast(on(&["spark"])), "gotoAndStop", vec![Expr::Num(2.0)])]), vec![(who(&["spark"]), Call::Goto(To::Frame(2), true))]);
        let typed = Expr::BinOp("as", Box::new(on(&["spark"])), Box::new(lex("MovieClip")));
        assert_eq!(read(&[call(typed, "play", vec![])]), vec![(who(&["spark"]), Call::Play)]);
        // a call on the clip above is one made from there
        assert_eq!(read(&[call(cast(lex("parent")), "gotoAndPlay", vec![Expr::Str("fire".into())])]),
                   vec![(who(&["parent"]), Call::Goto(To::Label("fire".into()), false))]);
        // a class of the package's own is a type like any other
        let own = Expr::Call(Box::new(Expr::This), "Spark".into(), vec![on(&["spark"])]);
        assert_eq!(read_in(&[call(own, "play", vec![])], &["partnerOf"]), vec![(who(&["spark"]), Call::Play)]);
        // a method of the package's given a clip is not that clip, however its name is written
        for method in ["partnerOf", "Partner"] {
            let other = Expr::Call(Box::new(Expr::This), method.into(), vec![on(&["spark"])]);
            assert_eq!(read_in(&[call(other.clone(), "gotoAndStop", vec![Expr::Num(3.0)])], &["partnerOf", "Partner"]), vec![]);
            assert_eq!(read_in(&[Stmt::VarDecl(1, other), call(Expr::Local(1), "play", vec![])], &["partnerOf", "Partner"]), vec![]);
        }
        let api = Expr::Call(Box::new(lex("SSF2API")), "Thing".into(), vec![on(&["spark"])]);
        assert_eq!(read(&[call(api, "play", vec![])]), vec![]);
        // a child asked for by its name is that child
        let named = Expr::Call(Box::new(Expr::This), "getChildByName".into(), vec![Expr::Str("spark".into())]);
        assert_eq!(read(&[call(named, "stop", vec![])]), vec![(who(&["spark"]), Call::Stop)]);
        // the clip above its parent is taken off the list by the one above that
        assert_eq!(read(&[call(on(&["parent", "parent"]), "removeChild", vec![lex("parent")])]), vec![(who(&["parent"]), Call::Removed)]);
        assert_eq!(read(&[call(Expr::This, "removeChild", vec![lex("parent")])]), vec![]);
    }

    #[test]
    fn a_roll_is_followed_through_what_holds_it() {
        let goto = |l: &str| call(Expr::This, "gotoAndPlay", vec![Expr::Str(l.into())]);
        let to = |l: &str| (who(&[]), Call::Goto(To::Label(l.into()), false));
        let api = |n: &str, args: Vec<Expr>| Expr::Call(Box::new(lex("SSF2API")), n.into(), args);
        let test = |op: &'static str, a: Expr, t: f64| Expr::BinOp(op, Box::new(a), Box::new(Expr::Num(t)));
        // a whole number out of 1..=24: 22 or under most times, 24 itself seldom
        let whole = || api("randomInteger", vec![Expr::Num(1.0), Expr::Num(24.0)]);
        assert_eq!(read(&[Stmt::If(test("<=", whole(), 22.0), vec![goto("a")], vec![goto("b")])]), vec![to("a")]);
        assert_eq!(read(&[Stmt::If(test("==", whole(), 24.0), vec![goto("a")], vec![goto("b")])]), vec![to("b")]);
        assert_eq!(read(&[Stmt::If(test("!=", whole(), 24.0), vec![goto("a")], vec![goto("b")])]), vec![to("a")]);
        let coin = || api("randomInteger", vec![Expr::Num(0.0), Expr::Num(1.0)]);
        assert_eq!(read(&[Stmt::If(test("<", coin(), 1.0), vec![goto("a")], vec![goto("b")])]), vec![to("a")]);
        assert_eq!(read(&[Stmt::If(test(">", coin(), 1.0), vec![goto("a")], vec![goto("b")])]), vec![to("b")]);
        // a roll scaled and kept in a field, or in a local, is the roll where it is read
        let scaled = Expr::BinOp("*", Box::new(Expr::Num(100.0)), Box::new(api("random", vec![])));
        let c = read(&[Stmt::SetProp(Expr::This, "rand".into(), scaled.clone()), Stmt::If(test("<", on(&["rand"]), 95.0), vec![goto("a")], vec![goto("b")])]);
        assert_eq!(c, vec![to("a")]);
        let c = read(&[Stmt::VarDecl(2, scaled.clone()), Stmt::If(test(">=", Expr::Local(2), 95.0), vec![goto("a")], vec![goto("b")])]);
        assert_eq!(c, vec![to("b")]);
        // written over, it is a roll no more
        let c = read(&[Stmt::SetProp(Expr::This, "rand".into(), scaled), Stmt::SetProp(Expr::This, "rand".into(), on(&["x"])),
                       Stmt::If(test("<", on(&["rand"]), 95.0), vec![goto("a")], vec![goto("b")])]);
        assert_eq!(c, vec![]);
        // a method of that name on something else is not the RNG
        let deck = Expr::Call(Box::new(on(&["deck"])), "random".into(), vec![]);
        assert_eq!(read(&[Stmt::If(test("<", deck, 0.9), vec![goto("a")], vec![goto("b")])]), vec![]);
        // nor is one on a class of the package's own
        let dice = Expr::Call(Box::new(lex("Dice")), "random".into(), vec![]);
        assert_eq!(read(&[Stmt::If(test("<", dice, 3.0), vec![goto("a")], vec![goto("b")])]), vec![]);
        let math = Expr::Call(Box::new(lex("Math")), "random".into(), vec![]);
        assert_eq!(read(&[Stmt::If(test("<", math, 0.9), vec![goto("a")], vec![goto("b")])]), vec![to("a")]);
        // two tests that may each go either way may be of one roll: not run
        let both = Expr::BinOp("&&", Box::new(roll(">", 0.3)), Box::new(roll("<", 0.7)));
        assert_eq!(read(&[Stmt::If(both, vec![goto("a")], vec![goto("b")])]), vec![]);
        // one that cannot hold settles it
        let never = Expr::BinOp("&&", Box::new(roll(">", 0.3)), Box::new(roll("<", 0.0)));
        assert_eq!(read(&[Stmt::If(never, vec![goto("a")], vec![goto("b")])]), vec![to("b")]);
    }

    #[test]
    fn a_goto_by_a_value_known_only_in_play_is_left_out() {
        assert_eq!(read(&[call(on(&["food"]), "gotoAndStop", vec![on(&["foodstuff"])])]), vec![]);
    }

    fn place(id: u16, depth: u16) -> swf::Tag<'static> { named(id, depth, None, None) }

    fn named(id: u16, depth: u16, name: Option<&'static str>, clip_depth: Option<u16>) -> swf::Tag<'static> {
        swf::Tag::PlaceObject(Box::new(swf::PlaceObject {
            version: 2, action: swf::PlaceObjectAction::Place(id), depth, matrix: None,
            color_transform: None, ratio: None, name: name.map(swf::SwfStr::from_utf8_str), clip_depth, class_name: None,
            filters: None, background_color: None, blend_mode: None, clip_actions: None,
            has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None,
        }))
    }

    fn frames(n: usize) -> Vec<swf::Tag<'static>> { (0..n).map(|_| swf::Tag::ShowFrame).collect() }

    /// gives clip `id` a script on a 0-based frame
    fn script(clips: &Clips, id: u16, frame: usize, calls: Vec<(Who, Call)>) {
        let had = clips.scripts_of(id);
        let mut scripts = had.0.clone();
        scripts.insert(frame, calls);
        clips.scripts.borrow_mut().insert(id, Rc::new((scripts, had.1.clone())));
    }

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
    fn a_frame_s_script_runs_when_the_playhead_arrives_and_not_while_it_stays() {
        // a one-frame clip that stops and starts the four-frame clip it places: the script ran
        // once, so the child plays on
        let mut a = vec![named(10, 1, Some("spark"), None)]; a.extend(frames(1));
        // a three-frame clip that stops itself on its second frame, where it starts its child
        let mut b = vec![named(10, 1, Some("spark"), None)]; b.extend(frames(3));
        // a two-frame clip that loops: each time round it sends its child to its third frame
        let mut c = vec![named(10, 1, Some("spark"), None)]; c.extend(frames(2));
        let k4 = frames(4);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (2, &b), (3, &c), (10, &k4)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let start = (who(&["spark"]), Call::Goto(To::Frame(1), false));
        script(&clips, 1, 0, vec![(who(&[]), Call::Stop), start.clone()]);
        script(&clips, 2, 1, vec![(who(&[]), Call::Stop), start]);
        script(&clips, 3, 0, vec![(who(&["spark"]), Call::Goto(To::Frame(3), true))]);
        let kid = |id, age| clips.run(id, age, false).kid(1, 10).unwrap().pos();
        assert_eq!((0..5).map(|age| kid(1, age)).collect::<Vec<_>>(), vec![0, 1, 2, 3, 0]);
        assert_eq!((0..6).map(|age| kid(2, age)).collect::<Vec<_>>(), vec![0, 0, 1, 2, 3, 0]);
        assert_eq!((0..5).map(|age| clips.playhead(2, age).0).collect::<Vec<_>>(), vec![0, 1, 1, 1, 1]);
        assert_eq!((0..4).map(|age| kid(3, age)).collect::<Vec<_>>(), vec![2, 2, 2, 2]);
        // stepped as an animation it is the same: its playhead does not move, so nothing arrives
        assert_eq!((0..5).map(|age| clips.run(1, age, true).kid(1, 10).unwrap().pos()).collect::<Vec<_>>(), vec![0, 1, 2, 3, 0]);
    }

    #[test]
    fn a_clip_s_script_runs_before_those_of_the_clips_it_places() {
        // the child's first frame would send it to its fourth; its parent sends it to its second
        // first, and a script whose frame the playhead has left does not run
        let mut a = vec![named(10, 1, Some("spark"), None)]; a.extend(frames(1));
        let k4 = frames(4);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &k4)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 1, 0, vec![(who(&["spark"]), Call::Goto(To::Frame(2), true))]);
        script(&clips, 10, 0, vec![(who(&[]), Call::Goto(To::Frame(4), true))]);
        assert_eq!(clips.run(1, 0, false).kid(1, 10).unwrap().pos(), 1);
        assert_eq!(clips.playhead(10, 0), (3, true));
    }

    #[test]
    fn a_chain_of_names_reaches_the_clip_at_its_end_or_nothing() {
        // 1 places 10 as `a`, which places 20 as `b`
        let mut top = vec![named(10, 1, Some("a"), None)]; top.extend(frames(1));
        let mut mid = vec![named(20, 1, Some("b"), None)]; mid.extend(frames(1));
        let low = frames(5);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &top), (10, &mid), (20, &low)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 1, 0, vec![(who(&["a", "b"]), Call::Goto(To::Frame(4), true)), (who(&["a", "nobody"]), Call::Goto(To::Frame(2), true)), (who(&["b"]), Call::Play)]);
        let low_at = |age| clips.run(1, age, false).kid(1, 10).unwrap().kid(1, 20).unwrap().pos();
        assert_eq!((low_at(0), low_at(3)), (3, 3));
    }

    #[test]
    fn a_call_on_the_clip_above_is_made_there() {
        // a two-frame clip that on its second frame sends the three-frame clip it is in to `fire`
        let mut a = vec![place(10, 1), swf::Tag::ShowFrame, swf::Tag::ShowFrame,
                         swf::Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str("fire"), is_anchor: false })];
        a.push(swf::Tag::ShowFrame);
        let k2 = frames(2);
        // a clip that sends the one placed beside it to its third frame
        let mut b = vec![named(11, 1, Some("a"), None), named(20, 2, Some("b"), None)]; b.extend(frames(1));
        let (k1, k4) = (frames(1), frames(4));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &k2), (2, &b), (11, &k1), (20, &k4)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 10, 1, vec![(who(&["parent"]), Call::Goto(To::Label("fire".into()), false))]);
        script(&clips, 11, 0, vec![(who(&["parent", "b"]), Call::Goto(To::Frame(3), true))]);
        assert_eq!((0..4).map(|age| clips.playhead(1, age).0).collect::<Vec<_>>(), vec![0, 2, 0, 2]);
        // stepped as an animation, its playhead is not the call's to move
        assert_eq!((0..4).map(|age| clips.run(1, age, true).pos()).collect::<Vec<_>>(), vec![0, 1, 2, 0]);
        assert_eq!((0..3).map(|age| clips.run(2, age, false).kid(2, 20).unwrap().pos()).collect::<Vec<_>>(), vec![2, 2, 2]);
        // at the top there is no clip above: nothing happens
        assert_eq!((0..3).map(|age| clips.playhead(10, age).0).collect::<Vec<_>>(), vec![0, 1, 0]);
    }

    #[test]
    fn a_goto_to_a_label_the_clip_has_not_ends_its_script() {
        let mut a = vec![swf::Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str("start"), is_anchor: false })];
        a.extend(frames(3));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 1, 1, vec![(who(&[]), Call::Goto(To::Label("nowhere".into()), true)), (who(&[]), Call::Goto(To::Label("start".into()), true))]);
        assert_eq!((0..4).map(|age| clips.playhead(1, age).0).collect::<Vec<_>>(), vec![0, 1, 2, 0]);
        // a label written past the last frame is the last frame
        let mut b = frames(3);
        b.push(swf::Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str("end"), is_anchor: false }));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(2, &b)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 2, 0, vec![(who(&[]), Call::Goto(To::Label("end".into()), true))]);
        assert_eq!((clips.playhead(2, 0).0, clips.playhead(2, 4).0), (2, 2));
    }

    #[test]
    fn a_clip_that_places_itself_ends() {
        let mut a = vec![place(1, 1)]; a.extend(frames(2));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let top = clips.run(1, 3, false);
        let mut deep = 0;
        let mut i = &*top;
        while let Some(k) = i.kid(1, 1) { deep += 1; i = k; }
        assert_eq!((top.pos(), deep), (1, MAX_NEST + 1));
    }

    #[test]
    fn a_goto_to_the_frame_it_is_on_does_not_run_that_frame_again() {
        // the script steps the child on and sends itself to the frame it is on: once, not round and round
        let mut a = vec![named(10, 1, Some("spark"), None)]; a.extend(frames(2));
        let k9 = frames(9);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &k9)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 1, 0, vec![(who(&["spark"]), Call::Goto(To::Step(1), true)), (who(&[]), Call::Goto(To::Frame(1), true))]);
        let i = clips.run(1, 0, false);
        assert_eq!((i.pos(), i.kid(1, 10).unwrap().pos()), (0, 1));
        assert_eq!(clips.run(1, 5, false).kid(1, 10).unwrap().pos(), 1);
    }

    #[test]
    fn a_clip_that_took_itself_away_is_placed_anew_when_its_parent_comes_back_round() {
        // a two-frame effect that removes itself on its last frame, in a four-frame loop
        let mut a = vec![place(10, 1)]; a.extend(frames(4));
        let fx = frames(2);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &fx)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        script(&clips, 10, 1, vec![(who(&[]), Call::Stop), (who(&[]), Call::Removed)]);
        let shown = |age| { let i = clips.run(1, age, false); let k = i.kid(1, 10).unwrap(); (k.pos(), k.shown()) };
        assert_eq!((0..6).map(shown).collect::<Vec<_>>(), vec![(0, true), (1, false), (1, false), (1, false), (0, true), (1, false)]);
    }

    #[test]
    fn a_clip_knows_whether_it_was_shown_as_it_was_placed() {
        // 1 hides `sign` on the frame it places it; 2 on the frame after; 3 places it on its
        // second frame and hides it there; in 4 the clip beside it hides it as both are placed
        let mut a = vec![named(10, 1, Some("sign"), None)]; a.extend(frames(3));
        let c = vec![swf::Tag::ShowFrame, named(10, 1, Some("sign"), None), swf::Tag::ShowFrame, swf::Tag::ShowFrame];
        let mut d = vec![named(11, 1, None, None), named(10, 2, Some("sign"), None)]; d.extend(frames(2));
        let (k3, k1) = (frames(3), frames(1));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (2, &a), (3, &c), (4, &d), (5, &a), (10, &k3), (11, &k1)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let hide = (who(&["sign"]), Call::Shown(false));
        script(&clips, 1, 0, vec![hide.clone()]);
        script(&clips, 2, 1, vec![hide.clone()]);
        script(&clips, 3, 1, vec![hide.clone()]);
        script(&clips, 11, 0, vec![(who(&["parent", "sign"]), Call::Shown(false))]);
        let sign = |id, age, depth| clips.run(id, age, false).kid(depth, 10).map(|k| (k.shown(), k.shown_as_placed()));
        assert_eq!((0..4).map(|age| sign(1, age, 1)).collect::<Vec<_>>(), vec![Some((false, false)); 4]);
        assert_eq!((0..4).map(|age| sign(2, age, 1)).collect::<Vec<_>>(),
                   vec![Some((true, true)), Some((false, true)), Some((false, true)), Some((false, true))]);
        // (round again, the clip that places it anew hides it anew)
        assert_eq!((0..5).map(|age| sign(3, age, 1)).collect::<Vec<_>>(),
                   vec![None, Some((false, false)), Some((false, false)), None, Some((false, false))]);
        assert_eq!((0..3).map(|age| sign(4, age, 2)).collect::<Vec<_>>(), vec![Some((false, false)); 3]);
        // one nothing hides was shown as placed, and so was one read before the frame's scripts ran
        assert_eq!(sign(5, 2, 1), Some((true, true)));
        assert!(clips.placed(10, 0).shown_as_placed());
        // how it was placed is no part of the state it is in
        let (hid_as_placed, hid_after) = (clips.run(1, 1, false), clips.run(2, 1, false));
        assert_eq!((hid_as_placed.kid(1, 10), hid_as_placed.kid(1, 10).unwrap().seen), (hid_after.kid(1, 10), Some(false)));
        assert_eq!(hid_after.kid(1, 10).unwrap().seen, Some(true));
    }

    #[test]
    fn the_methods_a_package_declares_are_its_classes_and_its_scripts_own() {
        let t = |name: &str, kind| crate::abc_parser::Trait { name: name.into(), kind, method_idx: 0, slot_idx: 0,
                                                              default: None, default_str: None, default_lit: None, type_name: None };
        let abc = AbcFile {
            strings: Vec::new(), ints: Vec::new(), uints: Vec::new(), doubles: Vec::new(), multinames: Vec::new(), methods: Vec::new(),
            classes: vec![crate::abc_parser::Class {
                name: "Spark".into(), super_name: String::new(), constructor_idx: 0, class_init_idx: 0,
                instance_methods: vec![t("Partner", 1), t("held", 0), t("width", 2)], class_methods: vec![t("Make", 1)],
            }],
            scripts: vec![crate::abc_parser::Script { init_method_idx: 0, traits: vec![t("Spark", 4), t("Nearest", 5)] }],
            method_bodies: Vec::new(),
        };
        let k1 = frames(1);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &k1)];
        let clips = Clips::from_tags(tags, &[(1, "Spark".to_string())].into(), Cow::Owned(vec![abc]));
        clips.scripts_of(1);
        let mut got: Vec<&str> = clips.methods.get().unwrap().iter().map(String::as_str).collect();
        got.sort();
        assert_eq!(got, vec!["Make", "Nearest", "Partner"]);
    }

    #[test]
    fn a_run_reads_the_same_at_any_age_in_any_order() {
        // a 5-frame clip in a 3-frame one in a 7-frame one, asked far past the kept states
        let mut a = vec![place(10, 1)]; a.extend(frames(7));
        let mut b = vec![place(20, 1)]; b.extend(frames(3));
        let c = frames(5);
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &b), (20, &c)];
        let ahead = Clips::from_tags(tags.clone(), &BTreeMap::new(), Cow::Owned(Vec::new()));
        let about = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let ages = 3 * KEPT_EVERY + 5;
        let want: Vec<Rc<Inst>> = (0..ages).map(|age| ahead.run(1, age, false)).collect();
        for age in (0..ages).rev().chain([70, 3, 64, 65, 31, 32, 100, 0]) {
            assert_eq!(*about.run(1, age, false), *want[age], "age {age}");
        }
        let low = |i: &Inst| i.kid(1, 10).unwrap().kid(1, 20).unwrap().pos();
        assert_eq!((want[100].pos(), want[100].kid(1, 10).unwrap().pos(), low(&want[100])), (100 % 7, 100 % 3, 100 % 5));
    }

    #[test]
    fn a_picture_carries_every_mask_it_is_drawn_through() {
        // 1 places picture 50 as a mask over clip 10; 10 places picture 51 as a mask over picture
        // 60 and over clip 20, whose own picture 61 is past 20's mask
        let mut a = vec![named(50, 1, None, Some(2)), place(10, 2), place(62, 3)]; a.extend(frames(1));
        let mut b = vec![named(51, 1, None, Some(3)), place(60, 2), place(20, 3)]; b.extend(frames(1));
        let mut c = vec![place(61, 1)]; c.extend(frames(1));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &b), (20, &c)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let kind = |p: &Placed| if clips.is_clip(p.char_id) { Kind::Clip } else { Kind::Art(format!("p{}", p.char_id)) };
        let mut out = Vec::new();
        clips.leaves(1, 0, &ImageLocalMatrix::default(), &Tint::ID, &kind, &mut out);
        let got: Vec<(u16, Vec<Vec<u16>>)> = out.iter().map(|l| (l.id, l.masks.iter().map(|m| m.iter().map(|p| p.0).collect()).collect())).collect();
        assert_eq!(got, vec![(50, vec![]), (51, vec![]), (60, vec![vec![50], vec![51]]), (61, vec![vec![50], vec![51]]), (62, vec![])]);
    }

    #[test]
    fn a_clip_placed_as_a_mask_masks_with_every_picture_it_draws() {
        // clip 10 (pictures 50 and 51, the second on its second frame only) masks picture 60
        let mut a = vec![named(10, 1, None, Some(2)), place(60, 2)]; a.extend(frames(2));
        let b = vec![place(50, 1), swf::Tag::ShowFrame, place(51, 2), swf::Tag::ShowFrame];
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &b)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let kind = |p: &Placed| if clips.is_clip(p.char_id) { Kind::Clip } else { Kind::Art(format!("p{}", p.char_id)) };
        let at = |age| {
            let mut out = Vec::new();
            clips.leaves(1, age, &ImageLocalMatrix::default(), &Tint::ID, &kind, &mut out);
            out.iter().map(|l| (l.id, l.path.iter().any(|v| v.clips.is_some()), l.masks.iter().map(|m| m.iter().map(|p| p.0).collect()).collect()))
                .collect::<Vec<(u16, bool, Vec<Vec<u16>>)>>()
        };
        assert_eq!(at(0), vec![(50, true, vec![]), (60, false, vec![vec![50]])]);
        assert_eq!(at(1), vec![(50, true, vec![]), (51, true, vec![]), (60, false, vec![vec![50, 51]])]);
    }

    #[test]
    fn a_clip_placed_as_a_mask_masks_by_what_it_places() {
        let masked = |mask: &[swf::Tag<'static>], top: Option<swf::Tag<'static>>, age: usize| {
            let mut a = vec![top.unwrap_or_else(|| named(10, 1, Some("cut"), Some(2))), place(60, 2)]; a.extend(frames(2));
            let none = frames(1);
            let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, mask), (11, &none)];
            let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
            script(&clips, 1, 1, vec![(who(&["cut"]), Call::Shown(false))]);
            let kind = |p: &Placed| match p.char_id { 70 => Kind::Skip, id if clips.is_clip(id) => Kind::Clip, id => Kind::Art(format!("p{id}")) };
            let mut out = Vec::new();
            clips.leaves(1, age, &ImageLocalMatrix::default(), &Tint::ID, &kind, &mut out);
            out.iter().filter(|l| l.id == 60).map(|l| l.masks.iter().map(|m| m.iter().map(|p| p.0).collect()).collect()).collect::<Vec<Vec<Vec<u16>>>>()
        };
        // (the picture drawn whole, cut by picture 50, and not drawn)
        let (whole, cut, not): (Vec<Vec<Vec<u16>>>, _, Vec<Vec<Vec<u16>>>) = (vec![vec![]], vec![vec![vec![50]]], vec![]);
        // with nothing placed on the frame it is on it is no mask: the picture is drawn whole
        let wipe = vec![place(50, 1), swf::Tag::ShowFrame, swf::Tag::RemoveObject(swf::RemoveObject { depth: 1, character_id: None }), swf::Tag::ShowFrame];
        assert_eq!((masked(&wipe, None, 0), masked(&wipe, None, 1)), (cut.clone(), whole.clone()));
        // placing only what draws nothing, it lets nothing through
        let mut hollow = vec![place(11, 1)]; hollow.extend(frames(1));
        assert_eq!(masked(&hollow, None, 0), not);
        // placing what could not be read, it cuts nothing
        let mut unread = vec![place(70, 1)]; unread.extend(frames(1));
        assert_eq!(masked(&unread, None, 0), whole);
        // hidden by a call, or placed hidden, it still cuts
        let mut solid = vec![place(50, 1)]; solid.extend(frames(1));
        assert_eq!(masked(&solid, None, 1), cut);
        let mut unseen = named(10, 1, Some("cut"), Some(2));
        if let swf::Tag::PlaceObject(p) = &mut unseen { p.is_visible = Some(false) }
        assert_eq!(masked(&solid, Some(unseen), 0), cut);
    }

    #[test]
    fn the_clip_an_animation_places_is_read_only_as_the_clip_asked_for() {
        let mut a = vec![place(10, 1)]; a.extend(frames(1));
        let mut b = vec![place(50, 1)]; b.extend(frames(1));
        let tags: Vec<(u16, &[swf::Tag])> = vec![(1, &a), (10, &b), (11, &b)];
        let clips = Clips::from_tags(tags, &BTreeMap::new(), Cow::Owned(Vec::new()));
        let kind = |p: &Placed| if clips.is_clip(p.char_id) { Kind::Clip } else { Kind::Art(String::new()) };
        let drawn = |id| {
            let mut out = Vec::new();
            clips.kid_leaves(1, 0, 1, id, false, &ImageLocalMatrix::default(), &Tint::ID, &kind, &mut out);
            out.len()
        };
        assert_eq!((drawn(10), drawn(11)), (1, 0));
    }
}

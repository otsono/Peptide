//! What a clip placed inside another clip shows, at any depth.
//!
//! A placed clip starts on its first frame the moment it is placed and moves on one frame a
//! frame, looping at its end. A placement's `ratio` picks no frame for a clip: the player keeps
//! it only as the instance's stamp (a clip re-placed every few frames carries the frame number it
//! was placed on). As the playhead lands on a frame, that frame's script runs: a `stop` holds it,
//! a jump moves it, and a clip that hides or removes itself is gone until it is placed again.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use crate::abc_parser::{AbcFile, LabelJump};
use crate::image_extractor::ImageLocalMatrix;
use crate::swf_timeline::{self, Placed, Tint};

/// A clip's frame scripts, as far as they move its own playhead.
pub(crate) struct Scripts {
    jumps: Vec<(u32, LabelJump)>,
    labels: HashMap<String, usize>,
    /// (1-based frame, whether that frame's script leaves its clip shown)
    shows: Vec<(u32, bool)>,
}

impl Scripts {
    /// the playhead lands on `pos`: what that frame's script does to it. a jump doesn't run the
    /// script of the frame it lands on, so two frames that send to each other can't spin
    fn land(&self, pos: &mut usize, stopped: &mut bool, shown: &mut bool, len: usize) {
        if let Some((_, v)) = self.shows.iter().find(|(f, _)| *f as usize == *pos + 1) { *shown = *v }
        let Some((_, j)) = self.jumps.iter().find(|(f, _)| *f as usize == *pos + 1) else { return };
        let to = |l: &str| self.labels.get(l).copied();
        match j {
            LabelJump::Stop => *stopped = true,
            LabelJump::Hold(l) => { if let Some(f) = to(l) { *pos = f } *stopped = true }
            LabelJump::Always(l) => { if let Some(f) = to(l) { *pos = f } }
            LabelJump::Chance { pct, target } => { if *pct >= 50 { if let Some(f) = to(target) { *pos = f } } }
            LabelJump::ToFrame(k) => *pos = (*k as usize).saturating_sub(1).min(len.saturating_sub(1)),
        }
    }
}

/// What a placement is to the caller reading pictures out of it.
pub enum Kind {
    /// a picture, under this name
    Art(String),
    /// a clip to look inside
    Clip,
    /// nothing drawn
    Skip,
}

/// A picture a nested clip draws: the placed id, its name, where it lands (through every clip
/// above it, alpha included) and its colour through those clips.
pub struct Leaf {
    pub id: u16,
    pub name: String,
    pub matrix: ImageLocalMatrix,
    pub tint: Tint,
}

const MAX_NEST: u32 = 16;

/// The package's clips, their timelines and their frame scripts.
pub struct Clips<'a> {
    sprites: BTreeMap<u16, &'a swf::Sprite<'a>>,
    classes: HashMap<u16, String>,
    abcs: Cow<'a, [AbcFile]>,
    timelines: RefCell<HashMap<u16, Rc<Vec<Vec<Placed>>>>>,
    scripts: RefCell<HashMap<u16, Rc<Scripts>>>,
    /// where a clip's playhead is each frame after it was placed (and whether it shows), and
    /// whether its scripts have stopped it
    #[allow(clippy::type_complexity)]
    heads: RefCell<HashMap<u16, (Vec<(usize, bool)>, bool)>>,
}

impl<'a> Clips<'a> {
    pub fn new(swf: &'a swf::Swf<'a>, abcs: Cow<'a, [AbcFile]>) -> Self {
        let mut c = Clips {
            sprites: BTreeMap::new(), classes: HashMap::new(), abcs,
            timelines: Default::default(), scripts: Default::default(), heads: Default::default(),
        };
        for tag in &swf.tags {
            match tag {
                swf::Tag::DefineSprite(s) => { c.sprites.insert(s.id, s); }
                swf::Tag::SymbolClass(links) => for k in links {
                    c.classes.insert(k.id, k.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string());
                },
                _ => {}
            }
        }
        c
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
            .or_insert_with(|| Rc::new(swf_timeline::frames(&sprite.tags))).clone())
    }

    fn scripts_of(&self, id: u16) -> Rc<Scripts> {
        if let Some(s) = self.scripts.borrow().get(&id) { return s.clone() }
        let class = self.classes.get(&id);
        let jumps = class
            .map(|c| self.abcs.iter().flat_map(|a| crate::abc_parser::extract_label_jumps(a, c)).collect())
            .unwrap_or_default();
        let mut labels = HashMap::new();
        let mut frame = 0usize;
        for tag in self.sprites.get(&id).map(|s| &s.tags[..]).unwrap_or(&[]) {
            match tag {
                swf::Tag::FrameLabel(fl) => { labels.entry(fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string()).or_insert(frame); }
                swf::Tag::ShowFrame => frame += 1,
                _ => {}
            }
        }
        // (a frame's script that shows or hides its own clip, or takes it off its parent)
        let seen = crate::re!(r"(?:^|[\s;{(])(?:self\.|this\.)?visible\s*=\s*(true|false)\b");
        let gone = crate::re!(r"removeChild\(\s*(?:this|self)\s*\)");
        let shows = class
            .map(|c| self.abcs.iter().flat_map(|a| crate::abc_parser::extract_frame_scripts(a, c))
                .filter_map(|(f, code)| if gone.is_match(&code) { Some((f, false)) }
                    else { seen.captures_iter(&code).last().map(|m| (f, &m[1] == "true")) })
                .collect())
            .unwrap_or_default();
        let s = Rc::new(Scripts { jumps, labels, shows });
        self.scripts.borrow_mut().insert(id, s.clone());
        s
    }

    /// Where clip `id`'s playhead is `age` frames after it was placed, and whether its scripts
    /// have left it shown.
    pub fn playhead(&self, id: u16, age: usize) -> (usize, bool) {
        let len = self.frames_of(id).map(|f| f.len()).unwrap_or(1).max(1);
        let s = self.scripts_of(id);
        if s.jumps.is_empty() && s.shows.is_empty() { return (age % len, true) }
        let mut heads = self.heads.borrow_mut();
        let run = heads.entry(id).or_insert_with(|| {
            let (mut pos, mut stopped, mut shown) = (0usize, false, true);
            s.land(&mut pos, &mut stopped, &mut shown, len);
            (vec![(pos, shown)], stopped)
        });
        while run.0.len() <= age {
            let &(mut pos, mut shown) = run.0.last().unwrap_or(&(0, true));
            if !run.1 {
                pos = (pos + 1) % len;
                s.land(&mut pos, &mut run.1, &mut shown, len);
            }
            run.0.push((pos, shown));
        }
        run.0[age]
    }

    /// How long the instance `p` has been placed when the clip holding it, `parent`, has run
    /// `age` frames from its own placement: back through the parent's playhead for as long as
    /// that same instance holds the depth.
    pub fn age_in(&self, parent: u16, age: usize, p: &Placed) -> usize {
        let Some(timeline) = self.frames_of(parent) else { return 0 };
        (0..age).rev()
            .take_while(|t| timeline[self.playhead(parent, *t).0].iter()
                .any(|q| q.depth == p.depth && q.char_id == p.char_id && q.born == p.born))
            .count()
    }

    /// The pictures clip `id` draws `age` frames after it was placed, through `at` and `tint`,
    /// back to front. `kind` says what each placement is to the caller.
    pub fn leaves(&self, id: u16, age: usize, at: &ImageLocalMatrix, tint: &Tint,
                  kind: &dyn Fn(&Placed) -> Kind, out: &mut Vec<Leaf>) {
        self.walk(id, age, at, tint, kind, 0, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(&self, id: u16, age: usize, at: &ImageLocalMatrix, tint: &Tint,
            kind: &dyn Fn(&Placed) -> Kind, nest: u32, out: &mut Vec<Leaf>) {
        if nest > MAX_NEST { return }
        let Some(timeline) = self.frames_of(id) else { return };
        let (frame, shown) = self.playhead(id, age);
        if !shown { return }
        for p in &timeline[frame] {
            if !p.visible || p.clip_depth.is_some()
                || p.name.as_deref().is_some_and(|n| crate::sprite_parser::BoxType::from_instance_name(n).is_some()) { continue }
            let mut m = at.compose(&ImageLocalMatrix::from_abcd(p.matrix.a, p.matrix.b, p.matrix.c, p.matrix.d, p.matrix.tx, p.matrix.ty));
            m.alpha = at.alpha * p.alpha;
            let t = p.tint.unwrap_or(Tint::ID).under(tint);
            match kind(p) {
                Kind::Skip => {}
                Kind::Art(name) => out.push(Leaf { id: p.char_id, name, matrix: m, tint: t }),
                Kind::Clip if self.is_clip(p.char_id) => {
                    let inner = self.age_in(id, age, p);
                    self.walk(p.char_id, inner, &m, &t, kind, nest + 1, out);
                }
                Kind::Clip => {}
            }
        }
    }
}

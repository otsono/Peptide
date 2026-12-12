//! A package with its clips set to play the way the editor sets them (`clip_frames::ClipDef`).
//!
//! a nested clip set to play some way other than through its own scripts becomes a clip of its
//! own: its frames laid out in the order that way of playing shows them (from the first frame
//! set, round again for a loop, held on the last for once, one frame for single), each a full
//! picture of what that frame shows. the clip placing it places the new one instead. a clip on
//! the way down to it is copied (keeping its class), so only this use changes.
//! a nested clip set to draw with a blend mode has its placements written with it. every other
//! tag of the package is kept byte for byte.
//!
//! a clip made this way plays its frames only: its frame scripts and class are left off, which is
//! what setting it to loop, once or single asks for. its labels are kept, on the frame they now
//! land on (the first, where that frame is no longer played), so code that sends it to one still
//! finds it.

use crate::clip_frames::{ClipDef, Mode, Play};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, HashMap};

/// how many frames a clip played once is held for, past its end: as long as a clip can be
const HELD_TO: usize = u16::MAX as usize;

/// what changes under one clip: how it plays (none for a clip set to play itself), and what changes
/// under the clips it places, by the placement (depth, clip)
#[derive(Default, Debug)]
struct Node { play: Option<Play>, kids: BTreeMap<(u16, u16), Node> }

impl Node {
    fn changes(&self) -> bool { self.play.is_some_and(|p| p.mode != Mode::Scripted || p.blend.is_some()) || self.kids.values().any(Node::changes) }
}

/// the package's SWF with every clip in `defs` set to play as it says. a def that changes nothing
/// leaves the package as it was. says which clips it set (by the placements to them, from the clip
/// the package exports).
pub fn write_plays(swf_bytes: &[u8], defs: &[ClipDef]) -> Result<(Vec<u8>, Vec<String>)> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let exported: HashMap<String, u16> = crate::clip_frames::clips(&parsed).into_iter().map(|c| (c.name, c.id)).collect();

    // every def, as changes under the clip the package exports it from
    let mut roots: BTreeMap<u16, Node> = BTreeMap::new();
    let mut said = Vec::new();
    let mut defs: Vec<&ClipDef> = defs.iter().collect();
    defs.sort_by_key(|d| d.path.len());       // (a clip brought in from inside another is applied after it)
    for def in defs {
        let Some(&root) = exported.get(&def.root) else { bail!("the package exports no clip named {}", def.root) };
        for (key, play) in &def.nested {
            let mut at = roots.entry(root).or_default();
            let mut steps = def.path.clone();
            for step in key.split('/') {
                let (d, c) = step.split_once(':').and_then(|(d, c)| Some((d.parse().ok()?, c.parse().ok()?)))
                    .ok_or_else(|| anyhow!("{key} is not a nested clip's placements"))?;
                steps.push((d, c));
            }
            for s in &steps { at = at.kids.entry(*s).or_default(); }
            at.play = Some(*play);
            if play.mode != Mode::Scripted || play.blend.is_some() {
                said.push(format!("{} {}", def.root, steps.iter().map(|(d, c)| format!("{d}:{c}")).collect::<Vec<_>>().join("/")));
            }
        }
    }
    roots.retain(|_, n| n.changes());
    if roots.is_empty() { return Ok((swf_bytes.to_vec(), said)); }

    let ranges = tag_ranges(&buf.data)?;
    if ranges.len() != parsed.tags.len() { bail!("the package's tags read as {} and {}", ranges.len(), parsed.tags.len()); }
    let mut sprites: HashMap<u16, Clip> = HashMap::new();
    let mut classes: HashMap<u16, &swf::SwfStr> = HashMap::new();
    for (t, &(a, b)) in parsed.tags.iter().zip(&ranges) {
        match t {
            swf::Tag::DefineSprite(s) => {
                // (its own tags' bytes: past the tag's header, the id and the frame count)
                let head = u16::from_le_bytes([buf.data[a], buf.data[a + 1]]);
                let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
                let raw = &buf.data[body + 4..b];
                let inner = tag_ranges(raw)?;
                let tags: Vec<&swf::Tag> = s.tags.iter().filter(|t| !matches!(t, swf::Tag::End)).collect();
                if inner.len() != tags.len() { bail!("clip {}'s tags read as {} and {}", s.id, inner.len(), tags.len()); }
                sprites.insert(s.id, Clip { frames: s.num_frames, tags, raw, inner });
            }
            swf::Tag::SymbolClass(links) => for l in links { classes.insert(l.id, l.class_name); },
            _ => {}
        }
    }
    let mut w = Writer { version: buf.header.version(), next: next_id(&buf.data, &ranges)?, sprites, classes, links: Vec::new() };
    // each changed clip's new tags, by the place of the tag it replaces; new clips go just before
    let mut replaced: HashMap<usize, Vec<u8>> = HashMap::new();
    let index: HashMap<u16, usize> = parsed.tags.iter().enumerate().filter_map(|(i, t)| match t { swf::Tag::DefineSprite(s) => Some((s.id, i)), _ => None }).collect();
    for (root, node) in &roots {
        let frames = w.sprites.get(root).map(|s| s.frames).ok_or_else(|| anyhow!("clip {root} is not a clip"))?;
        let mut made = Vec::new();
        let (raw, _) = w.under(*root, node, &mut made)?;
        let mut bytes = Vec::new();
        for (id, n, inner) in made { bytes.extend(sprite_tag(id, n, &inner)); }
        bytes.extend(sprite_tag(*root, frames, &raw));
        replaced.insert(index[root], bytes);
    }
    let links = std::mem::take(&mut w.links);
    let last_links = parsed.tags.iter().rposition(|t| matches!(t, swf::Tag::SymbolClass(_)));

    let mut out = Vec::with_capacity(buf.data.len() + 4096);
    for (i, (a, b)) in ranges.iter().enumerate() {
        match replaced.get(&i) { Some(bytes) => out.extend_from_slice(bytes), None => out.extend_from_slice(&buf.data[*a..*b]) }
        if Some(i) == last_links && !links.is_empty() {
            let links: Vec<swf::SymbolClassLink> = links.iter().map(|(id, c)| swf::SymbolClassLink { id: *id, class_name: c }).collect();
            out.extend(w.encode(&swf::Tag::SymbolClass(links))?);
        }
    }
    out.extend_from_slice(&[0, 0]);         // (End)
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, said))
}

/// the package with frame labels of clip `clip` renamed (old name to new), every other tag kept byte
/// for byte. says each label renamed.
pub fn rename_labels(swf_bytes: &[u8], clip: u16, renames: &BTreeMap<String, String>) -> Result<(Vec<u8>, Vec<String>)> {
    if renames.is_empty() { return Ok((swf_bytes.to_vec(), Vec::new())); }
    let buf = swf::decompress_swf(swf_bytes)?;
    let parsed = swf::parse_swf(&buf)?;
    let ranges = tag_ranges(&buf.data)?;
    if ranges.len() != parsed.tags.len() { bail!("the package's tags read as {} and {}", ranges.len(), parsed.tags.len()); }
    let at = parsed.tags.iter().position(|t| matches!(t, swf::Tag::DefineSprite(s) if s.id == clip)).ok_or_else(|| anyhow!("clip {clip} is not a clip"))?;
    let swf::Tag::DefineSprite(sprite) = &parsed.tags[at] else { unreachable!() };
    let (a, b) = ranges[at];
    let head = u16::from_le_bytes([buf.data[a], buf.data[a + 1]]);
    let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
    let raw = &buf.data[body + 4..b];
    let inner = tag_ranges(raw)?;
    let tags: Vec<&swf::Tag> = sprite.tags.iter().filter(|t| !matches!(t, swf::Tag::End)).collect();
    if inner.len() != tags.len() { bail!("clip {clip}'s tags read as {} and {}", inner.len(), tags.len()); }
    let version = buf.header.version();
    let (mut bytes, mut said) = (Vec::with_capacity(raw.len() + 64), Vec::new());
    for (t, &(s, e)) in tags.iter().zip(&inner) {
        let swf::Tag::FrameLabel(l) = t else { bytes.extend_from_slice(&raw[s..e]); continue };
        let was = l.label.to_str_lossy(encoding_rs::WINDOWS_1252);
        let Some(now) = renames.get(was.as_ref()) else { bytes.extend_from_slice(&raw[s..e]); continue };
        let label = swf::SwfStr::from_utf8_str(now);
        swf::write::write_tag(&swf::Tag::FrameLabel(swf::FrameLabel { label, is_anchor: l.is_anchor }), version, &mut bytes).map_err(|e| anyhow!("writing a label: {e}"))?;
        said.push(format!("{was} to {now}"));
    }
    let mut out = Vec::with_capacity(buf.data.len() + 64);
    for (i, &(s, e)) in ranges.iter().enumerate() {
        if i == at { out.extend(sprite_tag(clip, sprite.num_frames, &bytes)) } else { out.extend_from_slice(&buf.data[s..e]) }
    }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, said))
}

/// a DefineSprite tag from its own tags' bytes (an End is put after them)
pub(crate) fn sprite_tag(id: u16, frames: u16, inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(inner.len() + 12);
    out.extend_from_slice(&((39u16 << 6) | 0x3f).to_le_bytes());
    out.extend_from_slice(&((inner.len() + 6) as u32).to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    out.extend_from_slice(inner);
    out.extend_from_slice(&[0, 0]);
    out
}

/// where in a PlaceObject tag's own bytes (past its header) its character id is, and its depth
fn place_at(code: u16, body: &[u8]) -> Option<(usize, u16)> {
    let u16_at = |i: usize| body.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    match code {
        4 => Some((0, u16_at(2)?)),
        26 => if body.first()? & 0x02 != 0 { Some((3, u16_at(1)?)) } else { None },
        70 => {
            let (f1, f2) = (*body.first()?, *body.get(1)?);
            if f1 & 0x02 == 0 { return None }
            let mut at = 4;
            if f2 & 0x08 != 0 || (f2 & 0x10 != 0 && f1 & 0x02 != 0) {
                at += body.get(at..)?.iter().position(|b| *b == 0)? + 1;
            }
            Some((at, u16_at(2)?))
        }
        _ => None,
    }
}


/// whether two SWFs of one package hold the same tags but for their code: anything else that
/// differs (a clip, a picture, a sound) is only taken by reading the package again
pub fn same_but_code(a: &[u8], b: &[u8]) -> Result<bool> {
    let (a, b) = (swf::decompress_swf(a)?, swf::decompress_swf(b)?);
    // (DoAbc, DoAbc2)
    let rest = |data: &[u8]| -> Result<Vec<(usize, usize)>> {
        Ok(tag_ranges(data)?.into_iter().filter(|&(s, _)| !matches!(u16::from_le_bytes([data[s], data[s + 1]]) >> 6, 72 | 82)).collect())
    };
    let (ra, rb) = (rest(&a.data)?, rest(&b.data)?);
    Ok(ra.len() == rb.len() && ra.iter().zip(&rb).all(|(&(s, e), &(t, f))| a.data[s..e] == b.data[t..f]))
}

/// each top-level tag's bytes, header and all, up to the End tag
pub fn tag_ranges(data: &[u8]) -> Result<Vec<(usize, usize)>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 2 <= data.len() {
        let head = u16::from_le_bytes([data[at], data[at + 1]]);
        let (code, short) = (head >> 6, (head & 0x3f) as usize);
        let (body, len) = if short == 0x3f {
            let l = data.get(at + 2..at + 6).ok_or_else(|| anyhow!("a tag runs past the package"))?;
            (at + 6, u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize)
        } else { (at + 2, short) };
        if code == 0 { break }
        let end = body + len;
        if end > data.len() { bail!("a tag runs past the package") }
        out.push((at, end));
        at = end;
    }
    Ok(out)
}

/// the first character id past every one the package defines
pub(crate) fn next_id(data: &[u8], ranges: &[(usize, usize)]) -> Result<u16> {
    // (every tag that defines a character starts its body with the id)
    const DEFINES: &[u16] = &[2, 6, 7, 10, 11, 14, 20, 21, 22, 32, 33, 34, 35, 36, 37, 39, 46, 48, 60, 75, 83, 84, 87, 90, 91];
    let mut top = 0u16;
    for &(a, _) in ranges {
        let head = u16::from_le_bytes([data[a], data[a + 1]]);
        if !DEFINES.contains(&(head >> 6)) { continue }
        let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
        if let Some(id) = data.get(body..body + 2) { top = top.max(u16::from_le_bytes([id[0], id[1]])) }
    }
    top.checked_add(1).ok_or_else(|| anyhow!("the package has no character id left for a new clip"))
}

/// what each placement (depth, clip) of a timeline places instead, and the blend it is drawn with
type Swaps = HashMap<(u16, u16), (u16, Option<swf::BlendMode>)>;

/// a clip of the package: its frame count, its tags read, and their bytes
struct Clip<'a> { frames: u16, tags: Vec<&'a swf::Tag<'a>>, raw: &'a [u8], inner: Vec<(usize, usize)> }

struct Writer<'a> {
    version: u8,
    next: u16,
    sprites: HashMap<u16, Clip<'a>>,
    classes: HashMap<u16, &'a swf::SwfStr>,
    /// a copied clip and the class it keeps
    links: Vec<(u16, &'a swf::SwfStr)>,
}

impl<'a> Writer<'a> {
    fn encode(&self, tag: &swf::Tag) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        swf::write::write_tag(tag, self.version, &mut out).map_err(|e| anyhow!("writing a clip: {e}"))?;
        Ok(out)
    }

    fn fresh(&mut self) -> Result<u16> {
        let id = self.next;
        self.next = self.next.checked_add(1).ok_or_else(|| anyhow!("the package has no character id left for a new clip"))?;
        Ok(id)
    }

    /// clip `id`'s own tags' bytes with what `node` changes under it (each placement it names
    /// placing the clip made for it), and those swaps. new clips go in `made`, those they need first.
    fn under(&mut self, id: u16, node: &Node, made: &mut Vec<(u16, u16, Vec<u8>)>) -> Result<(Vec<u8>, Swaps)> {
        let mut swap: Swaps = HashMap::new();
        for (&(depth, clip), kid) in &node.kids {
            if !kid.changes() { continue }
            let blend = kid.play.and_then(|p| p.blend);
            // (a clip only drawn another way is placed as it was, with that blend)
            if !kid.kids.values().any(Node::changes) && kid.play.is_none_or(|p| p.mode == Mode::Scripted) {
                swap.insert((depth, clip), (clip, blend));
                continue;
            }
            let frames = self.sprites.get(&clip).map(|s| s.frames).ok_or_else(|| anyhow!("clip {clip} is not a clip"))?;
            let (inner, below) = self.under(clip, kid, made)?;
            let to = match kid.play {
                Some(p) if p.mode != Mode::Scripted => {
                    let (n, bytes) = self.laid_out(clip, &below, p)?;
                    let to = self.fresh()?;
                    made.push((to, n, bytes));
                    to
                }
                // a clip that plays itself, with changes further down: copied, with its class
                _ => {
                    let to = self.fresh()?;
                    if let Some(c) = self.classes.get(&clip) { self.links.push((to, c)) }
                    made.push((to, frames, inner));
                    to
                }
            };
            swap.insert((depth, clip), (to, blend));
        }
        let s = &self.sprites[&id];
        // (its own End is left off: `sprite_tag` puts one after)
        let mut raw = Vec::with_capacity(s.raw.len());
        for (t, &(a, b)) in s.tags.iter().zip(&s.inner) {
            let head = u16::from_le_bytes([s.raw[a], s.raw[a + 1]]);
            let body = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
            let Some((at, depth)) = place_at(head >> 6, &s.raw[body..b]) else { raw.extend_from_slice(&s.raw[a..b]); continue };
            let c = u16::from_le_bytes([s.raw[body + at], s.raw[body + at + 1]]);
            match (swap.get(&(depth, c)), t) {
                // drawn another way: the placement written again with its blend
                (Some(&(to, Some(blend))), swf::Tag::PlaceObject(p)) => {
                    let mut q = copy(p);
                    q.version = 3;
                    q.blend_mode = Some(blend);
                    q.action = match q.action { swf::PlaceObjectAction::Replace(_) => swf::PlaceObjectAction::Replace(to), _ => swf::PlaceObjectAction::Place(to) };
                    raw.extend(self.encode(&swf::Tag::PlaceObject(Box::new(q)))?);
                }
                (Some(&(to, None)), _) => {
                    let from = raw.len();
                    raw.extend_from_slice(&s.raw[a..b]);
                    let at = from + (body - a) + at;
                    raw[at..at + 2].copy_from_slice(&to.to_le_bytes());
                }
                _ => raw.extend_from_slice(&s.raw[a..b]),
            }
        }
        Ok((raw, swap))
    }

    /// clip `id`'s frames in the order `play` shows them, each laid out whole, its placements
    /// swapped as `swap` says: its frame count and its own tags' bytes
    fn laid_out(&self, id: u16, swap: &Swaps, play: Play) -> Result<(u16, Vec<u8>)> {
        let s = &self.sprites[&id];
        let (lists, extras, labels) = pictures(s, swap);
        let n = lists.len().max(1);
        let first = play.first.min(n - 1);
        let order: Vec<usize> = match play.mode {
            Mode::Single => vec![first],
            Mode::Once => (first..n).collect(),
            _ => (first..n).chain(0..first).collect(),
        };
        let mut out: Vec<u8> = Vec::new();
        let empty = BTreeMap::new();
        let mut before: &BTreeMap<u16, swf::PlaceObject> = &empty;
        for (i, &f) in order.iter().enumerate() {
            // (labels on the frame they land on, or on the first where theirs is not played)
            for (label, at) in &labels {
                let lands = order.iter().position(|g| g == at);
                if lands == Some(i) || (i == 0 && lands.is_none()) { out.extend(self.encode(&swf::Tag::FrameLabel(swf::FrameLabel { label, is_anchor: false }))?) }
            }
            let now = lists.get(f).unwrap_or(&empty);
            for (depth, was) in before {
                if now.get(depth).is_none_or(|p| char_of(p) != char_of(was)) {
                    out.extend(self.encode(&swf::Tag::RemoveObject(swf::RemoveObject { depth: *depth, character_id: None }))?);
                }
            }
            for (depth, p) in now {
                match before.get(depth) {
                    Some(was) if char_of(was) == char_of(p) => if !same(was, p) {
                        let mut m = copy(p);
                        m.action = swf::PlaceObjectAction::Modify;
                        out.extend(self.encode(&swf::Tag::PlaceObject(Box::new(m)))?);
                    },
                    _ => out.extend(self.encode(&swf::Tag::PlaceObject(Box::new(copy(p))))?),
                }
            }
            for &(a, b) in extras.get(f).map(|e| e.as_slice()).unwrap_or(&[]) { out.extend_from_slice(&s.raw[a..b]) }
            out.extend_from_slice(&[0x40, 0x00]);            // (ShowFrame)
            before = now;
        }
        let mut count = order.len();
        if play.mode == Mode::Once {
            // held on its last frame: frames that change nothing, for as long as a clip can run
            while count < HELD_TO { out.extend_from_slice(&[0x40, 0x00]); count += 1 }
        }
        Ok((count as u16, out))
    }
}

/// what each frame of a clip shows, by depth, each placement whole (with what it places, swapped
/// as `swap` says); each frame's other tags (by their bytes in the clip); and its labels with the
/// frame each is on
#[allow(clippy::type_complexity)]
fn pictures<'a>(s: &Clip<'a>, swap: &Swaps) -> (Vec<BTreeMap<u16, swf::PlaceObject<'a>>>, Vec<Vec<(usize, usize)>>, Vec<(&'a swf::SwfStr, usize)>) {
    let (mut lists, mut extras, mut labels) = (Vec::new(), Vec::new(), Vec::new());
    let mut list: BTreeMap<u16, swf::PlaceObject<'a>> = BTreeMap::new();
    let mut extra = Vec::new();
    let to = |depth: u16, c: u16| swap.get(&(depth, c)).copied().unwrap_or((c, None));
    for (t, range) in s.tags.iter().zip(&s.inner) {
        match t {
            swf::Tag::PlaceObject(p) => match p.action {
                swf::PlaceObjectAction::Place(c) => {
                    let (c, blend) = to(p.depth, c);
                    let mut q = copy(p);
                    q.version = 3;
                    q.action = swf::PlaceObjectAction::Place(c);
                    if blend.is_some() { q.blend_mode = blend }
                    list.insert(p.depth, q);
                }
                swf::PlaceObjectAction::Replace(c) => {
                    let (c, blend) = to(p.depth, c);
                    match list.get_mut(&p.depth) {
                        Some(was) => { merge(was, p); was.action = swf::PlaceObjectAction::Place(c); if blend.is_some() { was.blend_mode = blend } }
                        None => { let mut q = copy(p); q.version = 3; q.action = swf::PlaceObjectAction::Place(c); if blend.is_some() { q.blend_mode = blend } list.insert(p.depth, q); }
                    }
                }
                _ => if let Some(was) = list.get_mut(&p.depth) { merge(was, p) },
            },
            swf::Tag::RemoveObject(r) => { list.remove(&r.depth); }
            swf::Tag::FrameLabel(l) => labels.push((l.label, lists.len())),
            swf::Tag::ShowFrame => { lists.push(list.iter().map(|(d, p)| (*d, copy(p))).collect()); extras.push(std::mem::take(&mut extra)); }
            swf::Tag::End => {}
            _ => extra.push(*range),
        }
    }
    (lists, extras, labels)
}

fn char_of(p: &swf::PlaceObject) -> Option<u16> {
    match p.action { swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) => Some(c), _ => None }
}

/// what a later placement at the same depth changes
pub(crate) fn merge<'a>(was: &mut swf::PlaceObject<'a>, p: &swf::PlaceObject<'a>) {
    if p.matrix.is_some() { was.matrix = p.matrix }
    if p.color_transform.is_some() { was.color_transform = p.color_transform }
    if p.ratio.is_some() { was.ratio = p.ratio }
    if p.name.is_some() { was.name = p.name }
    if p.clip_depth.is_some() { was.clip_depth = p.clip_depth }
    if p.class_name.is_some() { was.class_name = p.class_name }
    if p.filters.is_some() { was.filters = p.filters.clone() }
    if p.background_color.is_some() { was.background_color = p.background_color }
    if p.blend_mode.is_some() { was.blend_mode = p.blend_mode }
    if p.is_bitmap_cached.is_some() { was.is_bitmap_cached = p.is_bitmap_cached }
    if p.is_visible.is_some() { was.is_visible = p.is_visible }
}

fn same(a: &swf::PlaceObject, b: &swf::PlaceObject) -> bool {
    a.matrix == b.matrix && a.color_transform == b.color_transform && a.ratio == b.ratio && a.name == b.name
        && a.clip_depth == b.clip_depth && a.filters == b.filters && a.blend_mode == b.blend_mode && a.is_visible == b.is_visible
}

pub(crate) fn copy<'a>(p: &swf::PlaceObject<'a>) -> swf::PlaceObject<'a> {
    swf::PlaceObject {
        version: p.version, action: p.action, depth: p.depth, matrix: p.matrix, color_transform: p.color_transform,
        ratio: p.ratio, name: p.name, clip_depth: p.clip_depth, class_name: p.class_name, filters: p.filters.clone(),
        background_color: p.background_color, blend_mode: p.blend_mode, clip_actions: p.clip_actions.clone(),
        has_image: p.has_image, is_bitmap_cached: p.is_bitmap_cached, is_visible: p.is_visible, amf_data: p.amf_data,
    }
}

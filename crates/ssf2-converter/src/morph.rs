//! morphing shapes: a shape stated at its start and its end, which a clip places part of the way
//! between the two, a little further on each frame. nothing past this file follows one as it
//! moves: `read` gives a package whose morphs stand still, one for each state its clips show.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use swf::{
    Color, DefineMorphShape, FillStyle, Fixed16, Gradient, GradientRecord, MorphShape, PlaceObjectAction as Action, Point,
    PointDelta, Rectangle, Shape, ShapeFlag, ShapeRecord, ShapeStyles, StyleChangeData, Swf, SwfBuf, Tag, Twips,
};

/// A package's tags, each state its clips show a morph in a morph of its own that stays that way.
/// The first keeps the morph's id, so a morph shown in one state is the only one there is.
/// The same package always gives the same ids. (For reading: what is saved is the package's own.)
pub fn read(buf: &SwfBuf) -> swf::error::Result<Swf<'_>> {
    let mut swf = swf::parse_swf(buf)?;
    hold_still(&mut swf.tags);
    Ok(swf)
}

fn hold_still(tags: &mut Vec<Tag>) {
    let morphs: BTreeMap<u16, DefineMorphShape> = tags.iter().filter_map(|t| if let Tag::DefineMorphShape(m) = t { Some((m.id, (**m).clone())) } else { None }).collect();
    if morphs.is_empty() { return }
    let used: BTreeSet<u16> = tags.iter().filter_map(id_of).collect();
    let last = used.last().copied().unwrap_or(0);
    let free = (last..u16::MAX).skip(1).chain(1..last).filter(|id| !used.contains(id));
    let mut states = States { morphs, free: Box::new(free), ids: HashMap::new(), made: BTreeMap::new() };
    for t in tags.iter_mut() {
        if let Tag::DefineSprite(s) = t { states.follow(&mut s.tags) }
    }
    states.follow(tags);
    let mut made = states.made;
    *tags = std::mem::take(tags).into_iter().flat_map(|t| match t {
        Tag::DefineMorphShape(m) => made.remove(&m.id).unwrap_or_else(|| vec![(m.id, at(&m, 0))]).into_iter()
            .map(|(id, s)| Tag::DefineMorphShape(Box::new(DefineMorphShape { version: m.version, id, flags: m.flags, end: s.clone(), start: s }))).collect(),
        t => vec![t],
    }).collect();
}

struct States<'a> {
    morphs: BTreeMap<u16, DefineMorphShape>,
    free: Box<dyn Iterator<Item = u16> + 'a>,
    /// the id each morph has at each ratio
    ids: HashMap<(u16, u16), u16>,
    /// the states made of each morph, each under its id
    made: BTreeMap<u16, Vec<(u16, MorphShape)>>,
}

impl States<'_> {
    fn id(&mut self, morph: u16, ratio: u16) -> u16 {
        if let Some(id) = self.ids.get(&(morph, ratio)) { return *id }
        let state = at(&self.morphs[&morph], ratio);
        let made = self.made.entry(morph).or_default();
        let id = match made.iter().find(|(_, s)| *s == state) {
            Some((id, _)) => *id,
            None => {
                // (with every id taken, the state before it stands for this one)
                let id = if made.is_empty() { Some(morph) } else { self.free.next() };
                match id {
                    Some(id) => { made.push((id, state)); id }
                    None => made[made.len() - 1].0,
                }
            }
        };
        self.ids.insert((morph, ratio), id);
        id
    }

    /// A timeline's placements of morphs, each made one of the state it shows.
    fn follow(&mut self, tags: &mut [Tag]) {
        // the morph on each depth, and how far along it is
        let mut on: HashMap<u16, (u16, u16)> = HashMap::new();
        for t in tags {
            match t {
                Tag::PlaceObject(p) => {
                    let had = on.get(&p.depth).copied();
                    let now = match p.action {
                        Action::Place(id) => self.morphs.contains_key(&id).then(|| (id, p.ratio.unwrap_or(0))),
                        Action::Replace(id) => self.morphs.contains_key(&id).then(|| (id, p.ratio.or(had.map(|h| h.1)).unwrap_or(0))),
                        Action::Modify => had.map(|(id, r)| (id, p.ratio.unwrap_or(r))),
                        Action::None => continue,
                    };
                    let Some((id, ratio)) = now else { on.remove(&p.depth); continue };
                    on.insert(p.depth, (id, ratio));
                    let shown = self.id(id, ratio);
                    p.action = match p.action {
                        Action::Place(_) => Action::Place(shown),
                        Action::Modify if had.is_some_and(|(i, r)| self.id(i, r) == shown) => Action::Modify,
                        _ => Action::Replace(shown),
                    };
                }
                Tag::RemoveObject(r) => { on.remove(&r.depth); }
                _ => {}
            }
        }
    }
}

/// The id a tag defines something under.
fn id_of(tag: &Tag) -> Option<u16> {
    Some(match tag {
        Tag::DefineShape(s) => s.id,
        Tag::DefineMorphShape(m) => m.id,
        Tag::DefineSprite(s) => s.id,
        Tag::DefineBits { id, .. } | Tag::DefineBitsJpeg2 { id, .. } => *id,
        Tag::DefineBitsJpeg3(j) => j.id,
        Tag::DefineBitsLossless(b) => b.id,
        Tag::DefineSound(s) => s.id,
        Tag::DefineFont(f) => f.id,
        Tag::DefineFont2(f) => f.id,
        Tag::DefineFont4(f) => f.id,
        Tag::DefineText(t) | Tag::DefineText2(t) => t.id,
        Tag::DefineEditText(t) => t.id(),
        Tag::DefineButton(b) | Tag::DefineButton2(b) => b.id,
        Tag::DefineBinaryData(b) => b.id,
        Tag::DefineVideoStream(v) => v.id,
        _ => return None,
    })
}

/// A morph as a plain shape, `ratio` of 65535 of the way from its start to its end.
pub fn shape(m: &DefineMorphShape, ratio: u16) -> Shape {
    let s = if ratio == 0 || m.start == m.end { m.start.clone() } else { at(m, ratio) };
    Shape {
        version: 4, id: m.id, shape_bounds: s.shape_bounds, edge_bounds: s.edge_bounds, flags: ShapeFlag::empty(),
        styles: ShapeStyles { fill_styles: s.fill_styles, line_styles: s.line_styles }, shape: s.shape,
    }
}

fn at(m: &DefineMorphShape, ratio: u16) -> MorphShape {
    let t = ratio as f64 / 65535.0;
    let (a, b) = (&m.start, &m.end);
    MorphShape {
        shape_bounds: between_boxes(&a.shape_bounds, &b.shape_bounds, t),
        edge_bounds: between_boxes(&a.edge_bounds, &b.edge_bounds, t),
        fill_styles: a.fill_styles.iter().zip(&b.fill_styles).map(|(a, b)| fill(a, b, t)).collect(),
        line_styles: a.line_styles.iter().zip(&b.line_styles)
            .map(|(a, b)| a.clone().with_width(twips(a.width(), b.width(), t)).with_fill_style(fill(a.fill_style(), b.fill_style(), t))).collect(),
        shape: records(&a.shape, &b.shape, t),
    }
}

fn mix(a: f64, b: f64, t: f64) -> f64 { a + (b - a) * t }
fn twips(a: Twips, b: Twips, t: f64) -> Twips { Twips::new(mix(a.get() as f64, b.get() as f64, t).round() as i32) }
fn fixed(a: Fixed16, b: Fixed16, t: f64) -> Fixed16 { Fixed16::from_f64(mix(a.to_f64(), b.to_f64(), t)) }

fn between_boxes(a: &Rectangle<Twips>, b: &Rectangle<Twips>, t: f64) -> Rectangle<Twips> {
    Rectangle { x_min: twips(a.x_min, b.x_min, t), x_max: twips(a.x_max, b.x_max, t), y_min: twips(a.y_min, b.y_min, t), y_max: twips(a.y_max, b.y_max, t) }
}

fn matrix(a: &swf::Matrix, b: &swf::Matrix, t: f64) -> swf::Matrix {
    swf::Matrix { a: fixed(a.a, b.a, t), b: fixed(a.b, b.b, t), c: fixed(a.c, b.c, t), d: fixed(a.d, b.d, t), tx: twips(a.tx, b.tx, t), ty: twips(a.ty, b.ty, t) }
}

fn fill(a: &FillStyle, b: &FillStyle, t: f64) -> FillStyle {
    let byte = |a: u8, b: u8| mix(a as f64, b as f64, t).round() as u8;
    let color = |a: &Color, b: &Color| Color { r: byte(a.r, b.r), g: byte(a.g, b.g), b: byte(a.b, b.b), a: byte(a.a, b.a) };
    let gradient = |a: &Gradient, b: &Gradient| Gradient {
        matrix: matrix(&a.matrix, &b.matrix, t), spread: a.spread, interpolation: a.interpolation,
        records: a.records.iter().zip(&b.records).map(|(a, b)| GradientRecord { ratio: byte(a.ratio, b.ratio), color: color(&a.color, &b.color) }).collect(),
    };
    match (a, b) {
        (FillStyle::Color(a), FillStyle::Color(b)) => FillStyle::Color(color(a, b)),
        (FillStyle::LinearGradient(a), FillStyle::LinearGradient(b)) => FillStyle::LinearGradient(gradient(a, b)),
        (FillStyle::RadialGradient(a), FillStyle::RadialGradient(b)) => FillStyle::RadialGradient(gradient(a, b)),
        (FillStyle::FocalGradient { gradient: a, focal_point: p }, FillStyle::FocalGradient { gradient: b, focal_point: q }) =>
            FillStyle::FocalGradient { gradient: gradient(a, b), focal_point: swf::Fixed8::from_f64(mix(p.to_f64(), q.to_f64(), t)) },
        (FillStyle::Bitmap { id, matrix: a, is_smoothed, is_repeating }, FillStyle::Bitmap { matrix: b, .. }) =>
            FillStyle::Bitmap { id: *id, matrix: matrix(a, b, t), is_smoothed: *is_smoothed, is_repeating: *is_repeating },
        _ => a.clone(),
    }
}

/// The outline between two, edge for edge. A straight edge against a curved one is a curve through
/// its own middle. Only the first says which fill and line an edge has; either can lift the pen
/// where the other does not, which carries on from where it was. Points are mixed, not lengths,
/// so an outline that closes at both ends closes in between.
fn records(start: &[ShapeRecord], end: &[ShapeRecord], t: f64) -> Vec<ShapeRecord> {
    let point = |a: Point<Twips>, b: Point<Twips>| Point::new(twips(a.x, b.x, t), twips(a.y, b.y, t));
    // an edge's middle point and its end, from where the pen is
    let edge = |from: Point<Twips>, r: &ShapeRecord| match r {
        ShapeRecord::CurvedEdge { control_delta: c, anchor_delta: a } => {
            let middle = Point::new(from.x + c.dx, from.y + c.dy);
            (middle, Point::new(middle.x + a.dx, middle.y + a.dy))
        }
        ShapeRecord::StraightEdge { delta: d } => (Point::new(from.x + d.dx / 2, from.y + d.dy / 2), Point::new(from.x + d.dx, from.y + d.dy)),
        ShapeRecord::StyleChange(_) => (from, from),
    };
    let (mut a, mut b) = (Point::new(Twips::ZERO, Twips::ZERO), Point::new(Twips::ZERO, Twips::ZERO));
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(start.len());
    while let Some(s) = start.get(i) {
        let moved = match end.get(j) { Some(ShapeRecord::StyleChange(e)) => { j += 1; e.move_to } _ => None };
        if let ShapeRecord::StyleChange(s) = s {
            i += 1;
            a = s.move_to.unwrap_or(a);
            b = moved.unwrap_or(b);
            let lifted = s.move_to.is_some() || moved.is_some();
            out.push(ShapeRecord::StyleChange(Box::new(StyleChangeData { move_to: lifted.then(|| point(a, b)), ..(**s).clone() })));
            continue;
        }
        if let Some(to) = moved {
            b = to;
            out.push(ShapeRecord::StyleChange(Box::new(StyleChangeData { move_to: Some(point(a, b)), fill_style_0: None, fill_style_1: None, line_style: None, new_styles: None })));
        }
        let Some(e) = end.get(j) else { break };
        if matches!(e, ShapeRecord::StyleChange(_)) { continue }
        (i, j) = (i + 1, j + 1);
        let ((am, az), (bm, bz)) = (edge(a, s), edge(b, e));
        let (from, middle, to) = (point(a, b), point(am, bm), point(az, bz));
        out.push(match (s, e) {
            (ShapeRecord::StraightEdge { .. }, ShapeRecord::StraightEdge { .. }) => ShapeRecord::StraightEdge { delta: PointDelta::new(to.x - from.x, to.y - from.y) },
            _ => ShapeRecord::CurvedEdge { control_delta: PointDelta::new(middle.x - from.x, middle.y - from.y), anchor_delta: PointDelta::new(to.x - middle.x, to.y - middle.y) },
        });
        (a, b) = (az, bz);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use swf::{PlaceObject, RemoveObject, Sprite};

    fn placed(action: Action, depth: u16, ratio: Option<u16>) -> Tag<'static> {
        Tag::PlaceObject(Box::new(PlaceObject { version: 2, action, depth, matrix: None, color_transform: None, ratio, name: None, clip_depth: None, class_name: None, filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None }))
    }
    fn dot(x: f64) -> MorphShape {
        let at = Rectangle { x_min: Twips::from_pixels(x), x_max: Twips::from_pixels(x + 1.0), y_min: Twips::ZERO, y_max: Twips::from_pixels(1.0) };
        MorphShape { shape_bounds: at, edge_bounds: at, fill_styles: vec![], line_styles: vec![], shape: vec![] }
    }
    fn moving(id: u16) -> Tag<'static> { Tag::DefineMorphShape(Box::new(DefineMorphShape { version: 1, id, flags: swf::DefineMorphShapeFlag::empty(), start: dot(0.0), end: dot(100.0) })) }

    #[test]
    fn each_state_shown_is_a_shape_of_its_own() {
        let full = u16::MAX;
        let mut tags = vec![moving(5), moving(7),
            Tag::DefineSprite(Sprite { id: 9, num_frames: 1, tags: vec![
                placed(Action::Place(5), 1, None),
                // (moved and no further along, then further, then as far as it was at first)
                placed(Action::Modify, 1, None), placed(Action::Modify, 1, Some(full)), placed(Action::Modify, 1, Some(0)),
                // (another in its place, as far along as it was; then nothing there, and then no morph)
                placed(Action::Modify, 1, Some(full)), placed(Action::Replace(7), 1, None),
                Tag::RemoveObject(RemoveObject { depth: 1, character_id: None }), placed(Action::Place(3), 1, Some(full)), placed(Action::Modify, 1, Some(8)),
            ] }),
            placed(Action::Place(5), 4, Some(full)), placed(Action::Place(7), 5, Some(0)),
        ];
        hold_still(&mut tags);
        let shapes: Vec<(u16, f64)> = tags.iter().filter_map(|t| if let Tag::DefineMorphShape(m) = t { assert_eq!(m.start, m.end); Some((m.id, m.start.shape_bounds.x_min.to_pixels())) } else { None }).collect();
        // (the first state of each keeps its id; the rest have ones nothing else has)
        assert_eq!(shapes, [(5, 0.0), (10, 100.0), (7, 100.0), (11, 0.0)]);
        let actions = |tags: &[Tag]| tags.iter().filter_map(|t| if let Tag::PlaceObject(p) = t { Some(p.action) } else { None }).collect::<Vec<_>>();
        let Some(Tag::DefineSprite(clip)) = tags.iter().find(|t| matches!(t, Tag::DefineSprite(_))) else { panic!() };
        assert_eq!(actions(&clip.tags), [Action::Place(5), Action::Modify, Action::Replace(10), Action::Replace(5), Action::Replace(10), Action::Replace(7), Action::Place(3), Action::Modify]);
        assert_eq!(actions(&tags), [Action::Place(10), Action::Place(11)]);
    }
}

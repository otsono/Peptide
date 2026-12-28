/// Extracts bitmap images from SWF tags and writes them as PNGs.
///
/// SWF structure for character sprites:
///   DefineSprite (animation) → PlaceObject (shape_id) → DefineShape (bitmap fill) → DefineBitsLossless
///
/// We extract the raw bitmaps and name the PNGs by their symbol name (e.g. mario_i0.png).
/// We also build a shape_id → bitmap_id mapping so callers can resolve
/// DefineSprite PlaceObject references to actual image files.

use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// while recording: each picture file written straight from one of the package's pictures (its
/// path within the project), and that picture's id
static PICTURES: std::sync::Mutex<Option<BTreeMap<String, u16>>> = std::sync::Mutex::new(None);

/// recording which package picture each picture file is, until dropped
pub struct PicturesGuard;
impl Drop for PicturesGuard {
    fn drop(&mut self) { if let Ok(mut s) = PICTURES.lock() { *s = None; } }
}
pub fn record_pictures() -> PicturesGuard {
    if let Ok(mut s) = PICTURES.lock() { *s = Some(BTreeMap::new()); }
    PicturesGuard
}
pub fn take_pictures() -> BTreeMap<String, u16> {
    PICTURES.lock().ok().and_then(|mut s| s.as_mut().map(std::mem::take)).unwrap_or_default()
}
fn picture_from(path: &str, id: u16) {
    if let Ok(mut s) = PICTURES.lock() { if let Some(m) = s.as_mut() { m.insert(path.to_string(), id); } }
}

/// while recording: each picture file drawn from one of the package's shapes (its path within the
/// project), that shape's id, and where in the shape the picture's top-left corner is, in pixels
static SHAPES: std::sync::Mutex<Option<BTreeMap<String, (u16, (f64, f64))>>> = std::sync::Mutex::new(None);

/// recording which package shape each picture file was drawn from, until dropped
pub struct ShapesGuard;
impl Drop for ShapesGuard {
    fn drop(&mut self) { if let Ok(mut s) = SHAPES.lock() { *s = None; } }
}
pub fn record_shapes() -> ShapesGuard {
    if let Ok(mut s) = SHAPES.lock() { *s = Some(BTreeMap::new()); }
    ShapesGuard
}
pub fn take_shapes() -> BTreeMap<String, (u16, (f64, f64))> {
    SHAPES.lock().ok().and_then(|mut s| s.as_mut().map(std::mem::take)).unwrap_or_default()
}
fn shape_from(path: &str, id: u16, origin: (f64, f64)) {
    if let Ok(mut s) = SHAPES.lock() { if let Some(m) = s.as_mut() { m.insert(path.to_string(), (id, origin)); } }
}

#[derive(Debug, Clone)]
pub struct ExtractedImage {
    pub bitmap_id: u16,
    pub symbol_name: String,
    pub width: u32,
    pub height: u32,
    pub png_path: String, // relative path within character output dir
    /// True if this image was rasterized from a vector DefineShape/Morph (usually an
    /// effect), false for a real character bitmap (DefineBits), whose sheared copies keep its
    /// own colours.
    pub is_vector: bool,
    /// whether the source's library links it to a class of its own: a fighter's own drawing is
    /// (`mario_bair0`), the art of its effects is not
    pub linked: bool,
}

/// Maps shape/character IDs to bitmap IDs (DefineShape → bitmap fill ID)
pub type ShapeToBitmapMap = BTreeMap<u16, u16>;

/// one placement on the way to a piece inside an animation: the clip, its frame (0-based), the
/// depth, the placement's own matrix there, and the last depth it masks where it is a mask
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level { pub clip: u16, pub frame: u16, pub depth: u16, pub matrix: [f64; 6], pub clips: Option<u16> }
/// a projectile's clips' frames
type PieceTable = BTreeMap<u16, Vec<ClipFrame>>;

/// a frame of a clip: what it places, back to front, and its masks (each mask's depth to the
/// last depth it masks)
struct ClipFrame { slots: Vec<Slot>, masks: BTreeMap<u16, u16> }

/// what a placement draws: a picture, under its name and through its shape's fill, or a clip to
/// look inside
#[derive(Debug, Clone, PartialEq)]
enum Shows { Picture { name: String, fill: [f64; 6] }, Clip }

/// a placement on a clip's frame: the placed id, where it is drawn (a bitmap shape's fill folded
/// in), the placement as the clip states it, what it draws, and whether it is hidden and no mask
struct Slot { id: u16, mat: ImageLocalMatrix, at: Level, shows: Shows, hidden: bool }

impl Slot {
    /// the piece it draws, where it is a picture
    fn picture(&self) -> Option<ClipPiece> {
        let Shows::Picture { name, fill } = &self.shows else { return None };
        Some(ClipPiece { id: self.id, sym: name.clone(), mat: self.mat, path: vec![self.at], fill: *fill, whole: true })
    }
}

/// a piece a clip draws on a frame: what it places, its picture, where it is drawn in the clip,
/// each placement it goes through from the clip down, its shape's fill, and whether it is the
/// shape as placed (not a picture cut to a mask)
#[derive(Debug, Clone)]
struct ClipPiece { id: u16, sym: String, mat: ImageLocalMatrix, path: Vec<Level>, fill: [f64; 6], whole: bool }

/// a part a projectile's clip draws on a frame: its picture and where it is drawn, each placement
/// it goes through from the clip the projectile shows down (the last places its shape), its
/// shape and the shape's fill (the picture's pixels to the shape's space), whether it is that
/// shape as placed (not a picture cut to a mask), and what it is to the masks: a mask, or drawn
/// through one (the frame's part that is that mask), at the placement of `path` its masking is at
#[derive(Debug, Clone)]
pub struct Part {
    pub sym: String,
    pub mat: ImageLocalMatrix,
    pub path: Vec<Level>,
    pub shape: u16,
    pub fill: [f64; 6],
    pub whole: bool,
    pub mask: Masking,
    pub masked_by: Option<usize>,
    pub level: usize,
}

impl Part {
    /// the placement of its shape, where it is the shape as placed
    pub fn src(&self) -> Option<crate::image_map::Src> {
        let l = self.path.last().filter(|_| self.whole)?;
        Some(crate::image_map::Src { clip: l.clip, frame: l.frame, depth: l.depth, shape: self.shape, matrix: l.matrix, fill: self.fill })
    }
}


/// Local placement matrix for an image within its sub-sprite (in SSF2 local pixel space).
/// tx/ty are in pixels (already divided by 20 from twips).
/// sx/sy are scale magnitudes (always positive).
/// Full 2D affine matrix from SWF PlaceObject.
/// rotation is in degrees, derived from the matrix b/c shear components.
#[derive(Debug, Clone, Copy)]
pub struct ImageLocalMatrix {
    pub tx: f64,
    pub ty: f64,
    pub sx: f64,
    pub sy: f64,
    /// Rotation in degrees (from matrix a/b components). 0 = no rotation.
    pub rotation: f64,
    /// Full affine matrix components for skew detection & pre-rendering
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    /// how opaque the placement draws it (its colour transform's alpha multiplier, multiplied
    /// down through every clip it is placed in): 1 is solid
    pub alpha: f64,
}

impl Default for ImageLocalMatrix {
    fn default() -> Self { Self { tx: 0.0, ty: 0.0, sx: 1.0, sy: 1.0, rotation: 0.0, a: 1.0, b: 0.0, c: 0.0, d: 1.0, alpha: 1.0 } }
}

impl ImageLocalMatrix {
    /// Construct from raw SWF matrix components.
    ///
    /// Scale/rotation decomposition:
    ///   sx = magnitude of x-axis column vector (always positive)
    ///   sy = magnitude of y-axis column vector, NEGATED when det<0 (encodes flip)
    ///   rotation = atan2(b, a) — angle of the x-axis column
    ///
    /// With sy negative (flip), the editor reconstructs:
    ///   x' = sx*cos(rot)*x - sy*sin(rot)*y
    ///   y' = sx*sin(rot)*x + sy*cos(rot)*y
    /// which exactly matches the original a/b/c/d when the flip is encoded in sy.
    pub fn from_abcd(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Self {
        let sx_mag = (a*a + b*b).sqrt();
        let sy_mag = (c*c + d*d).sqrt();
        let det = a * d - b * c;
        // Encode the flip in sy: negative det means an odd number of reflections.
        // Convention: keep sx positive and put the flip sign into sy.
        let sy = if det < 0.0 { -sy_mag } else { sy_mag };
        Self {
            tx, ty,
            sx: sx_mag,
            sy,
            rotation: b.atan2(a).to_degrees(),
            a, b, c, d,
            alpha: 1.0,
        }
    }

    /// Compose two matrices: apply `other` first, then `self`
    /// (i.e. self ∘ other). The SWF matrix maps (x,y) →
    /// (a·x + c·y + tx, b·x + d·y + ty).
    ///
    /// The previous implementation multiplied the wrong off-diagonal
    /// terms, which injected a false shear into every composed
    /// sub-sprite / effect matrix whenever rotation or non-uniform
    /// scale was involved.
    pub fn compose(&self, other: &ImageLocalMatrix) -> Self {
        let a = self.a * other.a + self.c * other.b;
        let b = self.b * other.a + self.d * other.b;
        let c = self.a * other.c + self.c * other.d;
        let d = self.b * other.c + self.d * other.d;
        let tx = self.a * other.tx + self.c * other.ty + self.tx;
        let ty = self.b * other.tx + self.d * other.ty + self.ty;
        Self { alpha: self.alpha * other.alpha, ..Self::from_abcd(a, b, c, d, tx, ty) }
    }

    /// Returns true if this matrix contains a skew (not just scale + rotation + flip).
    /// A pure rotation (with optional flip) has the x-axis and y-axis perpendicular.
    /// When sy < 0 (flip encoded), the y-axis column direction is negated.
    pub fn has_skew(&self) -> bool {
        let rot1 = self.b.atan2(self.a);
        // When sy is negative the y-axis direction is flipped, so compare against
        // the negated column to see if the axes are still perpendicular.
        let rot2 = if self.sy < 0.0 {
            self.c.atan2(-self.d) // negated y-axis
        } else {
            (-self.c).atan2(self.d)
        };
        // Normalize angle difference to (-π, π]
        let mut diff = rot1 - rot2;
        while diff > std::f64::consts::PI  { diff -= 2.0 * std::f64::consts::PI; }
        while diff < -std::f64::consts::PI { diff += 2.0 * std::f64::consts::PI; }
        diff.abs() > 0.02 // ~1 degree tolerance
    }
}

/// A single image layer placed at a specific depth in one frame.
#[derive(Debug, Clone)]
pub struct FrameImageEntry {
    pub depth: u16,
    pub shape_id: u16,
    pub symbol_name: String,
    /// The opacity the SOURCE gives this placement (1.0 when it has none). Flash writes a fade,
    /// a flash or a ghosting trail as an animated alpha on the placement, so a converter that
    /// carries only the matrix turns every one of them into a hard cut.
    pub alpha: f64,
    /// Local placement matrix within the sub-sprite (before root MC transform)
    pub local_matrix: ImageLocalMatrix,
    /// World-space position after applying root MC transform (pixels, SSF2 y-down).
    /// Use these for Fraymakers IMAGE symbol x/y/scaleX/scaleY (after y-flip).
    pub world_tx: f64,
    pub world_ty: f64,
    pub world_sx: f64,
    pub world_sy: f64,
    /// World-space rotation in degrees (local rotation + root MC rotation, if any).
    pub world_rotation: f64,
    /// World-space affine matrix components (local matrix * root transform).
    /// Used to compute pivot-corrected positions.
    pub world_a: f64,
    pub world_b: f64,
    pub world_c: f64,
    pub world_d: f64,
    /// World-space position of the animation's LOCAL ORIGIN (0,0).
    /// In SSF2/Flash, the sub-sprite rotates around its local origin.
    /// This is simply root_xf.apply(0,0) = (root_xf.tx, root_xf.ty).
    /// This is the TRUE rotation center in world space.
    pub anim_origin_x: f64,
    pub anim_origin_y: f64,
    /// What the placement does to the picture's look that an IMAGE keyframe has no field for: its
    /// colour transform, blend mode and filters. A piece with any of them is drawn into a
    /// flattened picture with them applied (`flatten`).
    pub look: Look,
    /// the last depth this placement masks: a mask draws nothing of its own, it cuts what is
    /// placed over it, up to that depth, to its shape (SWF states a mask this way)
    pub clips: Option<u16>,
    /// the depth on the animation's own clip it was placed at (a piece of a clip placed inside the
    /// animation is at that clip's depth): what a mask of the animation's clip covers
    pub at: u16,
    /// every mask it is drawn through, outermost first, each every piece of it, where those masks
    /// are not layers of their own (`flatten`): it shows where each of them lets it
    pub under: Vec<Vec<FrameImageEntry>>,
    /// the placement this is, where it is one placement of the animation's own clip on the frame
    /// it shows (not a frame held over from before, nor a piece of a clip placed inside it)
    pub src: Option<ImageSrc>,
    /// a picture drawn from several pieces: the placements it moves, each with the picture's
    /// pixels to the space of the clip it is in (`flatten`)
    pub parts: Option<Vec<(ImageSrc, [f64; 6])>>,
    /// a piece drawn anew with its skew in (the editor has no skew): the shape it is, and that
    /// shape's world matrix
    pub baked: Option<(u16, [f64; 6])>,
    /// for a piece of a clip the animation places: each placement it goes through below the
    /// animation's own (`src`), outermost first
    pub nest: Vec<Level>,
    /// where the picture came from when it is not one placement of the animation's own clip
    pub drawn: Drawn,
}

impl FrameImageEntry {
    /// the picture where its animation is placed `by` away
    pub(crate) fn shift(&mut self, by: [f64; 2]) {
        self.world_tx += by[0];
        self.world_ty += by[1];
        self.anim_origin_x += by[0];
        self.anim_origin_y += by[1];
        if let Some((_, m)) = &mut self.baked { m[4] += by[0]; m[5] += by[1]; }
        for e in self.under.iter_mut().flatten() { e.shift(by); }
    }
}

/// where a frame's picture came from
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Drawn {
    /// one placement of the animation's own clip, or a piece of a clip placed inside it
    #[default]
    Placed,
    /// a frame the clip places nothing new on, holding what the frame before showed
    Held,
    /// several pieces, or a piece with a look a picture has no field for, drawn into one picture
    Merged,
}

impl FrameImageEntry {
    /// the placement this piece is of: the innermost one it goes through, where a clip the
    /// animation places draws it, or the animation's own
    pub fn placement(&self) -> Option<ImageSrc> {
        if self.drawn == Drawn::Merged { return None }
        let shape = self.shape();
        match self.nest.last() {
            Some(l) => Some(ImageSrc { clip: l.clip, frame: l.frame, depth: l.depth, shape, matrix: l.matrix }),
            None => self.src.filter(|s| s.shape == shape),
        }
    }

    /// the shape of the package this piece is (the one a skew was baked from)
    pub fn shape(&self) -> u16 { self.baked.map(|b| b.0).unwrap_or(self.shape_id) }

    /// where the shape this piece is lands in the world
    pub fn shape_world(&self) -> [f64; 6] {
        self.baked.map(|b| b.1).unwrap_or([self.world_a, self.world_b, self.world_c, self.world_d, self.world_tx, self.world_ty])
    }

    /// where this piece is a mask: how many placements in (0 the animation's own) and the last
    /// depth it masks there
    pub fn masks_at(&self) -> Option<(usize, u16)> {
        if let Some(to) = self.clips { return Some((0, to)) }
        self.nest.iter().position(|l| l.clips.is_some()).map(|i| (i + 1, self.nest[i].clips.unwrap_or(0)))
    }
}

/// one placement of a clip: the clip, its frame (0-based), the depth, what it places and its matrix
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageSrc {
    pub clip: u16,
    pub frame: u16,
    pub depth: u16,
    pub shape: u16,
    pub matrix: [f64; 6],
}

/// A placement's colour transform (RGB multiply then add), blend mode and filters, each only when
/// it changes anything.
#[derive(Debug, Clone, Default)]
pub struct Look {
    pub tint: Option<[f64; 6]>,
    pub blend: Option<swf::BlendMode>,
    pub filters: Vec<swf::Filter>,
}

impl Look {
    pub fn of(p: &crate::swf_timeline::Placed) -> Look {
        let tint = p.tint.as_ref().filter(|t| (0..3).any(|i| (t.mul[i] - 1.0).abs() > 1e-6 || t.add[i].abs() > 1e-6))
            .map(|t| [t.mul[0], t.mul[1], t.mul[2], t.add[0], t.add[1], t.add[2]]);
        let blend = p.blend.filter(|b| !matches!(b, swf::BlendMode::Normal | swf::BlendMode::Layer));
        Look { tint, blend, filters: p.filters.clone() }
    }
    /// nothing an IMAGE keyframe cannot say
    pub fn is_plain(&self) -> bool { self.tint.is_none() && self.blend.is_none() && self.filters.is_empty() }
}

/// Per-animation per-frame image references.
/// Each frame may have multiple entries (one per depth/layer).
/// Entries within a frame are ordered by depth (ascending = back-to-front).
#[derive(Debug, Clone)]
pub struct AnimFrameImages {
    /// frame_index → ordered list of (depth, shape_id, symbol_name)
    pub frames: BTreeMap<u16, Vec<FrameImageEntry>>,
    pub total_frames: u16,
    /// Number of distinct depth slots used across all frames (= number of IMAGE layers to create)
    pub max_depth_slots: usize,
    /// the colour transform (RGB multiply, then add) every piece of a frame is placed under, taken
    /// off the pieces so the fighter's own pictures keep the costume's colours, and put on the
    /// whole fighter as that frame shows (`flatten`)
    pub tints: BTreeMap<u16, [f64; 6]>,
    /// what each image layer is to the masks of the animation (empty: none is a mask or masked)
    pub masking: Vec<Masking>,
}

/// what an image layer is to the masks of its animation, where they stay layers of their own (a
/// project kept in SSF2: the package masks as it draws, `flatten`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Masking {
    #[default]
    None,
    /// draws nothing of its own: it cuts the layers it masks to its shape
    Mask,
    /// drawn through the nearest mask layer under it
    Masked,
}

/// Result of image extraction
pub struct ImageExtractionResult {
    /// bitmap_id → ExtractedImage (the raw PNG files)
    pub images: BTreeMap<u16, ExtractedImage>,
    /// shape_id → bitmap_id (for resolving PlaceObject refs)
    pub shape_to_bitmap: ShapeToBitmapMap,
    /// shape_id → (pivot_x, pivot_y) in bitmap pixel space.
    /// This is where the shape's local (0,0) origin lands in the bitmap,
    /// computed as (-fill_tx / (fill_a/20), -fill_ty / (fill_d/20)).
    /// Only populated for shapes with a non-trivial fill offset.
    pub shape_pivot: BTreeMap<u16, (f64, f64)>,
    /// shape_id → the bitmap fill's linear part `[a, b, c, d]` (picture pixels to shape units,
    /// SWF layout). SSF2 references a high-res bitmap through a DefineShape whose fill matrix
    /// scales it (often WAY down, e.g. a shared magic-particle bitmap displayed at 0.08x), flips
    /// it, or TURNS it: a spinning item is a run of shapes each filling the same picture at its
    /// own angle. The PNG is extracted at native resolution, so this MUST compose into the IMAGE
    /// symbol's transform. Absent → identity (vector shapes, or bitmaps placed 1:1).
    pub shape_fill_scale: BTreeMap<u16, FillLinear>,
    /// fm_anim_name → per-frame image references
    pub anim_images: BTreeMap<String, AnimFrameImages>,
    /// the project's folder, that the pictures' paths start from
    pub char_dir: std::path::PathBuf,
    /// fm_anim_name → the clips it places that keep a clock of their own, left out of its frames
    pub own_clocks: BTreeMap<String, Vec<OwnClock>>,
}

/// A clip an animation places that keeps a clock of its own (`nest::Clips::own_clocks`): its
/// depth, and its placement on each of the animation's frames.
#[derive(Debug, Clone)]
pub struct OwnClock {
    pub depth: u16,
    pub track: Vec<crate::swf_timeline::Placed>,
}

/// Extract all bitmap images from the SWF, build mappings, and save as PNGs.
pub fn extract_images(
    swf_data: &[u8],
    output_dir: &Path,
    char_name: &str,
    ssf2_to_fm: &BTreeMap<String, String>,
) -> Result<ImageExtractionResult> {
    let swf_buf = swf::decompress_swf(swf_data)
        .context("Failed to decompress SWF")?;
    let swf = crate::morph::read(&swf_buf)
        .context("Failed to parse SWF tags")?;
    let xform_map = crate::sprite_parser::extract_xframe_transforms_from_swf(
        &swf, char_name, ssf2_to_fm,
    ).unwrap_or_default();
    extract_images_from_swf(&swf, output_dir, char_name, ssf2_to_fm, &xform_map)
}

/// `extract_images` against an already-parsed SWF and a precomputed
/// xform_map. Used by main.rs::process_character so the SWF and the
/// xform_map are computed exactly once per character.
pub fn extract_images_from_swf(
    swf: &swf::Swf<'_>,
    output_dir: &Path,
    char_name: &str,
    ssf2_to_fm: &BTreeMap<String, String>,
    xform_map: &BTreeMap<String, crate::sprite_parser::XframeTransform>,
) -> Result<ImageExtractionResult> {
    extract_images_from_swf_only(swf, output_dir, char_name, ssf2_to_fm, xform_map, None, &[])
}

/// As above, leaving the children placed under the names in `skip` out of every animation's
/// art: a child the fighter's code addresses is drawn as a part of its own.
pub fn extract_images_from_swf_skipping(
    swf: &swf::Swf<'_>,
    output_dir: &Path,
    char_name: &str,
    ssf2_to_fm: &BTreeMap<String, String>,
    xform_map: &BTreeMap<String, crate::sprite_parser::XframeTransform>,
    skip: &[String],
) -> Result<ImageExtractionResult> {
    extract_images_from_swf_only(swf, output_dir, char_name, ssf2_to_fm, xform_map, None, skip)
}

/// Every character id a clip reaches: itself, the clips and shapes it places, and the pictures
/// those shapes paint with. What a stage's projectile needs extracted, and nothing else in the
/// package (its backdrop plates are not that projectile's pictures).
pub fn ids_under_sprites(swf: &swf::Swf<'_>, roots: &[u16]) -> BTreeSet<u16> {
    let mut sprites: BTreeMap<u16, &swf::Sprite> = BTreeMap::new();
    let mut shape_fills: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    for tag in &swf.tags {
        match tag {
            swf::Tag::DefineSprite(s) => { sprites.insert(s.id, s); }
            swf::Tag::DefineShape(sh) => {
                let mut ids = Vec::new();
                let mut note = |fs: &[swf::FillStyle]| for f in fs {
                    if let swf::FillStyle::Bitmap { id, .. } = f { if *id != 65535 { ids.push(*id); } }
                };
                note(&sh.styles.fill_styles);
                for r in &sh.shape {
                    if let swf::ShapeRecord::StyleChange(sc) = r {
                        if let Some(ns) = &sc.new_styles { note(&ns.fill_styles); }
                    }
                }
                shape_fills.insert(sh.id, ids);
            }
            _ => {}
        }
    }
    let mut seen: BTreeSet<u16> = BTreeSet::new();
    let mut todo: Vec<u16> = roots.to_vec();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) { continue }
        if let Some(fills) = shape_fills.get(&id) { todo.extend(fills.iter().copied()); }
        if let Some(sp) = sprites.get(&id) {
            for t in &sp.tags {
                if let swf::Tag::PlaceObject(po) = t {
                    if let swf::PlaceObjectAction::Place(c) | swf::PlaceObjectAction::Replace(c) = po.action { todo.push(c); }
                }
            }
        }
    }
    seen
}

/// `extract_images_from_swf`, extracting only the character ids in `only` when one is given.
pub fn extract_images_from_swf_only(
    swf: &swf::Swf<'_>,
    output_dir: &Path,
    char_name: &str,
    ssf2_to_fm: &BTreeMap<String, String>,
    xform_map: &BTreeMap<String, crate::sprite_parser::XframeTransform>,
    only: Option<&BTreeSet<u16>>,
    skip: &[String],
) -> Result<ImageExtractionResult> {
    let wanted = |id: u16| only.is_none_or(|o| o.contains(&id));
    // Sprite PNGs are queued and encoded across all cores at the end (see PngBatch) rather
    // than one at a time inline, which is where a third of a conversion's CPU used to go.
    let mut pngs = PngBatch::default();

    // Build symbol table: char_id → class_name
    let mut symbols: BTreeMap<u16, String> = BTreeMap::new();
    for tag in &swf.tags {
        if let swf::Tag::SymbolClass(links) = tag {
            for link in links {
                let name = String::from_utf8_lossy(link.class_name.as_bytes()).to_string();
                symbols.insert(link.id, name);
            }
        }
    }

    // 1. Build shape_id → bitmap_id map from DefineShape tags.
    //    Also compute shape_pivot: where shape (0,0) lands in bitmap pixel space.
    //    pivot_x = -fill_tx / (fill_a / 20),  pivot_y = -fill_ty / (fill_d / 20)
    let mut shape_to_bitmap: ShapeToBitmapMap = BTreeMap::new();
    let mut shape_pivot: BTreeMap<u16, (f64, f64)> = BTreeMap::new();
    let mut shape_fill_scale: BTreeMap<u16, FillLinear> = BTreeMap::new();
    for tag in &swf.tags {
        if let swf::Tag::DefineShape(shape) = tag {
            // Look for bitmap fill in fill styles.
            // Skip id=65535 (SWF null/clipping bitmap) — take the first real bitmap.
            for fill in &shape.styles.fill_styles {
                if let swf::FillStyle::Bitmap { id, matrix, .. } = fill {
                    if *id != 65535 {
                        // fill matrix: a/d are in twips-per-20-pixels, tx/ty in twips/20.
                        // scale_x = a/20 (pixels per shape-unit); pivot_x = -tx / scale_x
                        let l = [matrix.a.to_f64() / 20.0, matrix.b.to_f64() / 20.0,
                                 matrix.c.to_f64() / 20.0, matrix.d.to_f64() / 20.0];
                        // a fill that shears its picture (its two axes are not square to each
                        // other) cannot be a placed picture: a placement only scales and turns.
                        // the shape is left unmapped, so it is drawn as it stands further down
                        let (ax, ay) = ((l[0] * l[0] + l[1] * l[1]).sqrt(), (l[2] * l[2] + l[3] * l[3]).sqrt());
                        if ax > 1e-6 && ay > 1e-6 && ((l[0] * l[2] + l[1] * l[3]) / (ax * ay)).abs() > 0.02 { break; }
                        shape_to_bitmap.insert(shape.id, *id);
                        let ftx = matrix.tx.get() as f64 / 20.0;
                        let fty = matrix.ty.get() as f64 / 20.0;
                        let det = l[0] * l[3] - l[1] * l[2];
                        if det.abs() > 1e-6 {
                            // Store the fill so the IMAGE placement can fold it in (the PNG is at
                            // native res; this is how SSF2 scales, flips and turns it).
                            shape_fill_scale.insert(shape.id, l);
                            // the pivot is the shape's origin in the picture's own pixels, the
                            // fill's offset carried back through its linear part: L⁻¹·t
                            let px = (l[3] * ftx - l[2] * fty) / det;
                            let py = (-l[1] * ftx + l[0] * fty) / det;
                            if px.abs() > 0.5 || py.abs() > 0.5 {
                                shape_pivot.insert(shape.id, (px, py));
                            }
                        }
                        break;
                    }
                }
            }
        }
    }
    log::info!("Shape→bitmap mappings: {} ({} with non-zero pivot)", shape_to_bitmap.len(), shape_pivot.len());

    // 2. Extract all bitmaps to PNGs
    let sprites_dir = output_dir.join("library/sprites");
    fs::create_dir_all(&sprites_dir)?;

    let mut images: BTreeMap<u16, ExtractedImage> = BTreeMap::new();
    let tables = jpeg_tables(swf);

    for tag in &swf.tags {
        match tag {
            swf::Tag::DefineBitsLossless(bmp) => {
                let id = bmp.id;
                if !wanted(id) { continue; }
                let w = bmp.width as u32;
                let h = bmp.height as u32;

                // Find the symbol name: prefer the shape's symbol that references this bitmap
                let linked_as = find_symbol_for_bitmap(id, &symbols, &shape_to_bitmap).or_else(|| symbols.get(&id).cloned());
                let linked = linked_as.is_some();
                let sym = linked_as.unwrap_or_else(|| format!("bitmap_{}", id));

                match decode_lossless(bmp) {
                    Ok(rgba_data) => {
                        let filename = format!("{}.png", sanitize_name(&sym));
                        let png_path = sprites_dir.join(&filename);
                        pngs.push(png_path.clone(), w, h, rgba_data)?;

                        picture_from(&format!("library/sprites/{}", filename), id);
                        images.insert(id, ExtractedImage {
                            bitmap_id: id,
                            symbol_name: sym,
                            width: w,
                            height: h,
                            png_path: format!("library/sprites/{}", filename),
                            is_vector: false,
                            linked,
                        });
                    }
                    Err(e) => {
                        log::debug!("Failed to decode lossless bitmap {}: {}", id, e);
                    }
                }
            }
            t @ (swf::Tag::DefineBitsJpeg3(_) | swf::Tag::DefineBitsJpeg2 { .. } | swf::Tag::DefineBits { .. }) => {
                let Some(id) = jpeg_id(t) else { continue };
                if !wanted(id) { continue; }
                let linked_as = find_symbol_for_bitmap(id, &symbols, &shape_to_bitmap).or_else(|| symbols.get(&id).cloned());
                let linked = linked_as.is_some();
                let sym = linked_as.unwrap_or_else(|| format!("jpeg_{}", id));

                match decode_jpeg_tag(t, tables) {
                    Ok((w, h, rgba_data)) => {
                        let filename = format!("{}.png", sanitize_name(&sym));
                        let png_path = sprites_dir.join(&filename);
                        pngs.push(png_path.clone(), w, h, rgba_data)?;

                        picture_from(&format!("library/sprites/{}", filename), id);
                        images.insert(id, ExtractedImage {
                            bitmap_id: id,
                            symbol_name: sym,
                            width: w,
                            height: h,
                            png_path: format!("library/sprites/{}", filename),
                            is_vector: false,
                            linked,
                        });
                    }
                    Err(e) => {
                        log::debug!("Failed to decode JPEG bitmap {}: {}", id, e);
                    }
                }
            }
            _ => {}
        }
    }

    // 2b. Rasterize VECTOR shapes (DefineShape with no bitmap fill, and
    //     DefineMorphShape) to PNGs so vector-drawn SSF2 VFX — dust swirls,
    //     sparks, trails, morphing waves — actually render in Fraymakers
    //     (which only displays bitmaps). They masquerade as bitmaps: keyed by
    //     the shape's own character id in `images` + `shape_to_bitmap`, with
    //     `shape_pivot` set so the existing placement math positions them.
    //
    //     A morph is one shape for each state it is shown in (`morph::read`).

    // A shape's bitmap fills are not all in its top-level fill table: a `StyleChange` can carry a
    // whole new one, and the scan above only reads the first. A shape filled that way reached the
    // VECTOR rasteriser, which has no bitmap fill and drew it as a flat silhouette -- which is what
    // donkeykong's, fox's and marth's menu portraits were. The stage art path already paints every
    // fill in every table through its own matrix, so that is what paints these.
    let fill_bitmaps: BTreeMap<u16, (u32, u32, Vec<u8>)> = {
        let mut m = BTreeMap::new();
        for tag in &swf.tags {
            match tag {
                swf::Tag::DefineBitsLossless(b) => {
                    if let Ok(rgba) = decode_lossless(b) { m.insert(b.id, (b.width as u32, b.height as u32, rgba)); }
                }
                t => if let Some(id) = jpeg_id(t) {
                    if let Ok(p) = decode_jpeg_tag(t, tables) { m.insert(id, p); }
                }
            }
        }
        m
    };
    let has_bitmap_fill = |shape: &swf::Shape| -> bool {
        let any = |fs: &[swf::FillStyle]| fs.iter().any(|f|
            matches!(f, swf::FillStyle::Bitmap { id, .. } if *id != 65535 && fill_bitmaps.contains_key(id)));
        any(&shape.styles.fill_styles) || shape.shape.iter().any(|r| match r {
            swf::ShapeRecord::StyleChange(sc) => sc.new_styles.as_ref().is_some_and(|ns| any(&ns.fill_styles)),
            _ => false,
        })
    };
    let mut vec_count = 0usize;
    // a shape drawn to the same pixels from the same corner as one before it shows that one's
    // picture (not while each picture is being matched to the shape it was drawn from)
    let share = SHAPES.lock().map(|s| s.is_none()).unwrap_or(true);
    // each picture drawn so far, under its size, its corner and a hash of its pixels
    let mut drawn_as: std::collections::HashMap<(u32, u32, (u64, u64), u64), Vec<(Vec<u8>, String)>> = std::collections::HashMap::new();
    for tag in &swf.tags {
        // a vector shape or a morph with no picture yet
        let (shape, morph) = match tag {
            swf::Tag::DefineShape(shape) => (std::borrow::Cow::Borrowed(&**shape), false),
            swf::Tag::DefineMorphShape(m) => (std::borrow::Cow::Owned(crate::morph::shape(m, 0)), true),
            _ => continue,
        };
        let id = shape.id;
        if shape_to_bitmap.contains_key(&id) || !wanted(id) { continue }
        let painted = has_bitmap_fill(&shape).then(|| {
            let b = &shape.shape_bounds;
            let (w, h) = (((b.x_max.to_pixels() - b.x_min.to_pixels()).ceil()).max(1.0),
                          ((b.y_max.to_pixels() - b.y_min.to_pixels()).ceil()).max(1.0));
            (w <= 4096.0 && h <= 4096.0)
                .then(|| crate::stage_parser::bitmap_fill_layers(&shape, &fill_bitmaps, w as u32, h as u32))
                .flatten()
                .map(|img| crate::vector_raster::Raster {
                    width: img.width(), height: img.height(), rgba: img.into_raw(),
                    origin_px: (b.x_min.to_pixels(), b.y_min.to_pixels()),
                })
        }).flatten();
        let Some(r) = painted.or_else(|| crate::vector_raster::rasterize_shape(
            &shape.shape_bounds, &shape.styles.fill_styles, &shape.styles.line_styles, &shape.shape)) else { continue };
        let hash = r.rgba.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
        let same = drawn_as.entry((r.width, r.height, (r.origin_px.0.to_bits(), r.origin_px.1.to_bits()), hash)).or_default();
        let before = same.iter().find(|d| share && d.0 == r.rgba).map(|d| d.1.clone());
        let sym = before.clone().unwrap_or_else(|| format!("{}_vec_{}", char_name, id));
        let filename = format!("{}.png", sanitize_name(&sym));
        if before.is_none() {
            pngs.push(sprites_dir.join(&filename), r.width, r.height, r.rgba.clone())?;
            if share { same.push((r.rgba, sym.clone())) }
        }
        images.insert(id, ExtractedImage {
            bitmap_id: id, symbol_name: sym, width: r.width, height: r.height,
            png_path: format!("library/sprites/{}", filename),
            is_vector: true, linked: symbols.contains_key(&id),
        });
        shape_to_bitmap.insert(id, id);
        shape_pivot.insert(id, r.origin_px);
        if !morph { shape_from(&format!("library/sprites/{}", filename), id, r.origin_px); }
        vec_count += 1;
    }
    log::info!("Rasterized {} vector shapes/morphs to PNGs", vec_count);

    log::info!("Extracted {} images to {}", images.len(), sprites_dir.display());

    // 3. xform_map is supplied by the caller so it's computed exactly
    //    once per character (was previously re-extracted here AND inside
    //    parse_sprite_boxes — three SWF parses across the two call sites).
    //
    // 4. Build per-animation per-frame image references from DefineSprite tags
    let (mut anim_images, own_clocks) = build_anim_frame_images(swf, char_name, ssf2_to_fm, &symbols, &shape_to_bitmap, xform_map, &images, skip);
    // Apply same fallbacks as sprite_parser for animations with no image data
    apply_image_fallbacks(&mut anim_images);
    log::info!("Animation image mappings: {} animations (after fallbacks)", anim_images.len());

    // Every queued sprite must be on disk BEFORE the shear pre-render: that pass re-opens
    // the sprites it bakes from, so anything still sitting in the batch would be invisible
    // to it and its baked output would silently go missing.
    pngs.flush()?;

    // 5. Pre-render frames whose world matrix contains shear — the editor
    //    keyframes can't express shear, so the shear is baked into a new
    //    bitmap and the frame becomes a plain translation.
    let clips: BTreeSet<u16> = swf.tags.iter().filter_map(|t| if let swf::Tag::DefineSprite(s) = t { Some(s.id) } else { None }).collect();
    let skew_count = prerender_skewed_frames(
        &mut anim_images, &mut images,
        &crate::flatten::Art { shape_to_bitmap: &shape_to_bitmap, shape_pivot: &shape_pivot, shape_fill_scale: &shape_fill_scale, clips: &clips },
        &sprites_dir, char_name,
    );
    if skew_count > 0 {
        log::info!("Pre-rendered {} sheared frame placement(s) as baked bitmaps", skew_count);
    }

    // 6. Flatten each frame's display list: pieces that move as tweens keep their own layers,
    //    every run of the rest is drawn into one picture (`flatten`).
    let char_dir = sprites_dir.parent().and_then(|p| p.parent()).unwrap_or(&sprites_dir).to_path_buf();
    let flat = crate::flatten::flatten(&mut anim_images, &mut images,
        &crate::flatten::Art { shape_to_bitmap: &shape_to_bitmap, shape_pivot: &shape_pivot, shape_fill_scale: &shape_fill_scale, clips: &clips },
        &char_dir, char_name)?;
    if flat > 0 {
        log::info!("Flattened {} run(s) of pieces into pictures", flat);
    }

    Ok(ImageExtractionResult {
        images,
        shape_to_bitmap,
        shape_pivot,
        shape_fill_scale,
        anim_images,
        own_clocks,
        char_dir,
    })
}

/// Pre-render frames whose WORLD placement matrix contains shear.
///
/// the editor's IMAGE keyframe expresses translation, rotation and
/// scaleX/scaleY but NOT shear. When a SWF places a sprite with a sheared
/// matrix, decomposing it to scale+rotation is lossy — the sprite appears to
/// shrink/balloon instead of stretching. For those frames we bake the full
/// linear part of the world matrix into a fresh bitmap and rewrite the entry
/// as a plain translation, which the editor can reproduce exactly.
///
/// Non-sheared frames (pure rotation + scale, with or without flip) are left
/// untouched — only genuine shear is baked.
pub(crate) fn prerender_skewed_frames(
    anim_images: &mut BTreeMap<String, AnimFrameImages>,
    images: &mut BTreeMap<u16, ExtractedImage>,
    art: &crate::flatten::Art,
    sprites_dir: &std::path::Path,
    char_name: &str,
) -> usize {
    use image::RgbaImage;
    let (shape_to_bitmap, shape_pivot, shape_fill_scale) = (art.shape_to_bitmap, art.shape_pivot, art.shape_fill_scale);

    // Collect (anim, frame, entry_idx) for entries whose world matrix shears.
    let mut work: Vec<(String, u16, usize)> = Vec::new();
    for (anim_name, anim_data) in anim_images.iter() {
        for (frame, entries) in &anim_data.frames {
            for (idx, e) in entries.iter().enumerate() {
                // (a shape that wraps a bitmap fill is placed in the shape's space: its
                // picture is baked through the fill, `compose_fill`, so it lands where the
                // shape draws it)
                let [a, b, c, d, tx, ty] = picture_matrix(e, shape_to_bitmap, shape_pivot, shape_fill_scale);
                if ImageLocalMatrix::from_abcd(a, b, c, d, tx, ty).has_skew() {
                    work.push((anim_name.clone(), *frame, idx));
                }
            }
        }
    }
    if work.is_empty() { return 0; }

    // Synthetic bitmap ids for the baked PNGs: the ids nothing of the source's has, the ones
    // above every real id first.
    let mut free_ids = crate::flatten::free_ids(anim_images, images, art);
    // exact world linear part + source id → (id, sym, w, h, min_x, min_y)
    let mut cache: BTreeMap<String, (u16, String, u32, u32, f64, f64)> = BTreeMap::new();
    let mut count = 0usize;

    for (anim_name, frame, entry_idx) in &work {
        // Snapshot the fields we need (immutable borrow ends here).
        let (wa, wb, wc, wd, wtx, wty, shape_id, symbol_name) = {
            let e = &anim_images[anim_name].frames[frame][*entry_idx];
            let [a, b, c, d, tx, ty] = picture_matrix(e, shape_to_bitmap, shape_pivot, shape_fill_scale);
            (a, b, c, d, tx, ty, e.shape_id, e.symbol_name.clone())
        };

        // Resolve the source bitmap: shape_id → bitmap, else by symbol name.
        let bitmap_id = shape_to_bitmap.get(&shape_id).copied().unwrap_or(shape_id);
        let src_img = match images.get(&bitmap_id)
            .or_else(|| images.values().find(|img| img.symbol_name == symbol_name))
        {
            Some(img) => img.clone(),
            None => {
                log::debug!("prerender_skewed: no source image for sym='{}' shape={}", symbol_name, shape_id);
                continue;
            }
        };

        // Bake once per distinct (linear part, source bitmap). The key uses the
        // exact f64 bit patterns of the linear matrix: only frames whose matrix
        // is bit-for-bit identical share a baked bitmap, so two animations with
        // merely near-identical matrices can never collide and reuse each
        // other's bake. Truly identical placements still dedup, so this does
        // not bloat the output.
        let cache_key = format!("{:016x}_{:016x}_{:016x}_{:016x}_{}",
            wa.to_bits(), wb.to_bits(), wc.to_bits(), wd.to_bits(), src_img.bitmap_id);
        let (new_id, new_sym, _nw, _nh, min_x, min_y) = if let Some(c) = cache.get(&cache_key) {
            c.clone()
        } else {
            // png_path is "library/sprites/X.png" — resolve from the char output dir.
            let char_output_dir = sprites_dir.parent().and_then(|p| p.parent()).unwrap_or(sprites_dir);
            let src = match image::open(char_output_dir.join(&src_img.png_path)) {
                Ok(img) => img.to_rgba8(),
                Err(e) => {
                    log::debug!("prerender_skewed: failed to open '{}': {}", src_img.png_path, e);
                    continue;
                }
            };
            let (sw, sh) = (src.width() as f64, src.height() as f64);

            // Bounding box of the source rectangle under the linear map A_w.
            let corners = [(0.0, 0.0), (sw, 0.0), (0.0, sh), (sw, sh)];
            let tx: Vec<(f64, f64)> = corners.iter()
                .map(|(x, y)| (wa * x + wc * y, wb * x + wd * y))
                .collect();
            let min_x = tx.iter().map(|p| p.0).fold(f64::MAX, f64::min);
            let min_y = tx.iter().map(|p| p.1).fold(f64::MAX, f64::min);
            let max_x = tx.iter().map(|p| p.0).fold(f64::MIN, f64::max);
            let max_y = tx.iter().map(|p| p.1).fold(f64::MIN, f64::max);
            let dst_w = (max_x - min_x).ceil().max(1.0) as u32;
            let dst_h = (max_y - min_y).ceil().max(1.0) as u32;
            if dst_w > 4096 || dst_h > 4096 { continue; }

            // Inverse of [[wa, wc], [wb, wd]] for backward sampling.
            // Near-singular world matrix → no inverse, can't bake. Warn so
            // the user knows a sheared frame fell back to the (visually
            // wrong) scale+rotation path instead of being baked.
            let det = wa * wd - wb * wc;
            if det.abs() < 1e-9 {
                log::warn!(
                    "prerender_skewed_frames: skipping anim='{}' frame={} \
                     entry={} — world matrix is near-singular (det={:.3e}); \
                     the placement will use the scale+rotation fallback",
                    anim_name, frame, entry_idx, det
                );
                continue;
            }
            let (inv_a, inv_c) = ( wd / det, -wc / det);
            let (inv_b, inv_d) = (-wb / det,  wa / det);

            let mut dst = RgbaImage::new(dst_w, dst_h);
            let swi = src.width() as i64;
            let shi = src.height() as i64;

            // Sample the source with premultiplied alpha; out-of-bounds reads
            // return transparent black so sheared edges fade out cleanly.
            let sample = |xi: i64, yi: i64| -> [f64; 4] {
                if xi >= 0 && xi < swi && yi >= 0 && yi < shi {
                    let p = src.get_pixel(xi as u32, yi as u32).0;
                    let a = p[3] as f64 / 255.0;
                    [p[0] as f64 * a, p[1] as f64 * a, p[2] as f64 * a, p[3] as f64]
                } else {
                    [0.0; 4]
                }
            };
            // Catmull-Rom cubic weights for a fractional offset in [0,1).
            let cubic = |t: f64| -> [f64; 4] {
                let t2 = t * t;
                let t3 = t2 * t;
                [
                    -0.5 * t3 + t2 - 0.5 * t,
                     1.5 * t3 - 2.5 * t2 + 1.0,
                    -1.5 * t3 + 2.0 * t2 + 0.5 * t,
                     0.5 * t3 - 0.5 * t2,
                ]
            };
            // Bicubic (Catmull-Rom) sample of the source at a continuous point.
            // This interpolating kernel stays much sharper than bilinear and
            // its mild negative lobes preserve contrast, so the sprites' thin
            // dark outlines keep their definition instead of being averaged
            // toward the lighter interior.
            let bicubic = |sx: f64, sy: f64| -> [f64; 4] {
                let xf = sx.floor();
                let yf = sy.floor();
                let wx = cubic(sx - xf);
                let wy = cubic(sy - yf);
                let (x0, y0) = (xf as i64 - 1, yf as i64 - 1);
                let mut acc = [0.0f64; 4];
                // Anti-ringing: track the per-channel min/max of the 16 source taps and clamp
                // the result into that range. Catmull-Rom's negative lobes overshoot at
                // light/dark edges, producing pixels lighter than any nearby source pixel.
                let mut mn = [f64::MAX; 4];
                let mut mx = [f64::MIN; 4];
                for (j, &wyj) in wy.iter().enumerate() {
                    for (i, &wxi) in wx.iter().enumerate() {
                        let w = wxi * wyj;
                        let c = sample(x0 + i as i64, y0 + j as i64);
                        for k in 0..4 { acc[k] += c[k] * w; mn[k] = mn[k].min(c[k]); mx[k] = mx[k].max(c[k]); }
                    }
                }
                for k in 0..4 { acc[k] = acc[k].clamp(mn[k], mx[k]); }
                acc
            };
            // Bicubic-resample every destination pixel into a premultiplied
            // float buffer. One interpolating tap per pixel — no supersampling,
            // which would blur thin dark outlines back toward their lighter
            // neighbours. Pixel (i,j) is centred on integer coord (i,j),
            // matching the previous sampler's convention (no positional shift).
            let npx = (dst_w as usize) * (dst_h as usize);
            let mut buf: Vec<[f64; 4]> = Vec::with_capacity(npx);
            for dy in 0..dst_h {
                for dx in 0..dst_w {
                    let fx = dx as f64 + min_x;
                    let fy = dy as f64 + min_y;
                    let sx = inv_a * fx + inv_c * fy;
                    let sy = inv_b * fx + inv_d * fy;
                    // (its alpha for pixel art, whose colours are picked from the source below; both for a vector)
                    buf.push(bicubic(sx, sy));
                }
            }

            // Unsharp mask: lifts edge contrast for a crisper picture. Its overshoot is bounded by the
            // anti-ringing clamp on the bicubic taps.
            const UNSHARP_AMOUNT: f64 = 0.45;
            let gauss: Vec<f64> = {
                let sigma = 0.9_f64;
                let radius = (sigma * 3.0).ceil() as i64;
                let mut k: Vec<f64> = (-radius..=radius)
                    .map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp())
                    .collect();
                let sum: f64 = k.iter().sum();
                for w in &mut k { *w /= sum; }
                k
            };
            let gradius = (gauss.len() / 2) as i64;
            let w = dst_w as i64;
            let h = dst_h as i64;
            let idx = |x: i64, y: i64| (y * w + x) as usize;
            // Separable Gaussian, zero-padded (premultiplied → transparent
            // outside): horizontal pass into `tmp`, then vertical into `blurred`.
            let mut tmp = vec![[0.0f64; 4]; npx];
            for y in 0..h {
                for x in 0..w {
                    let mut acc = [0.0f64; 4];
                    for (t, &gw) in gauss.iter().enumerate() {
                        let sx = x + t as i64 - gradius;
                        if sx < 0 || sx >= w { continue; }
                        let c = buf[idx(sx, y)];
                        for k in 0..4 { acc[k] += c[k] * gw; }
                    }
                    tmp[idx(x, y)] = acc;
                }
            }
            let mut blurred = vec![[0.0f64; 4]; npx];
            for y in 0..h {
                for x in 0..w {
                    let mut acc = [0.0f64; 4];
                    for (t, &gw) in gauss.iter().enumerate() {
                        let sy = y + t as i64 - gradius;
                        if sy < 0 || sy >= h { continue; }
                        let c = tmp[idx(x, sy)];
                        for k in 0..4 { acc[k] += c[k] * gw; }
                    }
                    blurred[idx(x, y)] = acc;
                }
            }

            // Finalize: apply the unsharp mask, then un-premultiply. Clamp
            // alpha to [0,255] and premultiplied colour to [0,alpha] so the
            // sharpen overshoot can't manufacture a bright or dark fringe.
            for y in 0..h {
                for x in 0..w {
                    let p = idx(x, y);
                    let mut out = [0.0f64; 4];
                    for k in 0..4 {
                        out[k] = buf[p][k] + UNSHARP_AMOUNT * (buf[p][k] - blurred[p][k]);
                    }
                    let alpha = out[3].clamp(0.0, 255.0);
                    if alpha > 0.5 {
                        // pixel art keeps colours it has: a costume swaps those and no others, and two
                        // of them blended come nearest to one that stands for something else
                        let (fx, fy) = (x as f64 + min_x, y as f64 + min_y);
                        let (sx, sy) = (inv_a * fx + inv_c * fy, inv_b * fx + inv_d * fy);
                        let near = if src_img.is_vector { None } else {
                            let (cx, cy) = (sx.round() as i64, sy.round() as i64);
                            (-2..=2i64).flat_map(|j| (-2..=2i64).map(move |i| (cx + i, cy + j)))
                                .filter(|&(i, j)| i >= 0 && i < swi && j >= 0 && j < shi && src.get_pixel(i as u32, j as u32).0[3] > 0)
                                .min_by(|a, b| { let d = |p: &(i64, i64)| (p.0 as f64 - sx).powi(2) + (p.1 as f64 - sy).powi(2); d(a).total_cmp(&d(b)) })
                                .map(|(i, j)| src.get_pixel(i as u32, j as u32).0)
                        };
                        // (and its hard edge: the game reads a colour less exactly the more it is seen through)
                        if let Some(c) = near {
                            let a = if c[3] < 255 { alpha.round() as u8 } else if alpha >= 128.0 { 255 } else { 0 };
                            if a > 0 { dst.put_pixel(x as u32, y as u32, image::Rgba([c[0], c[1], c[2], a])); }
                            continue
                        }
                        let inv = 255.0 / alpha; // un-premultiply
                        dst.put_pixel(x as u32, y as u32, image::Rgba([
                            (out[0].clamp(0.0, alpha) * inv).round().clamp(0.0, 255.0) as u8,
                            (out[1].clamp(0.0, alpha) * inv).round().clamp(0.0, 255.0) as u8,
                            (out[2].clamp(0.0, alpha) * inv).round().clamp(0.0, 255.0) as u8,
                            alpha.round() as u8,
                        ]));
                    }
                }
            }

            // Out of ids: stop baking, the later sheared placements fall back to the
            // scale+rotation path.
            let Some(new_id) = free_ids.next() else {
                log::warn!(
                    "prerender_skewed_frames: no picture id left; subsequent sheared placements \
                     will fall back to the faithful scale+rotation path"
                );
                break;
            };
            let new_sym = format!("skew_{}_{}", char_name, new_id);
            let filename = format!("{}.png", sanitize_name(&new_sym));
            if let Err(e) = dst.save(sprites_dir.join(&filename)) {
                log::warn!("Failed to save pre-rendered skew bitmap: {}", e);
                continue;
            }
            images.insert(new_id, ExtractedImage {
                bitmap_id: new_id,
                symbol_name: new_sym.clone(),
                width: dst_w,
                height: dst_h,
                png_path: format!("library/sprites/{}", filename),
                is_vector: src_img.is_vector,
                linked: src_img.linked,
            });
            let v = (new_id, new_sym, dst_w, dst_h, min_x, min_y);
            cache.insert(cache_key, v.clone());
            v
        };

        // Rewrite the entry as a plain translation of the baked bitmap.
        // The baked bitmap's pixel (0,0) holds world content A_w·L at
        // (min_x, min_y); placed with an identity transform at
        // (world_tx + min_x, world_ty + min_y) it lands exactly where the
        // sheared placement intended.
        let e = anim_images.get_mut(anim_name).unwrap()
            .frames.get_mut(frame).unwrap().get_mut(*entry_idx).unwrap();
        e.baked = Some((e.shape_id, [e.world_a, e.world_b, e.world_c, e.world_d, e.world_tx, e.world_ty]));
        e.shape_id = new_id;
        e.symbol_name = new_sym;
        e.world_tx = wtx + min_x;
        e.world_ty = wty + min_y;
        e.world_a = 1.0; e.world_b = 0.0; e.world_c = 0.0; e.world_d = 1.0;
        e.world_sx = 1.0; e.world_sy = 1.0; e.world_rotation = 0.0;
        e.local_matrix = ImageLocalMatrix::from_abcd(1.0, 0.0, 0.0, 1.0, e.world_tx, e.world_ty);
        count += 1;
    }

    count
}

/// where an entry's picture's pixels land: its world matrix, carried through the bitmap fill of
/// the shape it is when it is one
fn picture_matrix(e: &FrameImageEntry, shape_to_bitmap: &ShapeToBitmapMap,
                  shape_pivot: &BTreeMap<u16, (f64, f64)>, shape_fill_scale: &BTreeMap<u16, FillLinear>) -> [f64; 6] {
    let m = [e.world_a, e.world_b, e.world_c, e.world_d, e.world_tx, e.world_ty];
    if !shape_to_bitmap.contains_key(&e.shape_id) { return m }
    compose_fill(m, shape_pivot.get(&e.shape_id).copied(), shape_fill_scale.get(&e.shape_id).copied())
}

/// Find the symbol name for a bitmap by looking up which shape references it
fn find_symbol_for_bitmap(
    bitmap_id: u16,
    symbols: &BTreeMap<u16, String>,
    shape_to_bitmap: &ShapeToBitmapMap,
) -> Option<String> {
    // Find a shape that references this bitmap and has a symbol name
    for (shape_id, bmp_id) in shape_to_bitmap {
        if *bmp_id == bitmap_id {
            if let Some(sym) = symbols.get(shape_id) {
                return Some(sym.clone());
            }
        }
    }
    None
}

/// Whether a class is one the document made for a clip on its timelines (its package is the
/// document's own, `<document>_fla`) and not one the author linked under a name for the code to
/// attach. Both are a clip with a class in the package; the class's package is the one place
/// that says which.
fn document_class(name: &str) -> bool { name.contains("_fla.") }

/// The shapes and clips of a package that draw nothing: a shape whose every fill and line is a
/// fully clear colour, and a clip that places nothing else on any frame. Placed as art there is
/// nothing of one to see, which is how a collision box reads: the format marks one by the name
/// its placement carries, and the clip placed is one clear shape. A mask cuts by its outline
/// whatever it is filled with, so what any clip places as a mask is left out, with everything
/// that mask is made of.
fn draws_nothing(swf: &swf::Swf) -> BTreeSet<u16> {
    let mut blank = BTreeSet::new();
    // what each clip places, and what is placed as a mask (a depth keeps being one through a swap)
    let mut holds: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    let mut masks: Vec<u16> = Vec::new();
    let mut placed = |tags: &[swf::Tag]| -> Vec<u16> {
        let mut at: BTreeMap<u16, (u16, bool)> = BTreeMap::new();
        let mut all = Vec::new();
        for t in tags {
            match t {
                swf::Tag::PlaceObject(po) => {
                    let was = at.get(&po.depth).copied();
                    let id = match po.action {
                        swf::PlaceObjectAction::Place(id) | swf::PlaceObjectAction::Replace(id) => Some(id),
                        _ => was.map(|w| w.0),
                    };
                    let Some(id) = id else { continue };
                    let mask = po.clip_depth.is_some() || was.is_some_and(|w| w.1);
                    at.insert(po.depth, (id, mask));
                    all.push(id);
                    if mask { masks.push(id); }
                }
                swf::Tag::RemoveObject(r) => { at.remove(&r.depth); }
                _ => {}
            }
        }
        all
    };
    placed(&swf.tags);
    let unseen = |s: &swf::Shape| {
        let clear = |f: &swf::FillStyle| matches!(f, swf::FillStyle::Color(c) if c.a == 0);
        let all = |t: &swf::ShapeStyles| t.fill_styles.iter().all(clear) && t.line_styles.iter().all(|l| clear(l.fill_style()));
        all(&s.styles) && s.shape.iter().all(|r| match r {
            swf::ShapeRecord::StyleChange(c) => c.new_styles.as_ref().is_none_or(all),
            _ => true,
        })
    };
    for tag in &swf.tags {
        match tag {
            swf::Tag::DefineShape(s) => if unseen(s) { blank.insert(s.id); }
            swf::Tag::DefineMorphShape(m) => if unseen(&crate::morph::shape(m, 0)) { blank.insert(m.id); }
            // (a clip is defined after everything it places, so each of those is known by now)
            swf::Tag::DefineSprite(s) => {
                let ids = placed(&s.tags);
                if ids.iter().all(|id| blank.contains(id)) { blank.insert(s.id); }
                holds.insert(s.id, ids);
            }
            _ => {}
        }
    }
    while let Some(id) = masks.pop() {
        blank.remove(&id);
        masks.extend(holds.remove(&id).unwrap_or_default());
    }
    blank
}

/// The clips a fighter's animations place that keep a clock of their own (`nest::Clips::own_clocks`)
/// and are drawn as clips there, as `kind` reads each placement: (the animation's clip, its
/// animation, the depth, the placement). One left out by name (`skip`) is a part already.
fn own_clock_clips(
    anims: &BTreeMap<u16, (String, String)>, clips: &crate::nest::Clips,
    kind: &dyn Fn(&crate::swf_timeline::Placed) -> crate::nest::Kind, skip: &[String],
) -> Vec<(u16, String, u16, Vec<crate::swf_timeline::Placed>)> {
    let mut out = Vec::new();
    for (sid, (_, fm)) in anims {
        for (depth, track) in clips.own_clocks(*sid) {
            let p = &track[0];
            if !matches!(kind(p), crate::nest::Kind::Clip) || p.name.as_deref().is_some_and(|n| skip.iter().any(|k| k == n)) { continue }
            out.push((*sid, fm.clone(), depth, track));
        }
    }
    out
}

/// Build per-animation per-frame image references by walking DefineSprite display lists.
/// For each animation sprite, track which shape (image) is placed on each frame.
fn build_anim_frame_images(
    swf: &swf::Swf,
    char_name: &str,
    ssf2_to_fm: &BTreeMap<String, String>,
    symbols: &BTreeMap<u16, String>,
    shape_to_bitmap: &ShapeToBitmapMap,
    xform_map: &BTreeMap<String, crate::sprite_parser::XframeTransform>,
    images: &BTreeMap<u16, ExtractedImage>,
    skip: &[String],
) -> (BTreeMap<String, AnimFrameImages>, BTreeMap<String, Vec<OwnClock>>) {
    let char_lower = char_name.to_lowercase();
    // Animation identity comes from the TIMELINE (xframe FrameLabel + `stance`
    // instance), never from the sprite's symbol name. THE SAME shared map the box
    // extractor uses — images, boxes and transforms name the SAME animation per sprite.
    let anim_by_sprite = crate::sprite_parser::build_anim_sprite_map(swf, symbols, &char_lower, ssf2_to_fm);
    // the clips the timeline places as a label's `stance`: each owns its animation (`sprite_parser` keeps the same rule)
    let stances = crate::sprite_parser::build_xframe_sprite_map_with(swf, symbols, &char_lower, false);
    let mut owned: BTreeSet<String> = BTreeSet::new();
    let mut result = BTreeMap::new();

    // Pre-build a lookup of all DefineSprite tags by id (including unnamed ones)
    let all_sprites: BTreeMap<u16, &swf::Sprite> = swf.tags.iter().filter_map(|t| {
        if let swf::Tag::DefineSprite(s) = t { Some((s.id, s)) } else { None }
    }).collect();

    // A clip placed in an animation is drawn as the pictures it shows at its age, through every
    // clip inside it, its own frame scripts run (`nest`). What a placed id is comes from the
    // package, never from its name: an id a picture was extracted for is that picture (a shape's,
    // or a bitmap placed as itself), a clip is looked inside, and a clip with a class of its own
    // that the timeline shows as an animation draws nothing inside another. Neither does a thing
    // that draws nothing (`draws_nothing`: a collision box is a clip of one clear shape).
    let clips = crate::nest::Clips::of(swf);
    let blank = draws_nothing(swf);
    let what = |id: u16| -> crate::nest::Kind {
        use crate::nest::Kind;
        if (symbols.contains_key(&id) && stances.contains_key(&id)) || blank.contains(&id) { return Kind::Skip }
        if let Some(img) = shape_to_bitmap.get(&id).or(Some(&id)).and_then(|b| images.get(b)) { return Kind::Art(img.symbol_name.clone()) }
        if all_sprites.contains_key(&id) { Kind::Clip } else { Kind::Skip }
    };
    let kind = |p: &crate::swf_timeline::Placed| what(p.char_id);
    // (a clip keeping its own clock is drawn apart, as a part riding the fighter: each animation's,
    // from the clip whose frames it shows)
    let own_all = own_clock_clips(&anim_by_sprite, &clips, &kind, skip);
    let mut own_shown: BTreeMap<String, Vec<OwnClock>> = BTreeMap::new();

    for tag in &swf.tags {
        if let swf::Tag::DefineSprite(sprite) = tag {
            // The clips the timeline shows as an animation, and the clips those draw: the shared
            // map names each, whatever its class is called and whether it has one (the box pass
            // goes by the same map, so an animation never comes out with boxes and no picture).
            let Some((_, fm_name)) = anim_by_sprite.get(&sprite.id).cloned() else { continue };
            log::debug!("image_extractor: sprite {} → fm='{}'", sprite.id, fm_name);

            // Root MC transform for this animation
            let root_xf = xform_map.get(&fm_name).copied()
                .unwrap_or(crate::sprite_parser::XframeTransform::default());

            // (an animation cut into pieces keeps its clips in its frames)
            let cut = !crate::sprite_parser::sub_anim_image_splits(&fm_name, &crate::sprite_parser::extract_frame_labels_from_tags(&sprite.tags), sprite.num_frames).is_empty();
            // (in an engine's animation a clip inside plays with it, drawn into its frames)
            let own_here: Vec<OwnClock> = if cut || !crate::kept::on() { Vec::new() } else {
                own_all.iter().filter(|(s, ..)| *s == sprite.id).map(|(_, _, d, t)| OwnClock { depth: *d, track: t.clone() }).collect()
            };
            let own: BTreeSet<u16> = own_here.iter().map(|o| o.depth).collect();
            let mut current_frame: u16 = 0;
            let live = crate::kept::on();
            // depth → (shape_id, symbol_name, local_matrix) — the active display list
            let mut display_list: BTreeMap<u16, (u16, String, ImageLocalMatrix)> = BTreeMap::new();
            // depth → (clip id, the frame it was placed on, its matrix): the clips placed in this one
            let mut sub_sprite_placements: BTreeMap<u16, (u16, u16, ImageLocalMatrix)> = BTreeMap::new();
            let mut frames: BTreeMap<u16, Vec<FrameImageEntry>> = BTreeMap::new();
            // the depths holding a child left out by name: nothing placed or restated there is drawn
            let mut skipped_depths: BTreeSet<u16> = BTreeSet::new();
            // Per-frame placement state from the shared timeline reader: this loop tracks the ids
            // and matrices it needs for its own sub-sprite expansion, but the fields BEYOND the
            // matrix come from the one reader that knows them, rather than being tracked a second
            // time here and drifting from it.
            let timeline = crate::swf_timeline::frames(&sprite.tags);
            let mut frame_idx = 0usize;

            for stag in &sprite.tags {
                match stag {
                    swf::Tag::ShowFrame => {
                        let mut entries: Vec<FrameImageEntry> = Vec::new();
                        let placed_now = timeline.get(frame_idx);
                        let alpha_at = |depth: u16| -> f64 {
                            placed_now.and_then(|f| f.iter().find(|p| p.depth == depth))
                                .map(|p| p.alpha).unwrap_or(1.0)
                        };
                        let look_at = |depth: u16| -> Look {
                            placed_now.and_then(|f| f.iter().find(|p| p.depth == depth)).map(Look::of).unwrap_or_default()
                        };
                        let clips_at = |depth: u16| placed_now.and_then(|f| f.iter().find(|p| p.depth == depth)).and_then(|p| p.clip_depth);
                        // (a placement the source hides is on its depth and is not drawn; one that
                        // masks cuts by its shape all the same)
                        let hidden_at = |depth: u16| placed_now.is_some_and(|f| f.iter().any(|p| p.depth == depth && !p.visible && p.clip_depth.is_none()));

                        // Animation local origin (0,0) in world space = root_xf.apply(0,0)
                        // This is the TRUE rotation center: Flash rotates sub-sprites around (0,0).
                        let anim_origin_x = root_xf.tx;
                        let anim_origin_y = root_xf.ty;

                        // Regular display list entries
                        for (&depth, (id, sym, mat)) in &display_list {
                            if hidden_at(depth) { continue }
                            let w = placed_by(&root_xf, mat);
                            let (world_tx, world_ty, world_sx, world_sy) = (w.tx, w.ty, w.sx, w.sy);
                            let (wa, wb, wc, wd) = (w.a, w.b, w.c, w.d);
                            entries.push(FrameImageEntry {
                                src: Some(ImageSrc { clip: sprite.id, frame: current_frame, depth, shape: *id, matrix: [mat.a, mat.b, mat.c, mat.d, mat.tx, mat.ty] }),
                                drawn: Drawn::Placed,
                                depth,
                                shape_id: *id,
                                symbol_name: sym.clone(),
                                alpha: alpha_at(depth),
                                local_matrix: *mat,
                                world_tx,
                                world_ty,
                                world_sx,
                                world_sy,
                                world_rotation: w.rotation,
                                world_a: wa,
                                world_b: wb,
                                world_c: wc,
                                world_d: wd,
                                anim_origin_x,
                                anim_origin_y,
                                look: look_at(depth),
                                clips: clips_at(depth),
                                at: depth,
                                under: Vec::new(),
                                parts: None, baked: None,
                                nest: Vec::new(),
                            });
                        }

                        // each placed clip, as the pictures it shows on this frame of the animation
                        for (&depth, (effect_id, _, parent_mat)) in &sub_sprite_placements {
                            if own.contains(&depth) || hidden_at(depth) { continue }
                            let mut leaves = Vec::new();
                            clips.kid_leaves(sprite.id, current_frame as usize, depth, *effect_id, clips_at(depth).is_some(), &ImageLocalMatrix::default(), &crate::swf_timeline::Tint::ID, &kind, &mut leaves);
                            if leaves.is_empty() { continue }
                            // The clip rotates around its own local origin (0,0).
                            // In world space that's root_xf.apply(parent_mat.tx, parent_mat.ty).
                            let (effect_origin_x, effect_origin_y) = root_xf.apply(parent_mat.tx, parent_mat.ty);
                            let top = placed_now.and_then(|f| f.iter().find(|p| p.depth == depth));
                            for leaf in leaves {
                                // a mask inside the placed clip: in a project kept in SSF2 a layer of its own, as
                                // the package draws it, and otherwise drawn into each piece it covers
                                let is_mask = leaf.path.iter().any(|l| l.clips.is_some());
                                if is_mask && !live { continue }
                                let composed = parent_mat.compose(&leaf.matrix);
                                let w = placed_by(&root_xf, &composed);
                                let under: Vec<Vec<FrameImageEntry>> = leaf.masks.iter().filter(|_| !live).map(|mask| mask.iter().map(|m| {
                                    let mat = parent_mat.compose(&m.2);
                                    let w = placed_by(&root_xf, &mat);
                                    FrameImageEntry {
                                        src: None, drawn: Drawn::Placed, depth: depth + 1000, shape_id: m.0, symbol_name: m.1.clone(), alpha: 1.0,
                                        local_matrix: mat, world_tx: w.tx, world_ty: w.ty, world_sx: w.sx, world_sy: w.sy, world_rotation: w.rotation,
                                        world_a: w.a, world_b: w.b, world_c: w.c, world_d: w.d, anim_origin_x: effect_origin_x, anim_origin_y: effect_origin_y,
                                        look: Look::default(), clips: None, at: depth, under: Vec::new(), parts: None, baked: None, nest: Vec::new(),
                                    }
                                }).collect()).collect();
                                // its colour through the clips it sits in, then the placement's own
                                let mut look = look_at(depth);
                                let t = leaf.tint.under(&top.and_then(|p| p.tint).unwrap_or(crate::swf_timeline::Tint::ID));
                                look.tint = (0..3).any(|i| (t.mul[i] - 1.0).abs() > 1e-6 || t.add[i].abs() > 1e-6)
                                    .then(|| [t.mul[0], t.mul[1], t.mul[2], t.add[0], t.add[1], t.add[2]]);
                                entries.push(FrameImageEntry {
                                    // (the clip's own placement it is drawn by, for where it stands among the clip's)
                                    src: Some(ImageSrc { clip: sprite.id, frame: current_frame, depth, shape: *effect_id, matrix: [parent_mat.a, parent_mat.b, parent_mat.c, parent_mat.d, parent_mat.tx, parent_mat.ty] }),
                                    drawn: Drawn::Placed,
                                    depth: depth + 1000,
                                    shape_id: leaf.id,
                                    symbol_name: leaf.name,
                                    alpha: alpha_at(depth) * leaf.matrix.alpha,
                                    local_matrix: composed,
                                    world_tx: w.tx,
                                    world_ty: w.ty,
                                    world_sx: w.sx,
                                    world_sy: w.sy,
                                    world_rotation: w.rotation,
                                    world_a: w.a,
                                    world_b: w.b,
                                    world_c: w.c,
                                    world_d: w.d,
                                    anim_origin_x: effect_origin_x,
                                    anim_origin_y: effect_origin_y,
                                    look,
                                    // (a clip placed as a mask masks with every piece it draws)
                                    clips: clips_at(depth),
                                    at: depth,
                                    under,
                                    parts: None, baked: None,
                                    nest: leaf.path,
                                });
                            }
                        }

                        if !entries.is_empty() {
                            // Sort by depth so layers are ordered back-to-front
                            entries.sort_by_key(|e| e.depth);
                            frames.insert(current_frame, entries);
                        }
                        current_frame += 1;
                        // the shared reader's frames advance in step with this loop's ShowFrames
                        frame_idx += 1;
                    }
                    swf::Tag::PlaceObject(po) => {
                        let inst_name = po.name.as_ref()
                            .map(|n| String::from_utf8_lossy(n.as_bytes()).to_string())
                            .unwrap_or_default();

                        // Skip collision box instances
                        if crate::sprite_parser::BoxType::from_instance_name(&inst_name).is_some() {
                            // (one placed where a picture was takes the depth from it)
                            if matches!(po.action, swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_)) {
                                display_list.remove(&po.depth);
                                sub_sprite_placements.remove(&po.depth);
                            }
                            continue;
                        }
                        if !skip.is_empty() {
                            if matches!(po.action, swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_)) {
                                if skip.contains(&inst_name) {
                                    skipped_depths.insert(po.depth);
                                    display_list.remove(&po.depth);
                                    sub_sprite_placements.remove(&po.depth);
                                    continue;
                                }
                                skipped_depths.remove(&po.depth);
                            } else if skipped_depths.contains(&po.depth) {
                                continue;
                            }
                        }

                        let depth = po.depth;
                        let local_mat = po.matrix.map(|m| {
                            let a = m.a.to_f64();
                            let b = m.b.to_f64();
                            let c = m.c.to_f64();
                            let d = m.d.to_f64();
                            ImageLocalMatrix::from_abcd(a, b, c, d,
                                m.tx.get() as f64 / 20.0, m.ty.get() as f64 / 20.0)
                        }).unwrap_or_default();

                        // (a REPLACE that does not restate the matrix swaps the picture and keeps
                        // where the depth had it: ganondorf's aerial down special turns its streak once
                        // and swaps its frames under that turn)
                        let local_mat = match (&po.action, po.matrix) {
                            (swf::PlaceObjectAction::Replace(_), None) => display_list.get(&depth).map(|e| e.2)
                                .or_else(|| sub_sprite_placements.get(&depth).map(|e| e.2))
                                .unwrap_or(local_mat),
                            _ => local_mat,
                        };
                        match &po.action {
                            swf::PlaceObjectAction::Place(char_id)
                            | swf::PlaceObjectAction::Replace(char_id) => {
                                // (the depth holds what is placed now and nothing of what it held: a
                                // clip is drawn as it plays, and what is neither a picture nor a
                                // clip to look inside leaves the depth empty)
                                display_list.remove(&depth);
                                sub_sprite_placements.remove(&depth);
                                match what(*char_id) {
                                    crate::nest::Kind::Art(name) => { display_list.insert(depth, (*char_id, name, local_mat)); }
                                    crate::nest::Kind::Clip => { sub_sprite_placements.insert(depth, (*char_id, current_frame, local_mat)); }
                                    crate::nest::Kind::Skip => {}
                                }
                            }
                            // (a placement naming neither a new object nor one to move does nothing)
                            swf::PlaceObjectAction::None => {}
                            swf::PlaceObjectAction::Modify => {
                                // A MODIFY with no matrix only re-states the object (a
                                // "keep" frame) — preserve its existing transform rather
                                // than resetting it to identity, which would teleport it.
                                if po.matrix.is_some() {
                                    if let Some(entry) = display_list.get_mut(&depth) {
                                        entry.2 = local_mat;
                                    } else if let Some(entry) = sub_sprite_placements.get_mut(&depth) {
                                        // Update the parent matrix of a sub-sprite placement
                                        entry.2 = local_mat;
                                    }
                                }
                            }
                        }
                    }
                    swf::Tag::RemoveObject(ro) => {
                        display_list.remove(&ro.depth);
                        sub_sprite_placements.remove(&ro.depth);
                    }
                    _ => {}
                }
            }

            log::debug!("image_extractor: fm='{}' raw_frames={} from {} sprite frames", fm_name, frames.len(), sprite.num_frames);
            // Per-frame symbol trace, for asking what the SOURCE actually draws on a given frame
            // (PEPTIDE_TRACE_ANIM=tilt_up). The emitted keyframes are these, so a frame that looks
            // wrong in Fraymakers is answered here: either it came in wrong, or it was always so.
            if std::env::var("PEPTIDE_TRACE_ANIM").ok().as_deref() == Some(fm_name.as_str()) {
                let mut ks: Vec<_> = frames.keys().copied().collect();
                ks.sort();
                for f in ks {
                    let names: Vec<String> = frames[&f].iter().map(|e| match e.clips {
                        Some(to) => format!("{} (mask to {to})", e.symbol_name),
                        None => format!("{}@{}", e.symbol_name, e.at),
                    }).collect();
                    eprintln!("[trace-anim] {fm_name} frame {f}: {names:?}");
                }
            }
            if !frames.is_empty() {
                // Fill in frames that didn't get an explicit ShowFrame snapshot (inherit previous)
                let total = sprite.num_frames;
                // (a frame the clip shows with no picture on it shows none; only the frames past the
                // clip's last hold what it showed last)
                let mut last_entry: Option<Vec<FrameImageEntry>> = current_frame.checked_sub(1).and_then(|l| frames.get(&l)).cloned();
                for f in current_frame..total {
                    if let Some(entry) = frames.get(&f) {
                        last_entry = Some(entry.clone());
                    } else if let Some(ref entry) = last_entry {
                        // (held over: the clip places nothing new here, so each placement is the one before,
                        // on this frame of the clip)
                        frames.insert(f, entry.iter().map(|e| FrameImageEntry { src: e.src.map(|s| ImageSrc { frame: f, ..s }), drawn: Drawn::Held, ..e.clone() }).collect());
                    }
                }
                // Compute max depth slots across all frames
                let max_depth_slots = frames.values().map(|v| v.len()).max().unwrap_or(1);

                // Check if this animation should be split into sub-animations
                // (same split table as sprite_parser)
                let frame_labels = crate::sprite_parser::extract_frame_labels_from_tags(&sprite.tags);
                let sub_splits = crate::sprite_parser::sub_anim_image_splits(&fm_name, &frame_labels, total);

                if sub_splits.is_empty() {
                    // Now that the image pass also processes unnamed stance sprites, two
                    // sprites can map to one fm name (a named visual + an image-less
                    // stance). Never let an image-less sprite clobber an entry that
                    // already has a visual.
                    let new_has_image = frames.values()
                        .any(|v| v.iter().any(|e| !e.symbol_name.is_empty()));
                    let existing_has_image = result.get(&fm_name)
                        .map(|p: &AnimFrameImages| p.frames.values().any(|v| v.iter().any(|e| !e.symbol_name.is_empty())))
                        .unwrap_or(false);
                    let own = stances.contains_key(&sprite.id);
                    if (own || !owned.contains(&fm_name)) && (new_has_image || !existing_has_image) {
                    if own { owned.insert(fm_name.clone()); }
                    own_shown.insert(fm_name.clone(), own_here);
                    result.insert(fm_name, AnimFrameImages {
                        frames,
                        total_frames: total,
                        max_depth_slots,
                        tints: BTreeMap::new(),
                        masking: Vec::new(),
                    });
                    }
                } else {
                    for (sub_fm_name, start_frame, end_frame) in sub_splits {
                        let slice_len = end_frame.saturating_sub(start_frame);
                        let sliced: BTreeMap<u16, Vec<FrameImageEntry>> = frames.iter()
                            .filter(|(&f, _)| f >= start_frame && f < end_frame)
                            .map(|(&f, v)| (f - start_frame, v.clone()))
                            .collect();
                        let sub_max = sliced.values().map(|v| v.len()).max().unwrap_or(1);
                        log::debug!("image_extractor: sub-anim '{}': frames {}..{} ({} img frames, {} depth slots)",
                            sub_fm_name, start_frame, end_frame, sliced.len(), sub_max);
                        let own = stances.contains_key(&sprite.id);
                        if !own && owned.contains(&sub_fm_name) { continue; }
                        if own { owned.insert(sub_fm_name.clone()); }
                        result.insert(sub_fm_name, AnimFrameImages {
                            frames: sliced,
                            total_frames: slice_len,
                            max_depth_slots: sub_max,
                            tints: BTreeMap::new(),
                            masking: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    (result, own_shown)
}

/// Apply image fallbacks for procedural/synthetic animations.
fn apply_image_fallbacks(result: &mut BTreeMap<String, AnimFrameImages>) {
    if crate::kept::on() { return }
    let mut to_insert: Vec<(String, AnimFrameImages)> = Vec::new();
    for (missing, donor) in crate::sprite_parser::ANIM_FALLBACKS {
        // Override if missing entirely OR if present but has no actual image frames
        let needs_fallback = match result.get(*missing) {
            None => true,
            Some(existing) => existing.frames.is_empty() || existing.frames.values().all(|entries| entries.iter().all(|e| e.symbol_name.starts_with("id_"))),
        };
        if !needs_fallback { continue; }
        if let Some(donor_data) = result.get(*donor) {
            to_insert.push((missing.to_string(), donor_data.clone()));
        }
    }
    for (name, data) in to_insert {
        result.insert(name, data);
    }
}

/// a colour as a package keeps a see-through one, already multiplied by its opacity, back as it was
fn straight([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    if a == 0 { return [0; 4] }
    let whole = |c: u8| ((c as u16 * 255) / a as u16).min(255) as u8;
    [whole(r), whole(g), whole(b), a]
}

/// Decode DefineBitsLossless/DefineBitsLossless2 → RGBA pixels
pub(crate) fn decode_lossless(bmp: &swf::DefineBitsLossless<&[u8]>) -> Result<Vec<u8>> {
    use flate2::read::ZlibDecoder;
    use std::io::Read;

    let mut decoder = ZlibDecoder::new(bmp.data);
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed)?;

    let w = bmp.width as usize;
    let h = bmp.height as usize;

    match bmp.format {
        swf::BitmapFormat::ColorMap8 { num_colors } => {
            let nc = num_colors as usize + 1;
            let has_alpha = bmp.version == 2;
            let bytes_per_color = if has_alpha { 4 } else { 3 };
            let palette_size = nc * bytes_per_color;

            if decompressed.len() < palette_size {
                anyhow::bail!("Palette data too short");
            }

            let palette = &decompressed[..palette_size];
            let pixel_data = &decompressed[palette_size..];

            // Row stride padded to 4-byte boundary
            let row_stride = (w + 3) & !3;
            let mut rgba = Vec::with_capacity(w * h * 4);

            for y in 0..h {
                let row_start = y * row_stride;
                for x in 0..w {
                    let idx = pixel_data.get(row_start + x).copied().unwrap_or(0) as usize;
                    let ci = idx.min(nc - 1);
                    let base = ci * bytes_per_color;
                    if has_alpha {
                        // DefineBitsLossless2 ColorMap8 palette is RGBA (not ARGB).
                        // SWF spec: format=3 with alpha uses swf_rgba = {R, G, B, A}.
                        // Only format=5 (Rgb32) uses ARGB order.
                        let r = palette[base];
                        let g = palette[base + 1];
                        let b = palette[base + 2];
                        let a = palette[base + 3];
                        rgba.extend_from_slice(&straight([r, g, b, a]));
                    } else {
                        let r = palette[base];
                        let g = palette[base + 1];
                        let b = palette[base + 2];
                        rgba.extend_from_slice(&[r, g, b, 255]);
                    }
                }
            }
            Ok(rgba)
        }
        swf::BitmapFormat::Rgb15 => {
            // a bit unused and five a channel, most significant first; rows padded to 4 bytes
            let row_stride = (w * 2 + 3) & !3;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let at = y * row_stride + x * 2;
                    let Some(p) = decompressed.get(at..at + 2) else { anyhow::bail!("picture data too short") };
                    let v = u16::from_be_bytes([p[0], p[1]]);
                    let full = |shift: u16| (((v >> shift) & 31) * 255 / 31) as u8;
                    rgba.extend_from_slice(&[full(10), full(5), full(0), 255]);
                }
            }
            Ok(rgba)
        }
        swf::BitmapFormat::Rgb32 => {
            let mut rgba = Vec::with_capacity(w * h * 4);
            if bmp.version == 2 {
                // ARGB premultiplied
                for pixel in decompressed.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&straight([pixel[1], pixel[2], pixel[3], pixel[0]]));
                }
            } else {
                for pixel in decompressed.as_chunks::<4>().0 {
                    let r = pixel[1];
                    let g = pixel[2];
                    let b = pixel[3];
                    rgba.extend_from_slice(&[r, g, b, 255]);
                }
            }
            Ok(rgba)
        }
    }
}

/// the JPEG tables a package's pictures share, where it keeps any
pub(crate) fn jpeg_tables<'a>(swf: &swf::Swf<'a>) -> &'a [u8] {
    swf.tags.iter().find_map(|t| if let swf::Tag::JpegTables(d) = t { Some(*d) } else { None }).unwrap_or_default()
}

/// the id of a picture kept as a JPEG, whichever of the tags it is in
pub(crate) fn jpeg_id(tag: &swf::Tag) -> Option<u16> {
    match tag {
        swf::Tag::DefineBitsJpeg3(j) => Some(j.id),
        swf::Tag::DefineBitsJpeg2 { id, .. } | swf::Tag::DefineBits { id, .. } => Some(*id),
        _ => None,
    }
}

pub(crate) fn decode_jpeg_tag(tag: &swf::Tag, tables: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    match tag {
        swf::Tag::DefineBitsJpeg3(j) => decode_jpeg3(j),
        swf::Tag::DefineBitsJpeg2 { jpeg_data, .. } => decode_jpeg_bytes(jpeg_data),
        swf::Tag::DefineBits { jpeg_data, .. } => decode_jpeg_with_tables(tables, jpeg_data),
        _ => anyhow::bail!("not a JPEG picture"),
    }
}

/// Decode a plain JPEG payload (the tags that carry no alpha channel of their own).
/// A picture stored as JPEG WITHOUT its tables, which the file keeps once and shares.
///
/// The tables sit in their own tag and the picture's own data starts straight at the image, so
/// neither half decodes alone: they are joined, dropping the end marker off the tables and the
/// start marker off the picture. Battlefield (Melee)'s whole backdrop is 26 of these, and read as
/// standalone JPEGs every one of them failed, so the stage came out black.
pub(crate) fn decode_jpeg_with_tables(tables: &[u8], data: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    // a picture that carries its own tables needs no joining
    if tables.len() < 4 { return decode_jpeg_bytes(data) }
    let mut joined = Vec::with_capacity(tables.len() + data.len());
    joined.extend_from_slice(&tables[..tables.len() - 2]);   // without the end marker
    let body = if data.starts_with(&[0xFF, 0xD8]) { &data[2..] } else { data };
    joined.extend_from_slice(body);
    decode_jpeg_bytes(&joined).or_else(|_| decode_jpeg_bytes(data))
}

/// an older package may have an end marker and a start marker side by side, before a JPEG or between
/// its tables and the rest of it, where no reader of JPEGs takes one: the same bytes without the pair
fn mended_jpeg(data: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    match data.windows(4).position(|w| w == [0xFF, 0xD9, 0xFF, 0xD8]) {
        Some(0) => data[4..].into(),
        Some(at) => [&data[..at], &data[at + 4..]].concat().into(),
        None => data.into(),
    }
}

pub(crate) fn decode_jpeg_bytes(data: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    use image::ImageReader;
    use std::io::Cursor;
    let img = ImageReader::new(Cursor::new(mended_jpeg(data))).with_guessed_format()?.decode()?;
    let rgba = img.to_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// the size of each of the package's pictures, by its id
pub fn picture_sizes(swf: &swf::Swf) -> std::collections::HashMap<u16, (u32, u32)> {
    swf.tags.iter().filter_map(|t| match t {
        swf::Tag::DefineBitsLossless(b) => Some((b.id, (b.width as u32, b.height as u32))),
        swf::Tag::DefineBitsJpeg3(swf::DefineBitsJpeg3 { id, data, .. }) | swf::Tag::DefineBitsJpeg2 { id, jpeg_data: data } | swf::Tag::DefineBits { id, jpeg_data: data } =>
            image::ImageReader::new(std::io::Cursor::new(mended_jpeg(data))).with_guessed_format().ok()
                .and_then(|r| r.into_dimensions().ok()).map(|d| (*id, d)),
        _ => None,
    }).collect()
}

pub(crate) fn decode_jpeg3(jpeg: &swf::DefineBitsJpeg3) -> Result<(u32, u32, Vec<u8>)> {
    let (w, h, mut rgba) = decode_jpeg_bytes(jpeg.data)?;

    // (a png or gif in this tag has an opacity of its own, not multiplied in)
    if !jpeg.alpha_data.is_empty() && jpeg.data.starts_with(&[0xFF]) {
        use flate2::read::ZlibDecoder;
        use std::io::Read;
        let mut decoder = ZlibDecoder::new(jpeg.alpha_data);
        let mut alpha = Vec::new();
        decoder.read_to_end(&mut alpha)?;

        for (px, a) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(alpha) { *px = straight([px[0], px[1], px[2], a]); }
    }

    Ok((w, h, rgba))
}

/// Write RGBA pixel data as PNG
fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    use image::{ImageBuffer, Rgba};
    let img: ImageBuffer<Rgba<u8>, _> = ImageBuffer::from_raw(width, height, rgba.to_vec())
        .context("Failed to create image buffer")?;
    img.save(path)?;
    Ok(())
}

/// Sprite PNGs queued up and encoded across all cores instead of one at a time.
///
/// PNG encode (deflate + row filtering) is about a THIRD of a conversion's CPU and every
/// sprite is independent, so encoding them serially leaves every other core idle. Deferring
/// is safe because nothing reads a sprite back while the SWF walk is still running.
///
/// Queued pixel data is raw RGBA, which is far larger than the encoded file, so the batch
/// flushes itself once it is holding more than `FLUSH_BYTES` — a big character can't balloon
/// memory, and the parallelism is preserved because each flush still has many images in it.
#[derive(Default)]
pub(crate) struct PngBatch {
    jobs: Vec<(std::path::PathBuf, u32, u32, Vec<u8>)>,
    queued_bytes: usize,
}

impl PngBatch {
    /// Roughly 64 MB of raw RGBA in flight before an automatic flush.
    const FLUSH_BYTES: usize = 64 * 1024 * 1024;

    fn push(&mut self, path: std::path::PathBuf, width: u32, height: u32, rgba: Vec<u8>) -> Result<()> {
        self.queued_bytes += rgba.len();
        self.jobs.push((path, width, height, rgba));
        if self.queued_bytes >= Self::FLUSH_BYTES {
            self.flush()?;
        }
        Ok(())
    }

    /// Encode + write everything queued, across `available_parallelism` threads. Workers pull
    /// from a shared cursor so one enormous sprite can't leave the other threads idle.
    fn flush(&mut self) -> Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        if self.jobs.is_empty() {
            return Ok(());
        }
        let jobs = std::mem::take(&mut self.jobs);
        self.queued_bytes = 0;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(jobs.len());
        let cursor = AtomicUsize::new(0);
        let failure: std::sync::Mutex<Option<anyhow::Error>> = std::sync::Mutex::new(None);
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| loop {
                    let i = cursor.fetch_add(1, Ordering::Relaxed);
                    let Some((path, w, h, rgba)) = jobs.get(i) else { break };
                    if let Err(e) = write_png(path, *w, *h, rgba) {
                        let mut slot = failure.lock().unwrap();
                        if slot.is_none() {
                            *slot = Some(e);
                        }
                    }
                });
            }
        });
        match failure.into_inner().unwrap() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

pub(crate) fn sanitize_name(name: &str) -> String {
    name.replace(|c: char| !c.is_alphanumeric() && c != '_' && c != '-', "_")
}

// ─── Projectile image frame extraction ────────────────────────────────────────────────────────

/// Per-frame image data for a single projectile animation.
#[derive(Debug, Clone, Default)]
pub struct ProjectileFrameImages {
    /// frame index → symbol name of the image placed on that frame (if any)
    pub frames: Vec<Option<String>>,
    /// frame index → the placed image's SSF2 local transform (scale/pos/rotation).
    /// Parallel to `frames`. Without applying this the image renders at its full
    /// native bitmap size (SSF2 scales it down) — i.e. WAY too big.
    pub matrices: Vec<Option<ImageLocalMatrix>>,
    /// symbol_name → meta GUID
    pub image_guids: BTreeMap<String, String>,
    /// frame index → EVERY image placed on that frame, in depth order, with its transform.
    /// A clip draws with more than one part at once (sora's fire is a ring of six fireballs;
    /// `frames` keeps only the first), and an entity that shows one of them shows a sixth of
    /// the effect.
    pub parts: Vec<Vec<Part>>,
}

/// `extract_projectile_frame_images` against an already-parsed SWF. Used
/// per projectile / per effect by main.rs / haxe_gen.rs to amortise the
/// SWF parse across all calls within one character's conversion.
/// A child a clip places under a name its code can address (`self.gordospin`): the clip it is,
/// and where the timeline puts it in the parent's space (its first placement).
#[derive(Debug, Clone)]
pub struct NamedChild {
    pub name: String,
    pub sprite_id: u16,
    pub matrix: ImageLocalMatrix,
}

/// The tags of one sprite of the package.
pub fn sprite_tags<'a>(swf: &'a swf::Swf<'a>, sprite_id: u16) -> Option<&'a [swf::Tag<'a>]> {
    swf.tags.iter().find_map(|t| match t {
        swf::Tag::DefineSprite(s) if s.id == sprite_id => Some(s.tags.as_slice()),
        _ => None,
    })
}

/// The named clip children a sprite places on its timeline, each once, under its first
/// placement. A clip placed without a name is looked through (a wrapper holds the clip that
/// holds the named child), with the placements composed; a named one is not, since its own
/// children are its own (`notes.n1` is asked of `notes`).
pub fn named_children_of_sprite(swf: &swf::Swf<'_>, sprite_id: u16) -> Vec<NamedChild> {
    let sprites: std::collections::BTreeSet<u16> = swf.tags.iter().filter_map(|t| match t {
        swf::Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
    let mut out: Vec<NamedChild> = Vec::new();
    fn walk(swf: &swf::Swf<'_>, sprites: &std::collections::BTreeSet<u16>, sprite_id: u16,
            at: &ImageLocalMatrix, depth: u32, out: &mut Vec<NamedChild>) {
        if depth > 4 { return }
        let Some(tags) = sprite_tags(swf, sprite_id) else { return };
        // (each depth once per name: a named clip placed later where another was, at the same
        // depth, is a child too)
        let mut seen_depths: std::collections::BTreeSet<(u16, String)> = std::collections::BTreeSet::new();
        for tag in tags {
            let swf::Tag::PlaceObject(po) = tag else { continue };
            let cid = match &po.action {
                swf::PlaceObjectAction::Place(cid) | swf::PlaceObjectAction::Replace(cid) => *cid,
                _ => continue,
            };
            let name = po.name.as_ref().map(|n| String::from_utf8_lossy(n.as_bytes()).to_string()).unwrap_or_default();
            if std::env::var("PEPTIDE_DUMP_PARTS").is_ok() {
                eprintln!("[parts-walk] sprite {sprite_id} depth {} places {cid} (sprite: {}) name '{name}'", po.depth, sprites.contains(&cid));
            }
            if !sprites.contains(&cid) || !seen_depths.insert((po.depth, name.clone())) { continue }
            let here = at.compose(&po_to_mat(po));
            if name.is_empty() {
                walk(swf, sprites, cid, &here, depth + 1, out);
            } else if !out.iter().any(|c| c.name == name) {
                out.push(NamedChild { name, sprite_id: cid, matrix: here });
            }
        }
    }
    walk(swf, &sprites, sprite_id, &ImageLocalMatrix::default(), 0, &mut out);
    out
}

/// Every named clip placed anywhere under a sprite, through named and unnamed clips alike,
/// each name once (its first placement), with the placements composed down to it. A fighter's
/// code reaches a child of its animation's clip by its own name however deep the clip nests it
/// (`self.waftloc`, placed inside the stance a wrapper holds).
pub fn named_descendants_of_sprite(swf: &swf::Swf<'_>, sprite_id: u16) -> Vec<NamedChild> {
    let sprites: std::collections::BTreeSet<u16> = swf.tags.iter().filter_map(|t| match t {
        swf::Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
    let mut out: Vec<NamedChild> = Vec::new();
    fn walk(swf: &swf::Swf<'_>, sprites: &std::collections::BTreeSet<u16>, sprite_id: u16,
            at: &ImageLocalMatrix, depth: u32, out: &mut Vec<NamedChild>) {
        if depth > 6 { return }
        let Some(tags) = sprite_tags(swf, sprite_id) else { return };
        // one visit per placement, not per depth: a later frame puts another child at a depth an
        // earlier one held (meta knight's attacks swap one colour of trail for another there)
        let mut seen: std::collections::BTreeSet<(u16, u16, String)> = std::collections::BTreeSet::new();
        for tag in tags {
            let swf::Tag::PlaceObject(po) = tag else { continue };
            let cid = match &po.action {
                swf::PlaceObjectAction::Place(cid) | swf::PlaceObjectAction::Replace(cid) => *cid,
                _ => continue,
            };
            let name = po.name.as_ref().map(|n| String::from_utf8_lossy(n.as_bytes()).to_string()).unwrap_or_default();
            if !sprites.contains(&cid) || !seen.insert((po.depth, cid, name.clone())) { continue }
            let here = at.compose(&po_to_mat(po));
            if !name.is_empty() && !out.iter().any(|c| c.name == name) {
                out.push(NamedChild { name, sprite_id: cid, matrix: here });
            }
            walk(swf, sprites, cid, &here, depth + 1, out);
        }
    }
    walk(swf, &sprites, sprite_id, &ImageLocalMatrix::default(), 0, &mut out);
    out
}

/// `named_descendants_of_sprite`, each with the name of the named clip it sits in ("" for one
/// placed through unnamed clips alone), each (parent, name) once: the same name under two
/// clips is two children (lucario's `aura1.cspark` and `aura2.cspark`)
pub fn named_descendant_paths(swf: &swf::Swf<'_>, sprite_id: u16) -> Vec<(String, NamedChild)> {
    let sprites: std::collections::BTreeSet<u16> = swf.tags.iter().filter_map(|t| match t {
        swf::Tag::DefineSprite(s) => Some(s.id), _ => None }).collect();
    let mut out: Vec<(String, NamedChild)> = Vec::new();
    #[allow(clippy::too_many_arguments)]
    fn walk(swf: &swf::Swf<'_>, sprites: &std::collections::BTreeSet<u16>, sprite_id: u16, parent: &str,
            at: &ImageLocalMatrix, depth: u32, out: &mut Vec<(String, NamedChild)>) {
        if depth > 6 { return }
        let Some(tags) = sprite_tags(swf, sprite_id) else { return };
        let mut seen: std::collections::BTreeSet<(u16, u16, String)> = std::collections::BTreeSet::new();
        for tag in tags {
            let swf::Tag::PlaceObject(po) = tag else { continue };
            let cid = match &po.action {
                swf::PlaceObjectAction::Place(cid) | swf::PlaceObjectAction::Replace(cid) => *cid,
                _ => continue,
            };
            let name = po.name.as_ref().map(|n| String::from_utf8_lossy(n.as_bytes()).to_string()).unwrap_or_default();
            if !sprites.contains(&cid) || !seen.insert((po.depth, cid, name.clone())) { continue }
            let here = at.compose(&po_to_mat(po));
            if !name.is_empty() && !out.iter().any(|(p, c)| c.name == name && p == parent) {
                out.push((parent.to_string(), NamedChild { name: name.clone(), sprite_id: cid, matrix: here }));
            }
            walk(swf, sprites, cid, if name.is_empty() { parent } else { &name }, &here, depth + 1, out);
        }
    }
    walk(swf, &sprites, sprite_id, "", &ImageLocalMatrix::default(), 0, &mut out);
    out
}

/// where a sprite places the child it names on each of its frames (0-based; none where it
/// places none), in the sprite's own space
pub fn child_placements(swf: &swf::Swf<'_>, sprite_id: u16, name: &str) -> Vec<Option<ImageLocalMatrix>> {
    let mut out = Vec::new();
    // what sits at each depth: its name and place
    let mut at: BTreeMap<u16, (String, ImageLocalMatrix)> = BTreeMap::new();
    for tag in sprite_tags(swf, sprite_id).unwrap_or(&[]) {
        match tag {
            swf::Tag::PlaceObject(po) => {
                let named = po.name.as_ref().map(|n| String::from_utf8_lossy(n.as_bytes()).to_string());
                match &po.action {
                    swf::PlaceObjectAction::Place(_) | swf::PlaceObjectAction::Replace(_) => { at.insert(po.depth, (named.unwrap_or_default(), po_to_mat(po))); }
                    // (a placement naming neither a new object nor one to move does nothing)
                    swf::PlaceObjectAction::None => {}
                    swf::PlaceObjectAction::Modify => {
                        if let Some(e) = at.get_mut(&po.depth) {
                            if po.matrix.is_some() { e.1 = po_to_mat(po); }
                            if let Some(n) = named { e.0 = n; }
                        }
                    }
                }
            }
            swf::Tag::RemoveObject(r) => { at.remove(&r.depth); }
            swf::Tag::ShowFrame => out.push(at.values().find(|(n, _)| n == name).map(|(_, m)| *m)),
            _ => {}
        }
    }
    out
}

pub fn extract_projectile_frame_images_from_swf(
    swf: &swf::Swf<'_>,
    char_id: &str,
    inner_sprite_id: u16,
    img_result: &ImageExtractionResult,
) -> Result<ProjectileFrameImages> {
    extract_projectile_frame_images_from_swf_skipping(swf, char_id, inner_sprite_id, img_result, &[])
}

/// As above, leaving out the children placed under the names in `skip`: a child the clip's code
/// addresses is drawn as a part of its own, not baked into the parent's frames as well.
pub fn extract_projectile_frame_images_from_swf_skipping(
    swf: &swf::Swf<'_>,
    // Image GUIDs are now symbol-only (see image_meta_guid), so the owner id is
    // no longer part of the seed. Kept in the signature for caller compatibility.
    _char_id: &str,
    inner_sprite_id: u16,
    img_result: &ImageExtractionResult,
    skip: &[String],
) -> Result<ProjectileFrameImages> {
    // Collect all sprites
    let mut all_sprites: BTreeMap<u16, &swf::Sprite> = BTreeMap::new();
    for tag in &swf.tags {
        if let swf::Tag::DefineSprite(s) = tag { all_sprites.insert(s.id, s); }
    }

    let clips = crate::nest::Clips::of(swf);
    // the pictures cut to a mask's shape, by name: the picture and the mask in its pixels. one is
    // saved as a picture of its own once the projectile shows it
    let mut cuts: Cuts = BTreeMap::new();
    // what a placed id draws, as the package has it: the picture extracted for it (a shape's,
    // through the shape's fill, or a bitmap placed as itself, under the name it was extracted
    // as: a borrowed package's pictures are renamed into this project), or a clip to look inside
    let shows = |id: u16| -> Option<Shows> {
        match img_result.shape_to_bitmap.get(&id) {
            Some(b) => Some(Shows::Picture { name: img_result.images.get(b)?.symbol_name.clone(), fill: shape_fill(id, true, img_result) }),
            None => match img_result.images.get(&id) {
                Some(i) => Some(Shows::Picture { name: i.symbol_name.clone(), fill: shape_fill(id, false, img_result) }),
                None => clips.is_clip(id).then_some(Shows::Clip),
            },
        }
    };
    let blank = draws_nothing(swf);
    // each clip's frames, off the one reader of a timeline: each depth's placement as the format
    // keeps it. a child placed under a name in `skip` is left out, of the wrapper that holds it
    // as well; so is a collision box (a placement under a name the format reads as one) and a
    // thing that draws nothing. a hidden placement is kept marked: it cuts where it masks or is
    // in a clip that does, and draws nowhere
    let tables: PieceTable = all_sprites.iter().map(|(&clip, sprite)| (clip,
        crate::swf_timeline::frames(&sprite.tags).iter().enumerate().map(|(frame, placed)| {
            let kept = || placed.iter().filter(|p| !blank.contains(&p.char_id)
                && !p.name.as_ref().is_some_and(|n| skip.contains(n) || crate::sprite_parser::BoxType::from_instance_name(n).is_some()));
            if clip == inner_sprite_id && std::env::var("PEPTIDE_DUMP_EFFECTS").is_ok() {
                for p in kept() { eprintln!("[place] sprite {clip} frame {frame} depth {} id {} matrix {:?} alpha {} shown {} masks to {:?} draws {:?}", p.depth, p.char_id, p.matrix, p.alpha, p.visible, p.clip_depth, shows(p.char_id)); }
            }
            ClipFrame {
                masks: kept().filter_map(|p| Some((p.depth, p.clip_depth?))).collect(),
                slots: kept().filter_map(|p| {
                    let shows = shows(p.char_id)?;
                    let m = &p.matrix;
                    let at = Level { clip, frame: frame as u16, depth: p.depth, matrix: [m.a, m.b, m.c, m.d, m.tx, m.ty], clips: p.clip_depth };
                    let mat = ImageLocalMatrix { alpha: p.alpha, ..ImageLocalMatrix::from_abcd(m.a, m.b, m.c, m.d, m.tx, m.ty) };
                    // (a shape draws its picture at the fill's own scale and offset: an
                    // explosion grows its picture by its fill)
                    let mat = if img_result.shape_to_bitmap.contains_key(&p.char_id) { with_fill(mat, img_result.shape_pivot.get(&p.char_id), img_result.shape_fill_scale.get(&p.char_id)) } else { mat };
                    Some(Slot { id: p.char_id, mat, at, shows, hidden: !p.visible && p.clip_depth.is_none() })
                }).collect(),
            }
        }).collect())).collect();
    // A CLIP INSIDE A CLIP draws what it shows on the frame its instance has reached, each clip
    // under it running its own frame scripts (`nest`), its masks cut in at its own level (so a
    // mask that is a clip masks with every piece it draws, and a clip under a mask is cut piece by
    // piece). `masking`: it is a mask or in one, and a mask cuts by its shape, hidden or not, as
    // does everything inside it
    fn flat_of(i: &crate::nest::Inst, masking: bool, tables: &PieceTable, img: &ImageExtractionResult, cuts: &mut Cuts, level: u32) -> Vec<ClipPiece> {
        let Some(frames) = tables.get(&i.id()).filter(|f| !f.is_empty() && !i.gone() && (i.shown() || masking) && level <= 16) else { return Vec::new() };
        let frame = &frames[i.pos().min(frames.len() - 1)];
        let (mut flat, mut at): (Vec<ClipPiece>, Vec<u16>) = (Vec::new(), Vec::new());
        for s in frame.slots.iter().filter(|s| masking || !s.hidden) {
            if let Some(p) = s.picture() { flat.push(p); at.push(s.at.depth); continue }
            let Some(kid) = i.kid(s.at.depth, s.id) else { continue };
            for k in flat_of(kid, masking || s.at.clips.is_some(), tables, img, cuts, level + 1) {
                flat.push(ClipPiece { mat: s.mat.compose(&k.mat), path: std::iter::once(s.at).chain(k.path.iter().copied()).collect(), ..k });
                at.push(s.at.depth);
            }
        }
        cut_masks(&mut flat, &at, &frame.masks, img, cuts);
        flat
    }

    // Pass 2: the clip the projectile shows, frame by frame: the pictures it places itself, then
    // what each clip it places draws
    let Some(top) = tables.get(&inner_sprite_id) else { return Ok(ProjectileFrameImages::default()) };
    let mut effect_frames: Vec<Vec<ClipPiece>> = Vec::new();
    for (f, frame) in top.iter().enumerate() {
        let mut snap: Vec<ClipPiece> = frame.slots.iter().filter(|s| !s.hidden).filter_map(Slot::picture).collect();
        let run = clips.run(inner_sprite_id, f, true);
        for s in frame.slots.iter().filter(|s| !s.hidden) {
            let Some(kid) = run.kid(s.at.depth, s.id).filter(|_| matches!(s.shows, Shows::Clip)) else { continue };
            for i in flat_of(kid, s.at.clips.is_some(), &tables, img_result, &mut cuts, 0) {
                snap.push(ClipPiece { mat: s.mat.compose(&i.mat), path: std::iter::once(s.at).chain(i.path.iter().copied()).collect(), ..i });
            }
        }
        let depths: Vec<u16> = snap.iter().map(|p| p.path[0].depth).collect();
        cut_masks(&mut snap, &depths, &frame.masks, img_result, &mut cuts);
        effect_frames.push(snap);
    }

    // Convert effect_frames → per-frame symbol names
    let mut frames: Vec<Option<String>> = Vec::new();
    let mut matrices: Vec<Option<ImageLocalMatrix>> = Vec::new();
    let mut image_guids: BTreeMap<String, String> = BTreeMap::new();
    let mut parts: Vec<Vec<Part>> = Vec::new();
    let image_symbols: std::collections::BTreeSet<&str> = img_result.images.values().map(|i| i.symbol_name.as_str()).collect();

    for frame_entries in &effect_frames {
        // a part is a picture the package ships; a named clip that is not one (a nested
        // animation the walk did not flatten) is no image to point an entity at
        // (in the order they draw: by where they stand on the clip)
        let mut all: Vec<Part> = frame_entries.iter()
            .filter(|e| !e.sym.is_empty() && (image_symbols.contains(e.sym.as_str()) || cuts.get(&e.sym).is_some_and(|(of, rel)| cut_write(img_result, of, &e.sym, rel).is_some())))
            .map(|e| Part { sym: e.sym.clone(), mat: e.mat, path: e.path.clone(), shape: e.id, fill: e.fill, whole: e.whole, mask: Masking::None, masked_by: None, level: 0 }).collect();
        all.sort_by_key(|p| p.path.first().map(|l| l.depth));
        // (in a project kept in SSF2, what each is to the masks: a Fraymakers conversion cuts them into
        // its pictures. a part placed as a mask is one, at the first placement of its path that is; a
        // part whose path goes through the same placements down to that one's clip, and there through
        // a depth the mask covers, is drawn through it)
        if crate::kept::on() {
            let masks: Vec<(usize, usize)> = all.iter().enumerate().filter_map(|(i, p)| Some((i, p.path.iter().position(|l| l.clips.is_some())?))).collect();
            let paths: Vec<Vec<Level>> = all.iter().map(|p| p.path.clone()).collect();
            for (i, p) in all.iter_mut().enumerate() {
                if let Some(&(_, level)) = masks.iter().find(|(m, _)| *m == i) { (p.mask, p.level) = (Masking::Mask, level); continue }
                let by = masks.iter().find(|(m, l)| {
                    let (mp, l) = (&paths[*m], *l);
                    p.path.len() > l && (0..l).all(|j| (p.path[j].clip, p.path[j].depth) == (mp[j].clip, mp[j].depth))
                        && p.path[l].clip == mp[l].clip && p.path[l].depth > mp[l].depth && Some(p.path[l].depth) <= mp[l].clips
                });
                if let Some(&(m, l)) = by { (p.mask, p.masked_by, p.level) = (Masking::Masked, Some(m), l); }
            }
        }
        for p in &all { image_guids.entry(p.sym.clone()).or_insert_with(|| crate::uuid_gen::image_meta_guid(&p.sym)); }
        parts.push(all);
        // Each entry now has the resolved symbol_name already (from Pass 1 & 2 fixes).
        // Take the first non-empty symbol name in the frame, WITH its local matrix.
        let entry = frame_entries.iter().find(|e| !e.sym.is_empty());
        let sym_name = entry.map(|e| e.sym.clone());
        let mat = entry.map(|e| e.mat);
        if let Some(ref sym) = sym_name {
            // Symbol-only GUID (matches get_image_meta_guids) so projectile/effect
            // entity refs resolve to the shared sprite .meta regardless of which
            // char owns them — multi-char projectile/effect sprites no longer
            // dangle into placeholders.
            let meta_guid = crate::uuid_gen::image_meta_guid(sym);
            image_guids.insert(sym.clone(), meta_guid);
        }
        frames.push(sym_name);
        matrices.push(mat);
    }

    Ok(ProjectileFrameImages { frames, matrices, image_guids, parts })
}

/// A bitmap shape's picture where the shape is placed: the fill's offset (in the picture's
/// pixels) and its scale, under the placement, as the character path places one
fn with_fill(mat: ImageLocalMatrix, pivot: Option<&(f64, f64)>, fill: Option<&FillLinear>) -> ImageLocalMatrix {
    let [a, b, c, d, tx, ty] = compose_fill([mat.a, mat.b, mat.c, mat.d, mat.tx, mat.ty], pivot.copied(), fill.copied());
    ImageLocalMatrix { alpha: mat.alpha, ..ImageLocalMatrix::from_abcd(a, b, c, d, tx, ty) }
}

/// a shape's picture's pixels to the shape's space: its fill, where the piece is drawn through it
fn shape_fill(shape: u16, filled: bool, img: &ImageExtractionResult) -> [f64; 6] {
    if !filled { return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] }
    crate::image_map::fill_of(img.shape_fill_scale.get(&shape).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]), img.shape_pivot.get(&shape).copied().unwrap_or((0.0, 0.0)))
}

/// A bitmap fill's linear part, `[a, b, c, d]` in SWF layout (see `shape_fill_scale`).
pub type FillLinear = [f64; 4];

/// A placement `m` (`[a, b, c, d, tx, ty]`, SWF layout) carried through a shape's bitmap fill:
/// the picture's pixel (u, v) lands at `m·(L·((u, v) + pivot))`, so the result maps picture
/// pixels straight to where `m` draws.
pub fn compose_fill(m: [f64; 6], pivot: Option<(f64, f64)>, fill: Option<FillLinear>) -> [f64; 6] {
    let [la, lb, lc, ld] = fill.unwrap_or([1.0, 0.0, 0.0, 1.0]);
    let (px, py) = pivot.unwrap_or((0.0, 0.0));
    let [a, b, c, d, tx, ty] = m;
    let (ox, oy) = (la * px + lc * py, lb * px + ld * py);
    [a * la + c * lb, b * la + d * lb, a * lc + c * ld, b * lc + d * ld, tx + a * ox + c * oy, ty + b * ox + d * oy]
}

/// pictures cut to a mask's shape, by name: the picture, and each piece of the mask in its pixels
type Cuts = BTreeMap<String, (String, Vec<(String, ImageLocalMatrix)>)>;

/// a frame of a projectile's clip with its masks drawn in: a mask draws nothing of its own, and a
/// picture at a depth it masks is the picture cut to the mask's shape. `depths` gives each piece's
/// depth on the clip (a clip placed there draws all its pieces at it), `clips` each mask's last
/// masked depth
fn cut_masks(frame: &mut Vec<ClipPiece>, depths: &[u16], clips: &BTreeMap<u16, u16>, img: &ImageExtractionResult, cuts: &mut Cuts) {
    // (a project kept in SSF2 keeps its masks: the package masks as it draws)
    if clips.is_empty() || crate::kept::on() { return }
    let shapes: Vec<(u16, u16, Vec<(String, ImageLocalMatrix)>)> = clips.iter().map(|(d, to)| (*d, *to,
        frame.iter().zip(depths).filter(|(_, at)| *at == d).map(|(e, _)| (e.sym.clone(), e.mat)).collect())).collect();
    let mut out = Vec::with_capacity(frame.len());
    for (e, d) in frame.iter().zip(depths) {
        if clips.contains_key(d) { continue }
        let cut = shapes.iter().find(|m| m.0 < *d && *d <= m.1).filter(|m| !m.2.is_empty()).and_then(|m| cut_of(img, &e.sym, &e.mat, &m.2));
        match cut {
            Some((name, rel)) => { out.push(ClipPiece { sym: name.clone(), whole: false, ..e.clone() }); cuts.insert(name, (e.sym.clone(), rel)); }
            None => out.push(e.clone()),
        }
    }
    *frame = out;
}

/// picture `symbol`, placed by `at`, cut to what the mask's pieces (each a picture placed by its
/// matrix) cover: its name, and the mask's pieces in the picture's own pixels. the cut has the
/// picture's size and place, so it is placed by `at` as well, wherever the clip it is in is placed
fn cut_of(img: &ImageExtractionResult, symbol: &str, at: &ImageLocalMatrix, mask: &[(String, ImageLocalMatrix)]) -> Option<(String, Vec<(String, ImageLocalMatrix)>)> {
    if !img.images.values().any(|i| i.symbol_name == symbol) { return None }
    let det = at.a * at.d - at.b * at.c;
    if det.abs() < 1e-12 { return None }
    let inv = ImageLocalMatrix::from_abcd(at.d / det, -at.b / det, -at.c / det, at.a / det, (at.c * at.ty - at.d * at.tx) / det, (at.b * at.tx - at.a * at.ty) / det);
    let rel: Vec<(String, ImageLocalMatrix)> = mask.iter().map(|(s, m)| (s.clone(), inv.compose(m))).collect();
    let mut key = String::new();
    for (s, m) in &rel { key.push_str(&format!("{s}:{:.3},{:.3},{:.3},{:.3},{:.2},{:.2}|", m.a, m.b, m.c, m.d, m.tx, m.ty)); }
    let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Some((format!("{symbol}_cut_{hash:016x}"), rel))
}

/// the cut `name` of picture `symbol` saved beside it, with a meta of its own (once)
fn cut_write(img: &ImageExtractionResult, symbol: &str, name: &str, rel: &[(String, ImageLocalMatrix)]) -> Option<()> {
    let path_of = |sym: &str| img.images.values().find(|i| i.symbol_name == sym).map(|i| img.char_dir.join(&i.png_path));
    let dst = path_of(symbol)?.with_file_name(format!("{name}.png"));
    if dst.exists() { return Some(()) }
    let premultiplied = |rgba: image::RgbaImage| -> Option<tiny_skia::Pixmap> {
        let (w, h) = rgba.dimensions();
        let mut data = rgba.into_raw();
        for px in data.as_chunks_mut::<4>().0 { let a = px[3] as u32; for c in &mut px[..3] { *c = ((*c as u32 * a + 127) / 255) as u8; } }
        tiny_skia::IntSize::from_wh(w, h).and_then(|s| tiny_skia::Pixmap::from_vec(data, s))
    };
    let pic = premultiplied(image::open(path_of(symbol)?).ok()?.to_rgba8())?;
    let (w, h) = (pic.width(), pic.height());
    let mut shape = tiny_skia::Pixmap::new(w, h)?;
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    for (s, m) in rel {
        let Some(p) = path_of(s).and_then(|p| image::open(p).ok()).and_then(|i| premultiplied(i.to_rgba8())) else { continue };
        shape.draw_pixmap(0, 0, p.as_ref(), &paint, tiny_skia::Transform::from_row(m.a as f32, m.b as f32, m.c as f32, m.d as f32, m.tx as f32, m.ty as f32), None);
    }
    let cut = tiny_skia::Mask::from_pixmap(shape.as_ref(), tiny_skia::MaskType::Alpha);
    let mut canvas = tiny_skia::Pixmap::new(w, h)?;
    canvas.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), Some(&cut));
    let mut data = canvas.take();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 { for c in &mut px[..3] { *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8; } }
    }
    image::save_buffer(&dst, &data, w, h, image::ExtendedColorType::Rgba8).ok()?;
    let meta = serde_json::json!({ "export": false, "guid": crate::uuid_gen::image_meta_guid(name), "id": "", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2 });
    std::fs::write(dst.with_file_name(format!("{name}.png.meta")), serde_json::to_string_pretty(&meta).ok()?).ok()?;
    Some(())
}

/// A part placed inside an animation's clip, where the root places that clip: the two matrices
/// composed in the SWF's own layout, so a clip the root places mirrored (marth's back air) draws
/// its parts mirrored, where the scale alone kept them facing forward on the wrong side
fn placed_by(root: &crate::sprite_parser::XframeTransform, l: &ImageLocalMatrix) -> ImageLocalMatrix {
    let (ra, rb, rc, rd) = (root.a, root.b, root.c, root.d);
    let (tx, ty) = root.apply(l.tx, l.ty);
    ImageLocalMatrix { alpha: l.alpha, ..ImageLocalMatrix::from_abcd(ra * l.a + rc * l.b, rb * l.a + rd * l.b,
                                ra * l.c + rc * l.d, rb * l.c + rd * l.d, tx, ty) }
}

fn po_to_mat(po: &swf::PlaceObject) -> ImageLocalMatrix {
    po.matrix.map(|m| {
        let a = m.a.to_f64(); let b = m.b.to_f64();
        let c = m.c.to_f64(); let d = m.d.to_f64();
        ImageLocalMatrix::from_abcd(a, b, c, d,
            m.tx.get() as f64 / 20.0, m.ty.get() as f64 / 20.0)
    }).unwrap_or_default()
}

// ─── Projectile and menu sprite discovery ───────────────────────────────────────

/// A single named state within a multi-state projectile outer wrapper.
/// SSF2 uses frame labels on the outer sprite to switch between inner sprites.
#[derive(Debug, Clone)]
pub struct ProjectileState {
    /// SSF2 frame label (e.g. "attack_hold", "attack_idle", "attack_toss")
    pub label: String,
    /// Inner animation sprite ID for this state
    pub inner_sprite_id: u16,
    /// Inner animation sprite name (e.g. "link_fla.BombHeld_152")
    pub inner_sprite_name: String,
    /// Frame count of the inner sprite
    pub inner_frame_count: u16,
    /// the labels inside this stance's clip: (1-based frame, label)
    pub labels: Vec<(u16, String)>,
    /// where the projectile's clip places this stance: its art and boxes are in the stance's
    /// own space, and the projectile's origin is the outer clip's
    pub stance: ImageLocalMatrix,
}

/// A projectile sprite discovered in the SWF.
#[derive(Debug, Clone)]
pub struct DiscoveredProjectile {
    /// Root projectile sprite ID
    pub sprite_id: u16,
    /// Root projectile name (e.g. "mario_fireball")
    pub name: String,
    /// The class the root sprite is bound to (its symbol name), which stays put when the
    /// projectile is renamed to what the fighter's table calls it: the clip's own code is this
    /// class's and its stance's, never a class that happens to share the table's name.
    pub class_name: String,
    /// Inner animation sprite ID (the 'stance' child), if any (single-state projectiles)
    pub inner_sprite_id: Option<u16>,
    /// Inner animation sprite name (e.g. "mario_fla.mario_fireball_mc_210")
    pub inner_sprite_name: Option<String>,
    /// Frame count of the inner animation sprite
    pub inner_frame_count: u16,
    /// where the projectile's clip places the stance (see `ProjectileState::stance`)
    pub inner_stance: ImageLocalMatrix,
    /// For multi-state projectiles (outer wrapper has multiple frame labels),
    /// each entry is one SSF2 state with its own inner sprite.
    /// Empty for single-state projectiles.
    pub states: Vec<ProjectileState>,
    /// SSF2 frame labels found INSIDE the inner animation sprite, in
    /// timeline order, as `(frame_1_based, label)`. These are the
    /// projectile's own animation labels — extracted in parallel to the
    /// character's xframe extraction. Empty when the inner sprite has
    /// no FrameLabel tags (in which case the generators fall back to
    /// the FM template's `projectileSpawn`/`projectileIdle`/`projectileDestroy`).
    pub inner_labels: Vec<(u16, String)>,
    /// How many frames the projectile's OWN timeline has, as against the clip placed inside it.
    /// A clip with one frame has no timeline to hold: what moves inside it is the inner clip's.
    pub own_frame_count: u16,
}

/// A visual effect sprite discovered in the SWF root. Effects are like
/// projectiles in that they live on the root with a SymbolClass linkage
/// ID, but they don't carry an `attack_idle` FrameLabel or a `stance`
/// PlaceObject — they're pure visual playback. Converted to standalone
/// `library/entities/<name>.entity` files with no scripts/stats; the
/// character's Script.hx spawns them via `match.createVfx(...)`.
#[derive(Debug, Clone)]
pub struct DiscoveredEffect {
    /// Sprite ID of the effect's root timeline
    pub sprite_id: u16,
    /// SymbolClass name (e.g. `effect_land`, `dee_fs_sparkle`).
    /// Becomes the entity `id` and the `getContent()` lookup key.
    pub name: String,
    /// Frame count of the effect's timeline
    pub frame_count: u16,
    /// SSF2 FrameLabel tags found inside the effect sprite, in
    /// timeline order: `(1-based frame, label)`. Used to name the
    /// emitted entity animations; falls back to a single `vfx`
    /// animation when there are no labels.
    pub inner_labels: Vec<(u16, String)>,
    /// the clips it places whose code turns them (sends to a frame): each drawn apart from its
    /// art, as (the name it places it under, the clip's sprite)
    pub inner_parts: Vec<(String, u16)>,
}

/// The head/portrait sprite discovered in the SWF.
#[derive(Debug, Clone)]
pub struct DiscoveredHead {
    /// Sprite ID of the head sprite
    pub sprite_id: u16,
    /// Name of the head sprite (e.g. "mario_head")
    pub name: String,
    /// The image symbol placed inside (e.g. "mario_dm0")
    pub image_symbol: Option<String>,
    /// Shape ID that the head sprite places
    pub image_shape_id: Option<u16>,
    /// where its composited portrait sits in the clip: the portrait's top-left in the clip's own
    /// units, and its pixels per unit
    pub placed: Option<[f64; 3]>,
}

/// the labels a sprite's timeline carries: (1-based frame, label)
pub fn sprite_labels(swf: &swf::Swf<'_>, sprite_id: u16) -> Vec<(u16, String)> {
    let mut out = Vec::new();
    let mut frame: u16 = 1;
    for tag in sprite_tags(swf, sprite_id).unwrap_or(&[]) {
        match tag {
            swf::Tag::FrameLabel(fl) => {
                let label = fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                if !label.is_empty() { out.push((frame, label)); }
            }
            swf::Tag::ShowFrame => frame += 1,
            _ => {}
        }
    }
    out
}

/// One projectile, read off its root sprite: the `stance` child under each label is the clip it
/// draws with, `attack_idle` the one it flies with, and the labels inside that clip its own
/// animations. Shared by the character walk (every sprite carrying `attack_idle`) and a stage's
/// (the sprites its classes declare by linkage).
fn projectile_of_sprite(swf: &swf::Swf<'_>, symbols: &BTreeMap<u16, String>, sprite: &swf::Sprite, sprite_name: String) -> DiscoveredProjectile {

    // Walk the outer sprite timeline to collect all frame-label → stance placements.
    // Single-state: one label ('attack_idle') + one PlaceObject(stance).
    // Multi-state: multiple labels each followed by a new PlaceObject(stance).
    let mut states: Vec<ProjectileState> = Vec::new();
    let mut cur_label: Option<String> = None;
    for stag in &sprite.tags {
        match stag {
            swf::Tag::FrameLabel(fl) => {
                cur_label = Some(fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string());
            }
            swf::Tag::PlaceObject(po) => {
                let po_name = po.name.as_ref()
                    .map(|n| n.to_str_lossy(encoding_rs::WINDOWS_1252).to_string());
                if po_name.as_deref() == Some("stance") {
                    let stance = po.matrix.map(|m| ImageLocalMatrix::from_abcd(m.a.to_f64(), m.b.to_f64(), m.c.to_f64(), m.d.to_f64(),
                        m.tx.get() as f64 / 20.0, m.ty.get() as f64 / 20.0)).unwrap_or_default();
                    if let swf::PlaceObjectAction::Place(id) = &po.action {
                        let inner_sym = symbols.get(id).cloned().unwrap_or_default();
                        let inner_frames = swf.tags.iter().find_map(|t| {
                            if let swf::Tag::DefineSprite(s) = t {
                                if s.id == *id { return Some(s.num_frames); }
                            }
                            None
                        }).unwrap_or(1);
                        if let Some(label) = cur_label.take() {
                            states.push(ProjectileState {
                                labels: sprite_labels(swf, *id),
                                label,
                                inner_sprite_id: *id,
                                inner_sprite_name: inner_sym,
                                inner_frame_count: inner_frames,
                                stance,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Single-state shortcut: find the attack_idle entry
    let idle_state = states.iter().find(|s| s.label == "attack_idle");
    let inner_sprite_id = idle_state.map(|s| s.inner_sprite_id);
    let inner_sprite_name = idle_state.map(|s| s.inner_sprite_name.clone());
    let inner_frame_count = idle_state.map(|s| s.inner_frame_count)
        .unwrap_or_else(|| sprite.num_frames.max(1));
    let inner_stance = idle_state.map(|s| s.stance).unwrap_or_default();

    // Only keep states vec if it has more than just attack_idle
    let states = if states.len() > 1 { states } else { Vec::new() };

    // Walk the inner sprite's tags for its own FrameLabel pings —
    // these are the projectile's per-frame SSF2 animation labels
    // (parallel to character xframe labels). Order by frame.
    let mut inner_labels: Vec<(u16, String)> = Vec::new();
    if let Some(inner_id) = inner_sprite_id {
        if let Some(inner_sprite) = swf.tags.iter().find_map(|t| {
            if let swf::Tag::DefineSprite(s) = t {
                if s.id == inner_id { return Some(s); }
            }
            None
        }) {
            let mut frame: u16 = 1;
            for tag in &inner_sprite.tags {
                match tag {
                    swf::Tag::FrameLabel(fl) => {
                        let label = fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                        if !label.is_empty() {
                            inner_labels.push((frame, label));
                        }
                    }
                    swf::Tag::ShowFrame => { frame += 1; }
                    _ => {}
                }
            }
        }
    }

    if std::env::var("PEPTIDE_TRACE_LABELS").is_ok() {
        eprintln!("[trace-proj] {sprite_name} states={:?} labels={inner_labels:?}",
                  states.iter().map(|s| (s.label.clone(), s.inner_frame_count, s.labels.clone())).collect::<Vec<_>>());
    }
    DiscoveredProjectile {
        sprite_id: sprite.id,
        class_name: sprite_name.clone(),
        name: sprite_name,
        inner_sprite_id,
        inner_sprite_name,
        inner_frame_count,
        inner_stance,
        states,
        inner_labels,
        own_frame_count: sprite.num_frames,
    }
}

/// Every clip class the timeline places inside a projectile: the projectile sprites themselves
/// (the ones carrying `attack_idle`) and the `stance` clip under each of their labels. What
/// these clips do is the projectile's, not the fighter's that fires it.
pub fn projectile_clip_classes(swf: &swf::Swf<'_>) -> BTreeSet<String> {
    let mut symbols: BTreeMap<u16, String> = BTreeMap::new();
    for tag in &swf.tags {
        if let swf::Tag::SymbolClass(links) = tag {
            for link in links {
                let name = link.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                if !name.is_empty() { symbols.insert(link.id, name); }
            }
        }
    }
    let mut out: BTreeSet<String> = BTreeSet::new();
    for tag in &swf.tags {
        let swf::Tag::DefineSprite(sprite) = tag else { continue };
        let Some(name) = symbols.get(&sprite.id).cloned() else { continue };
        let has_idle = sprite.tags.iter().any(|t| matches!(t, swf::Tag::FrameLabel(fl)
            if fl.label.to_str_lossy(encoding_rs::WINDOWS_1252) == "attack_idle"));
        if !has_idle { continue }
        let p = projectile_of_sprite(swf, &symbols, sprite, name.clone());
        out.insert(name);
        if let Some(inner) = p.inner_sprite_name { out.insert(inner); }
        for st in p.states { if !st.inner_sprite_name.is_empty() { out.insert(st.inner_sprite_name); } }
    }
    out
}

/// The projectiles a stage's classes declare, found by the linkage each declaration names.
/// A projectile that carries no `attack_idle` of its own is one clip, drawn as it is.
pub fn discover_projectiles_by_linkage(swf: &swf::Swf<'_>, linkages: &[String]) -> Vec<DiscoveredProjectile> {
    let mut symbols: BTreeMap<u16, String> = BTreeMap::new();
    for tag in &swf.tags {
        if let swf::Tag::SymbolClass(links) = tag {
            for link in links {
                let name = link.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                if !name.is_empty() { symbols.insert(link.id, name); }
            }
        }
    }
    let mut out = Vec::new();
    for tag in &swf.tags {
        let swf::Tag::DefineSprite(sprite) = tag else { continue };
        let Some(name) = symbols.get(&sprite.id).cloned() else { continue };
        if !linkages.iter().any(|l| l.eq_ignore_ascii_case(&name)) { continue }
        let mut p = projectile_of_sprite(swf, &symbols, sprite, name);
        // (a clip of one frame that holds one clip of its own and nothing else: the clip inside
        // is its art, its timeline and labels the ones that move)
        if p.inner_sprite_id.is_none() && sprite.num_frames <= 1 {
            let placed: Vec<(u16, Option<swf::Matrix>)> = sprite.tags.iter().filter_map(|t| match t {
                swf::Tag::PlaceObject(po) => match &po.action { swf::PlaceObjectAction::Place(id) => Some((*id, po.matrix)), _ => None },
                _ => None,
            }).collect();
            let inner = match placed.as_slice() {
                [(id, m)] => swf.tags.iter().find_map(|t| match t { swf::Tag::DefineSprite(s) if s.id == *id && s.num_frames > 1 => Some((s, *m)), _ => None }),
                _ => None,
            };
            if let Some((child, m)) = inner {
                p.inner_sprite_id = Some(child.id);
                p.inner_sprite_name = Some(symbols.get(&child.id).cloned().unwrap_or_else(|| p.name.clone()));
                p.inner_frame_count = child.num_frames.max(1);
                p.inner_stance = m.map(|m| ImageLocalMatrix::from_abcd(m.a.to_f64(), m.b.to_f64(), m.c.to_f64(), m.d.to_f64(),
                    m.tx.get() as f64 / 20.0, m.ty.get() as f64 / 20.0)).unwrap_or_default();
                p.inner_labels = sprite_labels(swf, child.id);
            }
        }
        if p.inner_sprite_id.is_none() {
            p.inner_sprite_id = Some(sprite.id);
            p.inner_sprite_name = Some(p.name.clone());
            p.inner_frame_count = sprite.num_frames.max(1);
        }
        out.push(p);
    }
    out
}

/// Sort a package's linked clips into projectiles, effects and the fighter's picture, by what the
/// source states about each:
///
///   - a projectile's own timeline carries the `attack_idle` label, the state every projectile
///     declaration is keyed by
///   - the picture is the clip the fighter's stats name as its `thumbnail`
///   - an effect is a clip the code asks for by name (`named`), that is none of the above, not
///     the fighter's own art and not a clip holding a `stance` (an object with art of its own)
///
/// Nothing is read off how a clip's name is spelled, so a clip nobody asks for is not carried and
/// one named any way at all is.
///
/// Returns (projectiles, effects, head_sprite).
pub fn discover_projectiles_and_head_from_swf(
    swf: &swf::Swf<'_>,
    char_name: &str,
    declared_thumbnail: Option<&str>,
    named: &dyn Fn(&str) -> bool,
) -> Result<(Vec<DiscoveredProjectile>, Vec<DiscoveredEffect>, Option<DiscoveredHead>)> {
    // Build SymbolClass map: id → name
    let mut symbols: BTreeMap<u16, String> = BTreeMap::new();
    for tag in &swf.tags {
        if let swf::Tag::SymbolClass(links) = tag {
            for link in links {
                let name = link.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                if !name.is_empty() {
                    symbols.insert(link.id, name);
                }
            }
        }
    }

    // Pre-compute which IDs are bitmaps. The head sprite usually places a
    // mix of Shapes (outlines/backgrounds) and one Bitmap (the actual pixel
    // art portrait). We need to prefer the bitmap when scanning inner tags.
    let mut bitmap_ids: BTreeSet<u16> = BTreeSet::new();
    for tag in &swf.tags {
        match tag {
            swf::Tag::DefineBitsLossless(b) => { bitmap_ids.insert(b.id); }
            swf::Tag::DefineBitsJpeg2 { id, .. } | swf::Tag::DefineBits { id, .. } => { bitmap_ids.insert(*id); }
            swf::Tag::DefineBitsJpeg3(d) => { bitmap_ids.insert(d.id); }
            _ => {}
        }
    }

    // Scan DefineSprite tags
    let mut projectiles: Vec<DiscoveredProjectile> = Vec::new();
    let mut head: Option<DiscoveredHead> = None;
    // the fighter's own art, as its declaration names it
    let root_id = crate::sprite_parser::declared_root_sprite_id(swf, &symbols, &char_name.to_lowercase());
    // THE portrait is the clip the character's own stats name as its `thumbnail` -- what SSF2's
    // damage counter shows for it. Nothing is recognised here; the source said which clip it is,
    // and a package that names none has none. An EMPTY clip never counts.
    let candidates: Vec<&swf::Sprite> = swf.tags.iter()
        .filter_map(|t| if let swf::Tag::DefineSprite(sprite) = t { Some(sprite) } else { None })
        .filter(|sprite| symbols.get(&sprite.id).zip(declared_thumbnail).is_some_and(|(n, t)| t.eq_ignore_ascii_case(n)))
        .filter(|sprite| sprite.tags.iter().any(|t| matches!(t, swf::Tag::PlaceObject(_))))
        .collect();

    for sprite in candidates {
        let sprite_name = symbols.get(&sprite.id).cloned().unwrap_or_default();
        // Walk all inner PlaceObject tags. Prefer a placement whose target
        // is a Bitmap with a SymbolClass name — the actual portrait. Fall
        // back to any placement with a symbol name, then to anything.
        let mut best_bitmap: Option<(u16, String)> = None;
        let mut best_named: Option<(u16, String)> = None;
        let mut first_placement: Option<u16> = None;
        for stag in &sprite.tags {
            if let swf::Tag::PlaceObject(po) = stag {
                if let swf::PlaceObjectAction::Place(id) = &po.action {
                    if first_placement.is_none() { first_placement = Some(*id); }
                    let sym = symbols.get(id).cloned().unwrap_or_default();
                    if !sym.is_empty() {
                        if bitmap_ids.contains(id) && best_bitmap.is_none() {
                            best_bitmap = Some((*id, sym.clone()));
                        }
                        if best_named.is_none() {
                            best_named = Some((*id, sym));
                        }
                    }
                }
            }
        }
        let (image_shape_id, image_symbol) = match (best_bitmap, best_named, first_placement) {
            (Some((id, sym)), _, _) => (Some(id), Some(sym)),
            (None, Some((id, sym)), _) => (Some(id), Some(sym)),
            (None, None, Some(id)) => (Some(id), None),
            _ => (None, None),
        };

        // a portrait built out of bare SHAPES has no symbol on any placement; it is still the
        // portrait, and the compositing path is what turns it into one image.
        if image_symbol.is_some() || image_shape_id.is_some() {
            log::debug!("Head sprite '{}': resolved image symbol '{}' (id={:?})",
                sprite_name, image_symbol.as_deref().unwrap_or(""), image_shape_id);
            head = Some(DiscoveredHead {
                sprite_id: sprite.id,
                name: sprite_name,
                image_symbol,
                image_shape_id,
                placed: None,
            });
            break;
        }
    }

    // The remainder of the scan (projectile detection) walks the same
    // DefineSprite tags but doesn't depend on `head`.
    for tag in &swf.tags {
        if let swf::Tag::DefineSprite(sprite) = tag {
            let sprite_name = symbols.get(&sprite.id).cloned().unwrap_or_default();
            if sprite_name.is_empty() { continue; }

            // Check for projectile: has 'attack_idle' label
            let has_attack_idle = sprite.tags.iter().any(|t| {
                if let swf::Tag::FrameLabel(fl) = t {
                    fl.label.to_str_lossy(encoding_rs::WINDOWS_1252) == "attack_idle"
                } else {
                    false
                }
            });
            if !has_attack_idle { continue; }

            // Skip the root character sprite
            if Some(sprite.id) == root_id { continue; }

            projectiles.push(projectile_of_sprite(swf, &symbols, sprite, sprite_name));
        }
    }

    // ── Effects pass ────────────────────────────────────────────────────
    // A second walk picks up the linked clips the code asks for by name that aren't
    // projectiles, the character itself or its picture. Effects are
    // pure visual sprites (no `attack_idle`, no `stance`).
    //
    // We exclude BOTH the projectile root sprite IDs AND each projectile's
    // inner animation sprite IDs. The inner sprite is where the projectile
    // actually renders its frames (e.g. `deeFinalSmashProjectile` is the
    // inner sprite under `dee_finalsmash`'s `stance` PlaceObject). Without
    // this exclusion, those inner sprites get re-discovered here and
    // emitted as phantom effect entities — and their ids tend to
    // case-collide with the projectile entity's `<name>Projectile` id
    // (e.g. `deeFinalSmashProjectile` vs `deefinalsmashProjectile`),
    // which the editor rejects as a duplicate-id error when it normalizes
    // ids for cross-resource lookup.
    let mut projectile_ids: std::collections::BTreeSet<u16> =
        projectiles.iter().map(|p| p.sprite_id).collect();
    for p in &projectiles {
        if let Some(inner) = p.inner_sprite_id {
            projectile_ids.insert(inner);
        }
        for s in &p.states {
            projectile_ids.insert(s.inner_sprite_id);
        }
    }
    let head_id = head.as_ref().map(|h| h.sprite_id);
    let mut effects: Vec<DiscoveredEffect> = Vec::new();
    for tag in &swf.tags {
        if let swf::Tag::DefineSprite(sprite) = tag {
            let name = symbols.get(&sprite.id).cloned().unwrap_or_default();
            if name.is_empty() { continue; }
            // Auto-generated timeline classes — never effects.
            if document_class(&name) { continue; }
            // Already classified.
            if projectile_ids.contains(&sprite.id) { continue; }
            if Some(sprite.id) == head_id { continue; }
            // The character's own sprite — has a `stance` PlaceObject but
            // no `attack_idle` (which is why the projectile pass skipped
            // it).
            if Some(sprite.id) == root_id { continue; }
            // a clip no code asks for is shown by nothing here: the game's own screens use the
            // emblem and the cut-in a fighter declares, and art left in a library is only that
            if !named(&name) { continue; }
            // Also skip sprites that carry a `stance` PlaceObject — these
            // are sub-characters or sub-projectiles (rare but observed).
            let has_stance = sprite.tags.iter().any(|t| {
                if let swf::Tag::PlaceObject(po) = t {
                    po.name.as_ref()
                        .map(|n| n.to_str_lossy(encoding_rs::WINDOWS_1252) == "stance")
                        .unwrap_or(false)
                } else { false }
            });
            if has_stance { continue; }

            // Collect inner-sprite FrameLabel tags for the entity's
            // animation names. Same shape as projectile inner_labels.
            let mut inner_labels: Vec<(u16, String)> = Vec::new();
            let mut frame: u16 = 1;
            for t in &sprite.tags {
                match t {
                    swf::Tag::FrameLabel(fl) => {
                        let label = fl.label.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                        if !label.is_empty() { inner_labels.push((frame, label)); }
                    }
                    swf::Tag::ShowFrame => { frame += 1; }
                    _ => {}
                }
            }

            effects.push(DiscoveredEffect {
                sprite_id: sprite.id,
                name,
                frame_count: sprite.num_frames.max(1),
                inner_labels,
                inner_parts: Vec::new(),
            });
        }
    }

    Ok((projectiles, effects, head))
}

/// Composite a character's portrait clip into one image.
///
/// A portrait clip is a little scene, not a picture: it stacks pieces at different depths, scales
/// the character art down inside itself, nests other clips, and MASKS ranges of depths to windows
/// so only the head shows. Everything here comes from the clip -- the depth order, each piece's
/// own matrix, and the masks. A placement carrying a `clip_depth` masks the depths it covers,
/// which is how SWF states masking, so this needs no idea what it is looking at and a portrait
/// nobody has drawn yet composites the same way.
///
/// NOTHING RESAMPLES THE PIXELS. A costume recolors by matching colors EXACTLY, so a resampled
/// pixel is either an invented color the palette says nothing about or a neighbour's color in the
/// wrong place, and either way it survives the swap wearing the base art's color. The composite is
/// built at the resolution of its largest piece and the engine scales it into its frame at draw
/// time, after the swap, which is where a scale belongs.
///
/// With `apply_masks` the result is cropped to what the clip's windows frame -- the head the
/// damage counter shows. Without, it is the whole picture, which is what the character-select
/// screen shows.
pub fn composite_head(
    swf: &swf::Swf<'_>,
    head_sprite_id: u16,
    output_dir: &Path,
    char_name: &str,
    apply_masks: bool,
) -> Result<Option<(ExtractedImage, [f64; 3])>> {
    let ctx = ClipContext::new(swf);
    let Some(r) = ctx.render(head_sprite_id, 0) else { return Ok(None) };
    if std::env::var("PEPTIDE_HEAD_DEBUG").is_ok() {
        eprintln!("[head] canvas {}x{} origin ({:.1},{:.1}) scale {:.2} window {:?}",
            r.w, r.h, r.x, r.y, r.scale, r.window);
    }

    // Keep only what the clip's windows frame. Everything outside them is the rest of the picture.
    let window = r.window;
    // (and where the result's top-left is, in the render's pixels)
    let (canvas, cw, ch, at) = match (apply_masks, window) {
        (true, Some((x0, y0, x1, y1))) => {
            let cx0 = ((x0 - r.x).floor().max(0.0)) as u32;
            let cy0 = ((y0 - r.y).floor().max(0.0)) as u32;
            let cx1 = (((x1 - r.x).ceil()) as u32).min(r.w).max(cx0 + 1);
            let cy1 = (((y1 - r.y).ceil()) as u32).min(r.h).max(cy0 + 1);
            let (c, w, h) = crop(&r.rgba, r.w, cx0, cy0, cx1 - cx0, cy1 - cy0);
            (c, w, h, (r.x + cx0 as f64, r.y + cy0 as f64))
        }
        _ => (r.rgba, r.w, r.h, (r.x, r.y)),
    };

    // Keep the window's own margins. What sits where inside the frame is the source's framing,
    // and every character's window is about the same size (52x38 in nearly all of them), so
    // keeping it is what makes one character's head the same size as the next one's, the way
    // SSF2's counter shows them. Trimming to the art would scale each picture by how much of its
    // own window it happens to fill. With no window there is nothing to frame, so the whole
    // picture is trimmed to what was painted; an empty result means the clip drew nothing.
    let (canvas, cw, ch, at) = match window {
        Some(_) if apply_masks => (canvas, cw, ch, at),
        _ => {
            let Some((c, w, h, (x0, y0))) = trim_transparent(canvas, cw, ch) else { return Ok(None) };
            (c, w, h, (at.0 + x0 as f64, at.1 + y0 as f64))
        }
    };

    let sym = if apply_masks {
        format!("{char_name}_head_composite")
    } else {
        format!("{char_name}_head_full")
    };
    let filename = format!("{}.png", sanitize_name(&sym));
    let sprites_dir = output_dir.join("library/sprites");
    std::fs::create_dir_all(&sprites_dir)?;
    let mut batch = PngBatch::default();
    batch.push(sprites_dir.join(&filename), cw, ch, canvas)?;
    batch.flush()?;
    Ok(Some((ExtractedImage {
        bitmap_id: head_sprite_id,
        symbol_name: sym,
        width: cw,
        height: ch,
        png_path: format!("library/sprites/{filename}"),
        is_vector: true,
        linked: false,
    }, [at.0 / r.scale, at.1 / r.scale, r.scale])))
}

/// A rendered clip: its pixels, and where its top-left sits in the coordinates of whatever placed
/// it. `window` is the rectangle its masks frame, in those same coordinates.
struct Rendered {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    x: f64,
    y: f64,
    /// Pixels per unit of the clip's own coordinates. A clip is rendered at the resolution of its
    /// largest piece, so whoever places it has to divide by this to know how BIG it is.
    scale: f64,
    window: Option<(f64, f64, f64, f64)>,
}

/// One rasterised placement, already sized and positioned by its own matrix.
struct Piece { x: f64, y: f64, w: u32, h: u32, r: crate::vector_raster::Raster }

/// The definitions a clip draws from: shapes, bitmaps, and the other clips it nests.
struct ClipContext<'a> {
    shapes: BTreeMap<u16, std::borrow::Cow<'a, swf::Shape>>,
    sprites: BTreeMap<u16, &'a swf::Sprite<'a>>,
    bitmaps: BTreeMap<u16, (u32, u32, Vec<u8>)>,
}

/// How deep a clip may nest before this gives up. Portraits nest a level or two; the limit is
/// there so a clip that places itself can't spin.
const MAX_CLIP_DEPTH: u32 = 4;

impl<'a> ClipContext<'a> {
    fn new(swf: &'a swf::Swf<'a>) -> Self {
        let mut ctx = ClipContext {
            shapes: BTreeMap::new(), sprites: BTreeMap::new(), bitmaps: BTreeMap::new(),
        };
        let tables = jpeg_tables(swf);
        for tag in &swf.tags {
            match tag {
                swf::Tag::DefineShape(s) => { ctx.shapes.insert(s.id, std::borrow::Cow::Borrowed(s)); }
                swf::Tag::DefineMorphShape(m) => { ctx.shapes.insert(m.id, std::borrow::Cow::Owned(crate::morph::shape(m, 0))); }
                swf::Tag::DefineSprite(s) => { ctx.sprites.insert(s.id, s); }
                swf::Tag::DefineBitsLossless(b) => {
                    if let Ok(rgba) = decode_lossless(b) {
                        ctx.bitmaps.insert(b.id, (b.width as u32, b.height as u32, rgba));
                    }
                }
                // A picture can be stored any of the ways the format allows, and a clip that
                // places one we cannot read loses that piece silently -- which is how a portrait
                // ended up as its background plus whatever else was in the clip.
                t => if let Some(id) = jpeg_id(t) {
                    if let Ok(p) = decode_jpeg_tag(t, tables) { ctx.bitmaps.insert(id, p); }
                }
            }
        }
        ctx
    }

    /// One placed piece, at its own resolution: a bitmap, a shape, or a nested clip rendered the
    /// same way this one is.
    fn raster(&self, id: u16, depth: u32) -> Option<(crate::vector_raster::Raster, f64)> {
        if let Some((bw, bh, rgba)) = self.bitmaps.get(&id) {
            return Some((crate::vector_raster::Raster {
                width: *bw, height: *bh, rgba: rgba.clone(), origin_px: (0.0, 0.0),
            }, 1.0));
        }
        if let Some(shape) = self.shapes.get(&id) {
            let b = &shape.shape_bounds;
            let (bw, bh) = ((b.x_max.to_pixels() - b.x_min.to_pixels()).ceil().max(1.0),
                            (b.y_max.to_pixels() - b.y_min.to_pixels()).ceil().max(1.0));
            let painted = (bw <= 4096.0 && bh <= 4096.0)
                .then(|| crate::stage_parser::bitmap_fill_layers(shape, &self.bitmaps, bw as u32, bh as u32))
                .flatten()
                .map(|img| crate::vector_raster::Raster {
                    width: img.width(), height: img.height(), rgba: img.into_raw(),
                    origin_px: (b.x_min.to_pixels(), b.y_min.to_pixels()),
                });
            return painted.or_else(|| crate::vector_raster::rasterize_shape(
                &shape.shape_bounds, &shape.styles.fill_styles, &shape.styles.line_styles, &shape.shape))
                .map(|r| (r, 1.0));
        }
        if depth < MAX_CLIP_DEPTH && self.sprites.contains_key(&id) {
            // a nested clip is a picture too: render it, masks and all, and place the result
            let r = self.render(id, depth + 1)?;
            // its origin is stated in ITS pixels; the caller works in clip units
            return Some((crate::vector_raster::Raster {
                width: r.w, height: r.h, rgba: r.rgba,
                origin_px: (r.x / r.scale, r.y / r.scale),
            }, r.scale));
        }
        None
    }

    /// Render one clip's first frame: every piece it places, in depth order, through its masks.
    fn render(&self, sprite_id: u16, depth: u32) -> Option<Rendered> {
        let sprite = self.sprites.get(&sprite_id)?;

        // The picture is the clip's FIRST frame: everything placed before it shows at once.
        struct Placed { depth: u16, clip: Option<u16>, id: u16, mat: ImageLocalMatrix }
        let mut placed: Vec<Placed> = Vec::new();
        for stag in &sprite.tags {
            match stag {
                swf::Tag::PlaceObject(po) => {
                    if let swf::PlaceObjectAction::Place(id) = &po.action {
                        placed.push(Placed { depth: po.depth, clip: po.clip_depth, id: *id, mat: po_to_mat(po.as_ref()) });
                    }
                }
                swf::Tag::ShowFrame => break,
                _ => {}
            }
        }
        if placed.is_empty() { return None }
        placed.sort_by_key(|p| p.depth);

        // RESOLUTION. A clip usually places its art scaled DOWN inside itself (mario's picture
        // sits at 0.55), and baking that shrink in would be a resample. So the composite is built
        // at the resolution of its largest piece and every piece is drawn at its own pixels.
        // Capped so a huge picture can't blow the canvas up.
        let smallest = placed.iter()
            .filter(|p| p.clip.is_none())
            .map(|p| p.mat.a.abs().min(p.mat.d.abs()))
            .filter(|s| *s > 0.01)
            .fold(1.0f64, f64::min);
        let factor = (1.0 / smallest).clamp(1.0, 4.0);

        let piece = |id: u16, mat: &ImageLocalMatrix| -> Option<Piece> {
            let (r, own) = self.raster(id, depth)?;
            // `own` is the piece's own pixels per unit (1 for a shape or a bitmap, more for a
            // nested clip rendered at its art's resolution), so the placement's scale is applied
            // in UNITS and the result converted back to this clip's pixels.
            let (sx, sy) = (mat.a.abs().max(1e-6) * factor / own, mat.d.abs().max(1e-6) * factor / own);
            let (w, h) = (((r.width as f64) * sx).round().max(1.0) as u32,
                          ((r.height as f64) * sy).round().max(1.0) as u32);
            Some(Piece {
                x: (mat.tx + r.origin_px.0 * mat.a.abs()) * factor,
                y: (mat.ty + r.origin_px.1 * mat.d.abs()) * factor,
                w, h, r,
            })
        };

        // A placement carrying a clip_depth paints nothing of its own: it is a window over the
        // depths it covers, and only what falls inside it survives.
        let mut masks: Vec<(u16, u16, Piece)> = Vec::new();
        let mut drawn: Vec<(u16, Piece)> = Vec::new();
        for p in &placed {
            let Some(pc) = piece(p.id, &p.mat) else { continue };
            match p.clip {
                Some(to) => masks.push((p.depth, to, pc)),
                None => drawn.push((p.depth, pc)),
            }
        }
        if drawn.is_empty() { return None }
        if std::env::var("PEPTIDE_HEAD_DEBUG").is_ok() {
            for (d, p) in &drawn {
                eprintln!("[piece] depth={d} at ({:.1},{:.1}) size {}x{} (raster {}x{})",
                    p.x, p.y, p.w, p.h, p.r.width, p.r.height);
            }
            for (f, t, m) in &masks {
                eprintln!("[mask ] depths {f}..{t} at ({:.1},{:.1}) size {}x{}", m.x, m.y, m.w, m.h);
            }
        }

        let min_x = drawn.iter().map(|(_, p)| p.x).fold(f64::INFINITY, f64::min).floor();
        let min_y = drawn.iter().map(|(_, p)| p.y).fold(f64::INFINITY, f64::min).floor();
        let max_x = drawn.iter().map(|(_, p)| p.x + p.w as f64).fold(f64::NEG_INFINITY, f64::max).ceil();
        let max_y = drawn.iter().map(|(_, p)| p.y + p.h as f64).fold(f64::NEG_INFINITY, f64::max).ceil();
        let (cw, ch) = ((max_x - min_x) as u32, (max_y - min_y) as u32);
        if cw == 0 || ch == 0 || cw > 4096 || ch > 4096 { return None }

        let mut canvas = vec![0u8; (cw as usize) * (ch as usize) * 4];
        for (d, p) in &drawn {
            // every window covering this depth has to let the pixel through
            let covering: Vec<(&Piece, f64)> = masks.iter()
                .filter(|(from, to, _)| d > from && d <= to)
                .map(|(_, _, m)| (m, peak_alpha(&m.r)))
                .collect();
            for dy in 0..p.h {
                for dx in 0..p.w {
                    let (tx, ty) = ((p.x - min_x).round() as i64 + dx as i64,
                                    (p.y - min_y).round() as i64 + dy as i64);
                    if tx < 0 || ty < 0 || tx >= cw as i64 || ty >= ch as i64 { continue }
                    let si = sample_index(&p.r, dx, dy, p.w, p.h);
                    let mut sa = p.r.rgba[si + 3] as f64 / 255.0;
                    for (m, peak) in &covering {
                        sa *= mask_alpha_at(m, *peak, tx as f64 + min_x, ty as f64 + min_y);
                        if sa <= 0.0 { break }
                    }
                    if sa <= 0.0 { continue }
                    let di = ((ty as u32 * cw + tx as u32) * 4) as usize;
                    // straight-alpha source-over: dividing by the result alpha is what keeps a
                    // half-covered pixel its own COLOR instead of a darkened blend toward nothing
                    let da = canvas[di + 3] as f64 / 255.0;
                    let oa = sa + da * (1.0 - sa);
                    if oa > 0.0 {
                        for k in 0..3 {
                            let sc = p.r.rgba[si + k] as f64;
                            let dc = canvas[di + k] as f64;
                            canvas[di + k] = ((sc * sa + dc * da * (1.0 - sa)) / oa)
                                .round().clamp(0.0, 255.0) as u8;
                        }
                    }
                    canvas[di + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }

        // What the windows frame, in this clip's own coordinates.
        let window = masks.iter().fold(None, |acc: Option<(f64, f64, f64, f64)>, (_, _, m)| {
            let r = (m.x, m.y, m.x + m.w as f64, m.y + m.h as f64);
            Some(match acc {
                Some(w) => (w.0.min(r.0), w.1.min(r.1), w.2.max(r.2), w.3.max(r.3)),
                None => r,
            })
        });

        Some(Rendered { rgba: canvas, w: cw, h: ch, x: min_x, y: min_y, scale: factor, window })
    }
}

/// Nearest source pixel for a destination pixel of a scaled piece: a placement scaled by its
/// matrix lands at the size it is placed at, with its colors untouched (which keeps a costume's
/// exact-color matching working).
fn sample_index(r: &crate::vector_raster::Raster, dx: u32, dy: u32, w: u32, h: u32) -> usize {
    let sx = (((dx as f64 + 0.5) * r.width as f64 / w as f64) as u32).min(r.width - 1);
    let sy = (((dy as f64 + 0.5) * r.height as f64 / h as f64) as u32).min(r.height - 1);
    ((sy * r.width + sx) * 4) as usize
}

/// How much of a pixel a window lets through, at a point in the clip's own coordinates.
///
/// A mask masks by its SHAPE, not by how opaque it was drawn: a window painted at 62% alpha still
/// shows what is under it at full strength. So coverage is measured against the mask's own peak
/// alpha, and read smoothly, which keeps a curved window's edge from stair-stepping. Interpolating
/// alpha is safe where interpolating color would not be: a costume matches colors exactly, and
/// these pixels keep the color the art gave them.
fn mask_alpha_at(m: &Piece, peak: f64, x: f64, y: f64) -> f64 {
    let (lx, ly) = (x - m.x, y - m.y);
    if lx < 0.0 || ly < 0.0 || lx >= m.w as f64 || ly >= m.h as f64 || peak <= 0.0 { return 0.0 }
    let (fx, fy) = (lx * m.r.width as f64 / m.w as f64 - 0.5,
                    ly * m.r.height as f64 / m.h as f64 - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let a_at = |px: f64, py: f64| -> f64 {
        let cx = (px.max(0.0) as u32).min(m.r.width - 1);
        let cy = (py.max(0.0) as u32).min(m.r.height - 1);
        m.r.rgba[((cy * m.r.width + cx) * 4 + 3) as usize] as f64
    };
    let top = a_at(x0, y0) * (1.0 - tx) + a_at(x0 + 1.0, y0) * tx;
    let bot = a_at(x0, y0 + 1.0) * (1.0 - tx) + a_at(x0 + 1.0, y0 + 1.0) * tx;
    ((top * (1.0 - ty) + bot * ty) / peak).min(1.0)
}

/// The most opaque pixel in a raster, as a 0-255 value.
fn peak_alpha(r: &crate::vector_raster::Raster) -> f64 {
    r.rgba.as_chunks::<4>().0.iter().map(|px| px[3]).max().unwrap_or(0) as f64
}

/// A rectangle of an RGBA image.
fn crop(rgba: &[u8], w: u32, x: u32, y: u32, cw: u32, ch: u32) -> (Vec<u8>, u32, u32) {
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for row in 0..ch {
        let src = (((y + row) * w + x) * 4) as usize;
        let dst = ((row * cw) * 4) as usize;
        out[dst..dst + (cw as usize) * 4].copy_from_slice(&rgba[src..src + (cw as usize) * 4]);
    }
    (out, cw, ch)
}

/// Drop fully transparent rows and columns from the edges. `None` when nothing was painted.
fn trim_transparent(rgba: Vec<u8>, w: u32, h: u32) -> Option<(Vec<u8>, u32, u32, (u32, u32))> {
    let at = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize];
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
    for y in 0..h {
        for x in 0..w {
            if at(x, y) != 0 {
                x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 || y1 < y0 { return None }
    let (nw, nh) = (x1 - x0 + 1, y1 - y0 + 1);
    if (nw, nh) == (w, h) { return Some((rgba, w, h, (0, 0))) }
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        let src = (((y + y0) * w + x0) * 4) as usize;
        let dst = ((y * nw) * 4) as usize;
        out[dst..dst + (nw as usize) * 4].copy_from_slice(&rgba[src..src + (nw as usize) * 4]);
    }
    Some((out, nw, nh, (x0, y0)))
}

thread_local! {
    /// each projectile drawn with a clip borrowed from another package, by its name: that package
    /// (its code and its declarations are there, not in the borrower's)
    static BORROWED: std::cell::RefCell<std::collections::BTreeMap<String, std::rc::Rc<Vec<u8>>>> = Default::default();
}

/// a new conversion has borrowed nothing: a fighter converted after one that borrowed from it draws
/// with its own
pub fn forget_borrowed() { BORROWED.with(|b| b.borrow_mut().clear()); }

pub fn note_borrowed(name: &str, bytes: &[u8]) {
    BORROWED.with(|b| {
        let mut b = b.borrow_mut();
        let shared = b.values().find(|v| v.as_slice() == bytes).cloned().unwrap_or_else(|| std::rc::Rc::new(bytes.to_vec()));
        b.insert(crate::projectile_gen::projectile_content_id(name), shared);
    });
}

/// The package a projectile's clip was borrowed from, by the projectile's content id, where it was
pub fn borrowed_package(name: &str) -> Option<std::rc::Rc<Vec<u8>>> {
    BORROWED.with(|b| b.borrow().get(&crate::projectile_gen::projectile_content_id(name)).cloned())
}
/// The projectiles of a list drawn with a clip borrowed from a package that declares a fighter, taken
/// off it: their names
pub fn fighters_own(list: &mut Vec<DiscoveredProjectile>) -> Vec<String> {
    let mut asked: Vec<(std::rc::Rc<Vec<u8>>, bool)> = Vec::new();
    let mut theirs = Vec::new();
    list.retain(|p| {
        let Some(bytes) = borrowed_package(&p.name) else { return true };
        let fighter = asked.iter().find(|(b, _)| std::rc::Rc::ptr_eq(b, &bytes)).map(|(_, f)| *f).unwrap_or_else(|| {
            let f = crate::model::SourceModel::read(&bytes).is_ok_and(|m| !m.fighters().is_empty());
            asked.push((bytes, f));
            f
        });
        if fighter { theirs.push(p.name.clone()); }
        !fighter
    });
    theirs
}

thread_local! {
    /// a class asked for by name whose stated clip its own package does not carry: by the wanted
    /// id, the class, the clip's linkage, and the package the class is in
    static ELSEWHERE: std::cell::RefCell<BTreeMap<String, (String, String, Vec<u8>)>> = Default::default();
}

/// A PROJECTILE A CHARACTER SPAWNS THAT ITS OWN FILE DOES NOT CARRY. The game keeps shared
/// packages loaded and a clip resolves out of them exactly as a class does, which is how a
/// fighter can spawn something it never ships: chibirobo fires a blaster and carries no such
/// clip at all, so the shot came out of a reference to nothing.
///
/// Same walk the shared sounds take: the packages the game keeps loaded, then every package
/// beside it, then the game's own movie last, stopping as soon as nothing is still wanted.
pub fn pull_shared_projectiles(
    want: &mut BTreeSet<String>,
    beside: Option<&std::path::Path>,
) -> Vec<DiscoveredProjectile> {
    let mut got: Vec<DiscoveredProjectile> = Vec::new();
    if want.is_empty() { return got }

    // Discovery is scoped to the character whose file it is walking, and a shared package has
    // no such root, so it cannot be asked "find chibirobo's clips" here. What it CAN be asked is
    // "find this clip", so the package's own symbol names are matched against what is wanted,
    // folded the same way a spawn is, and the clip that answers is scoped to itself.
    // Discovery is scoped to whoever owns the clips it is walking, so a package is asked under
    // every scope it could answer to: its own name, which is how a CHARACTER package finds the
    // clips it ships, and the names of any symbols that answer to what is wanted, which is how
    // a shared asset package finds a loose one. kirby's copy abilities need the first: falco's
    // laser is falco's clip, in falco's file, and only falco's scope finds it there.
    fn take(
        bytes: &[u8], from: &str, package_id: &str,
        want: &mut BTreeSet<String>, got: &mut Vec<DiscoveredProjectile>,
    ) {
        let Ok(buf) = swf::decompress_swf(bytes) else { return };
        let Ok(parsed) = crate::morph::read(&buf) else { return };
        let abcs = crate::projectile_gen::parse_abcs(&parsed);
        // WHAT THE PACKAGE CALLS ITSELF, said by the package. Searching one means searching it
        // under the name whoever owns its clips answers to, and the file is not obliged to be
        // called that: the game keeps its fighters in numbered archives, so a package holding
        // one is searched under a number and finds nothing of it. The package states the name
        // itself, in the class that holds the fighter's own stats.
        let mut scopes: Vec<String> = Vec::new();
        for abc in &abcs {
            for c in &abc.classes {
                let Some(stem) = c.name.strip_suffix("Ext") else { continue };
                if stem.is_empty() || c.name == "SSF2CharacterExt" { continue }
                // (as the class spells it, and lowercased: the package's clips may answer to
                // either, `IsaacExt` holding the stats of the clips `isaac` names)
                for n in [stem.to_string(), stem.to_lowercase()] {
                    if !scopes.contains(&n) { scopes.push(n) }
                }
            }
        }
        let from_file = package_id.trim_end_matches(".ssf").to_string();
        if !from_file.is_empty() && !scopes.contains(&from_file) { scopes.push(from_file); }
        for tag in &parsed.tags {
            if let swf::Tag::SymbolClass(links) = tag {
                for link in links {
                    let n = link.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                    if !n.is_empty()
                        && want.contains(&crate::projectile_gen::projectile_content_id(&n))
                        && !scopes.contains(&n)
                    {
                        scopes.push(n);
                    }
                }
            }
        }
        // everything this package draws with, kept whether it was asked for or not: a name is
        // often fired through a DIFFERENT clip, and which one is stated by the package's own
        // table further down.
        let mut seen: Vec<DiscoveredProjectile> = Vec::new();
        for scope in &scopes {
            let Ok((found, _, _)) =
                discover_projectiles_and_head_from_swf(&parsed, scope, None, &|_| false) else { continue };
            let mut mine: Vec<DiscoveredProjectile> = Vec::new();
            for p in found {
                let id = crate::projectile_gen::projectile_content_id(&p.name);
                if want.remove(&id) { mine.push(p.clone()); }
                if !seen.iter().any(|q| q.name == p.name) { seen.push(p); }
            }
            if !mine.is_empty() {
                log::info!("{} projectile(s) came across from {from}", mine.len());
                for p in &mine { note_borrowed(&p.name, bytes); }
                got.extend(mine);
            }
        }
        // a clip bound to a class the code makes by that class (an enemy a list hands out):
        // found by its linkage whatever its labels, as the source names it. a fighter package's
        // own fighter (the clip its stats class is named for) is never another's object
        let own_fighters: Vec<String> = abcs.iter().flat_map(|a| a.classes.iter())
            .filter_map(|c| c.name.strip_suffix("Ext").filter(|s| !s.is_empty() && c.name != "SSF2CharacterExt").map(|s| s.to_ascii_lowercase()))
            .collect();
        let linked: Vec<String> = parsed.tags.iter().filter_map(|t| if let swf::Tag::SymbolClass(l) = t { Some(l) } else { None })
            .flatten()
            .map(|l| l.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string())
            .filter(|n| !n.is_empty() && want.contains(&crate::projectile_gen::projectile_content_id(n)))
            .filter(|n| !own_fighters.contains(&n.to_ascii_lowercase()))
            .collect();
        // (a class of this package wanted by its name: the clip its own stats name as its art)
        let mut mine: Vec<DiscoveredProjectile> = Vec::new();
        for id in want.iter().cloned().collect::<Vec<_>>() {
            let Some((abc, class)) = abcs.iter().find_map(|abc| abc.classes.iter()
                .find(|c| crate::projectile_gen::projectile_content_id(c.name.rsplit(['.', ':']).next().unwrap_or(&c.name)) == id)
                .map(|c| (abc, c.name.rsplit(['.', ':']).next().unwrap_or(&c.name).to_string()))) else { continue };
            let Some(link) = crate::abc_parser::extract_own_linkage_for(abc, &class) else { continue };
            if let Some(mut p) = discover_projectiles_by_linkage(&parsed, std::slice::from_ref(&link)).into_iter().next() {
                p.name = class;
                want.remove(&id);
                mine.push(p);
            } else {
                // (its clip lives in another package: looked for there by the linkage it states)
                ELSEWHERE.with(|e| { e.borrow_mut().insert(id.clone(), (class.clone(), link.clone(), bytes.to_vec())); });
            }
        }
        // (a shot a class of this package declares it fires, `getProjectileStats`: the clip that
        // declaration names, under the name it is fired by)
        if !want.is_empty() {
            for abc in &abcs {
                for c in &abc.classes {
                    let class = c.name.rsplit(['.', ':']).next().unwrap_or(&c.name).to_string();
                    for (name, decl) in crate::abc_parser::extract_projectiles_for(abc, &class) {
                        let id = crate::projectile_gen::projectile_content_id(&name);
                        if !want.contains(&id) { continue }
                        let Some(link) = decl.names.get("linkage_id") else { continue };
                        if let Some(mut p) = discover_projectiles_by_linkage(&parsed, std::slice::from_ref(link)).into_iter().next() {
                            p.name = name.clone();
                            want.remove(&id);
                            mine.push(p);
                        }
                    }
                }
            }
        }
        if !mine.is_empty() {
            log::info!("{} class(es) asked for by name came across from {from}, each on the clip it declares", mine.len());
            for p in &mine { note_borrowed(&p.name, bytes); }
            got.extend(mine);
        }
        let linked: Vec<String> = linked.into_iter().filter(|n| want.contains(&crate::projectile_gen::projectile_content_id(n))).collect();
        if !linked.is_empty() {
            let mut mine = Vec::new();
            for p in discover_projectiles_by_linkage(&parsed, &linked) {
                if want.remove(&crate::projectile_gen::projectile_content_id(&p.name)) { mine.push(p); }
            }
            if !mine.is_empty() {
                log::info!("{} clip(s) bound to the classes asked for came across from {from}", mine.len());
                for p in &mine { note_borrowed(&p.name, bytes); }
                got.extend(mine);
            }
        }
        // nothing left to answer, or nothing here that could answer it: reading a package's
        // table means walking its whole class graph, which is not worth doing for a package that
        // draws none of the clips in question
        if want.is_empty() || seen.is_empty() { return }
        // WHAT A FIRED NAME DRAWS WITH, said by the package that owns the clip. A fighter's own
        // file is already read this way: its table gives every name it fires a `linkage_id`, and
        // a name that is not a clip is resolved through it. Borrowing from another package needs
        // the same reading of THAT package -- luigi fires `luigi_fireball` and ships
        // `luigi_fireball_wrapper`, and only luigi's table says so, so whoever borrows the
        // fireball without reading it finds a clip of the wrong name and moves on. That is
        // every copy ability a fighter has of another's move.
        let mut table: std::collections::BTreeMap<String, crate::abc_parser::ProjectileData> =
            Default::default();
        // read under every name the package answers to: the one it gave for itself, and the one
        // its file is called, which for a folder of source files are usually the same
        for abc in &abcs {
            for scope in &scopes {
                if let Ok(ex) = crate::declared::outside(|| crate::abc_parser::extract_character_with_timeline(
                    abc, scope, &Default::default(), &Default::default(), &Default::default())) {
                    for (k, v) in ex.projectiles { table.entry(k).or_insert(v); }
                }
            }
        }
        if table.is_empty() { return }
        let folded = |s: &str| crate::projectile_gen::projectile_content_id(s);
        let mut through_table: Vec<DiscoveredProjectile> = Vec::new();
        for id in want.iter().cloned().collect::<Vec<_>>() {
            let Some(link) = table.iter().find(|(k, _)| folded(k) == id)
                .and_then(|(_, d)| d.names.get("linkage_id"))
            else { continue };
            let link_id = folded(link);
            // (a clip the package's own scopes did not walk to is found by its linkage, as the
            // package's own conversion finds it)
            let Some(src) = seen.iter().find(|p| folded(&p.name) == link_id).cloned()
                .or_else(|| discover_projectiles_by_linkage(&parsed, std::slice::from_ref(link)).into_iter().next())
            else { continue };
            // named as the borrower fires it, drawn with the clip the owner says it draws with
            let mut copy = src;
            copy.name = id.trim_end_matches("Projectile").to_string();
            log::info!("'{link}' is what {from} draws '{id}' with, its own table says so");
            note_borrowed(&copy.name, bytes);
            want.remove(&id);
            through_table.push(copy);
        }
        if !through_table.is_empty() {
            log::info!("{} projectile(s) came across from {from} through its own table",
                through_table.len());
            got.extend(through_table);
        }
    }

    // THE FILES BESIDE THE ONE BEING CONVERTED, first because they are the ones the user chose.
    // The game keeps its fighters in numbered archives and splits a fighter's clips from the
    // code that names them, so a package there can hold a clip and say nothing about which name
    // fires it. A folder of source files is one file per fighter, clips and table together, and
    // that is what answers a copy ability. The two are not the same set either -- a fighter the
    // game has and the folder does not is still reachable below.
    // (the files the user picked for it come first: they were picked for what is wanted)
    for (name, swf) in crate::shared_packages::picked() {
        if want.is_empty() { break }
        take(&swf, &format!("the '{name}' package picked for it"), &name, want, &mut got);
    }
    if let Some(dir) = beside {
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir).into_iter().flatten()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "ssf" || e == "swf"))
            .collect();
        files.sort();
        for f in files {
            if want.is_empty() { break }
            let Ok(raw) = std::fs::read(&f) else { continue };
            let Some(name) = f.file_name().and_then(|n| n.to_str()) else { continue };
            let swf = crate::ssf::decompress(&raw).unwrap_or(raw);
            let was = want.len();
            take(&swf, &format!("the '{name}' package beside it"), name, want, &mut got);
            if want.len() < was { crate::shared_packages::note_neighbour(&f); }
        }
    }
    // a fighter converted from the installed game sits IN the data directory, so the walk
    // above has already asked every package below, each with all it could answer still wanted
    let walked_data = beside.is_some_and(crate::shared_packages::is_data_dir);
    if !walked_data {
        for (id, swf) in crate::shared_packages::every_package() {
            if want.is_empty() { break }
            let was = want.len();
            take(&swf, &format!("the shared '{id}' package"), &id, want, &mut got);
            if want.len() < was { crate::shared_packages::note_shared(&id); }
        }
        if !want.is_empty() {
            for (id, swf) in crate::shared_packages::all_data_packages() {
                if want.is_empty() { break }
                let was = want.len();
                take(&swf, &format!("the '{id}' package"), &id, want, &mut got);
                if want.len() < was { crate::shared_packages::note_shared(&id); }
            }
        }
    }
    if !want.is_empty() {
        if let Some(movie) = crate::shared_packages::game_movie() {
            let was = want.len();
            take(movie, "the game's own movie", "", want, &mut got);
            if want.len() < was { crate::shared_packages::note_shared(""); }
        }
    }
    // a class whose stated clip is another package's: that clip, wherever the game keeps it, run
    // by the class (its code is noted as the class's package, its pictures as the clip's)
    let elsewhere: Vec<(String, (String, String, Vec<u8>))> = ELSEWHERE.with(|e| std::mem::take(&mut *e.borrow_mut())).into_iter()
        .filter(|(id, _)| want.contains(id)).collect();
    if !elsewhere.is_empty() {
        let packages: Vec<(String, Vec<u8>)> = crate::shared_packages::every_package().chain(crate::shared_packages::all_data_packages()).collect();
        for (id, (class, link, _)) in elsewhere {
            for (pid, bytes) in &packages {
                let Ok(buf) = swf::decompress_swf(&bytes[..]) else { continue };
                let Ok(parsed) = crate::morph::read(&buf) else { continue };
                if let Some(mut p) = discover_projectiles_by_linkage(&parsed, std::slice::from_ref(&link)).into_iter().next() {
                    log::info!("'{class}' draws with '{link}', which came across from the '{pid}' package");
                    p.name = class.clone();
                    crate::shared_packages::note_shared(pid);
                    note_borrowed(&p.name, bytes);
                    want.remove(&id);
                    got.push(p);
                    break;
                }
            }
        }
    }
    got
}

/// a picture as the source's screen (or add) blend draws it over whatever is under it: each pixel's
/// colour carried by an alpha of its brightest channel, so drawn plainly it lightens what is under
/// it as screen does (`under * (1 - c) + c`, exact for a grey pixel). this engine draws with no
/// blend of its own, so a clip its code sets one on is drawn from this copy, written beside the
/// original as `<symbol>_screen`. the copy's symbol, where the original is one of the conversion's
pub fn screen_variant(char_dir: &Path, img_result: &ImageExtractionResult, symbol: &str) -> Option<String> {
    let img = img_result.images.values().find(|i| i.symbol_name == symbol)?;
    screen_variant_of(&char_dir.join(&img.png_path), symbol)
}
/// `screen_variant` of a picture the project holds at `src`, named `symbol`
pub fn screen_variant_of(src: &Path, symbol: &str) -> Option<String> {
    let src = src.to_path_buf();
    let name = format!("{symbol}_screen");
    let dst = src.with_file_name(format!("{name}.png"));
    if !dst.exists() {
        let mut rgba = image::open(&src).ok()?.to_rgba8();
        for p in rgba.pixels_mut() {
            let a = p[3] as f64 / 255.0;
            let (r, g, b) = (p[0] as f64 / 255.0 * a, p[1] as f64 / 255.0 * a, p[2] as f64 / 255.0 * a);
            let m = r.max(g).max(b);
            if m <= 0.0 { *p = image::Rgba([0, 0, 0, 0]); continue }
            *p = image::Rgba([(r / m * 255.0).round() as u8, (g / m * 255.0).round() as u8, (b / m * 255.0).round() as u8, (m * 255.0).round() as u8]);
        }
        rgba.save(&dst).ok()?;
        let meta = serde_json::json!({ "export": false, "guid": crate::uuid_gen::image_meta_guid(&name), "id": "", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2 });
        std::fs::write(dst.with_file_name(format!("{name}.png.meta")), serde_json::to_string_pretty(&meta).ok()?).ok()?;
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(action: swf::PlaceObjectAction, depth: u16, at: Option<(f64, f64)>, name: Option<&'static str>) -> swf::Tag<'static> {
        swf::Tag::PlaceObject(Box::new(swf::PlaceObject {
            version: 2, action, depth,
            matrix: at.map(|(x, y)| swf::Matrix::translate(swf::Twips::from_pixels(x), swf::Twips::from_pixels(y))),
            color_transform: None, ratio: None, name: name.map(swf::SwfStr::from_utf8_str), clip_depth: None, class_name: None,
            filters: None, background_color: None, blend_mode: None, clip_actions: None,
            has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None,
        }))
    }

    fn clip(id: u16, tags: Vec<swf::Tag<'static>>) -> swf::Tag<'static> {
        let num_frames = tags.iter().filter(|t| matches!(t, swf::Tag::ShowFrame)).count() as u16;
        swf::Tag::DefineSprite(swf::Sprite { id, num_frames, tags })
    }

    fn package(tags: Vec<swf::Tag<'static>>) -> swf::Swf<'static> {
        swf::Swf { header: swf::HeaderExt::default_with_swf_version(15), tags }
    }

    /// an extraction holding a drawn shape for each of `ids`, its picture named `p<id>`
    fn pictures(ids: &[u16]) -> ImageExtractionResult {
        ImageExtractionResult {
            images: ids.iter().map(|&id| (id, ExtractedImage {
                bitmap_id: id, symbol_name: format!("p{id}"), width: 4, height: 4,
                png_path: format!("library/sprites/p{id}.png"), is_vector: true, linked: false,
            })).collect(),
            shape_to_bitmap: ids.iter().map(|&id| (id, id)).collect(),
            shape_pivot: BTreeMap::new(), shape_fill_scale: BTreeMap::new(), anim_images: BTreeMap::new(),
            own_clocks: BTreeMap::new(), char_dir: std::path::PathBuf::new(),
        }
    }

    /// each frame's parts: the picture and where it lands
    fn drawn(swf: &swf::Swf, clip: u16, img: &ImageExtractionResult, skip: &[String]) -> Vec<Vec<(String, f64, f64)>> {
        extract_projectile_frame_images_from_swf_skipping(swf, "x", clip, img, skip).unwrap()
            .parts.iter().map(|f| f.iter().map(|p| (p.sym.clone(), p.mat.tx, p.mat.ty)).collect()).collect()
    }

    #[test]
    fn a_projectiles_clip_draws_the_clips_inside_it_as_the_format_keeps_each_depth() {
        use swf::PlaceObjectAction::{Place, Replace};
        // the clip inside swaps its picture on its second frame and restates no matrix
        let swf = package(vec![
            clip(11, vec![place(Place(1), 1, Some((3.0, 0.0)), None), swf::Tag::ShowFrame, place(Replace(2), 1, None, None), swf::Tag::ShowFrame]),
            clip(10, vec![place(Place(11), 1, Some((5.0, 0.0)), None), place(Place(1), 2, Some((0.0, 7.0)), Some("arm")), swf::Tag::ShowFrame, swf::Tag::ShowFrame]),
        ]);
        let img = pictures(&[1, 2]);
        assert_eq!(drawn(&swf, 10, &img, &[]), vec![
            vec![("p1".to_string(), 8.0, 0.0), ("p1".to_string(), 0.0, 7.0)],
            vec![("p2".to_string(), 8.0, 0.0), ("p1".to_string(), 0.0, 7.0)],
        ]);
        // a child left out by name is drawn on no frame
        assert_eq!(drawn(&swf, 10, &img, &["arm".to_string()]), vec![vec![("p1".to_string(), 8.0, 0.0)], vec![("p2".to_string(), 8.0, 0.0)]]);
    }

    fn linked(links: &[(u16, &'static str)]) -> swf::Tag<'static> {
        swf::Tag::SymbolClass(links.iter().map(|&(id, name)| swf::SymbolClassLink { id, class_name: swf::SwfStr::from_utf8_str(name) }).collect())
    }

    /// a square shape of one flat colour
    fn square(id: u16, colour: swf::Color) -> swf::Tag<'static> {
        let bounds = swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(4.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(4.0) };
        swf::Tag::DefineShape(Box::new(swf::Shape {
            version: 1, id, shape_bounds: bounds, edge_bounds: bounds, flags: swf::ShapeFlag::empty(),
            styles: swf::ShapeStyles { fill_styles: vec![swf::FillStyle::Color(colour)], line_styles: Vec::new() },
            shape: Vec::new(),
        }))
    }

    fn label(name: &'static str) -> swf::Tag<'static> {
        swf::Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str(name), is_anchor: false })
    }

    #[test]
    fn a_clip_is_an_effect_when_the_code_asks_for_it_whatever_it_is_called() {
        use swf::PlaceObjectAction::Place;
        let drawn = |id: u16| clip(id, vec![place(Place(1), 1, None, None), swf::Tag::ShowFrame]);
        let swf = package(vec![
            square(1, swf::Color { r: 9, g: 9, b: 9, a: 255 }),
            drawn(10), drawn(11), drawn(12), drawn(13), drawn(14), drawn(15), drawn(17),
            // a projectile: its timeline carries the state its declaration is keyed by
            clip(16, vec![label("attack_idle"), place(Place(17), 1, None, Some("stance")), swf::Tag::ShowFrame]),
            linked(&[(10, "bolt_fs_cutin"), (11, "sparkle"), (12, "smoke_trail"), (13, "bolt_head"), (14, "crest_icon"), (15, "left_in_the_library"), (16, "shot")]),
        ]);
        let asked = ["bolt_fs_cutin", "sparkle", "smoke_trail", "bolt_head", "shot"];
        let (shots, effects, head) = discover_projectiles_and_head_from_swf(&swf, "bolt", None, &|n| asked.contains(&n)).unwrap();
        let names = |v: &[DiscoveredEffect]| v.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(shots.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["shot"]);
        // every clip asked for, none left out for a word in its name; nothing nobody asks for
        assert_eq!(names(&effects), ["bolt_fs_cutin", "sparkle", "smoke_trail", "bolt_head"]);
        // no picture is declared, so none is picked by how a clip is named
        assert!(head.is_none(), "{head:?}");
    }

    #[test]
    fn the_picture_is_the_clip_the_stats_name_whatever_it_is_called() {
        use swf::PlaceObjectAction::Place;
        let drawn = |id: u16| clip(id, vec![place(Place(1), 1, None, None), swf::Tag::ShowFrame]);
        let swf = package(vec![
            square(1, swf::Color { r: 9, g: 9, b: 9, a: 255 }),
            drawn(10), drawn(11),
            linked(&[(10, "bolt_head"), (11, "fs_trail_portrait")]),
        ]);
        let (_, effects, head) = discover_projectiles_and_head_from_swf(&swf, "bolt", Some("fs_trail_portrait"), &|_| true).unwrap();
        assert_eq!(head.map(|h| h.name), Some("fs_trail_portrait".to_string()));
        assert_eq!(effects.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["bolt_head"]);
    }

    #[test]
    fn a_clear_shape_and_a_clip_of_nothing_else_paint_nothing() {
        use swf::PlaceObjectAction::Place;
        let swf = package(vec![
            square(1, swf::Color { r: 0x95, g: 0x66, b: 0x26, a: 0 }),
            square(2, swf::Color { r: 0x95, g: 0x66, b: 0x26, a: 1 }),
            clip(3, vec![place(Place(1), 1, None, None), swf::Tag::ShowFrame]),
            clip(4, vec![place(Place(1), 1, None, None), swf::Tag::ShowFrame, place(Place(2), 2, None, None), swf::Tag::ShowFrame]),
            clip(5, vec![place(Place(3), 1, None, None), swf::Tag::ShowFrame]),
            clip(6, vec![swf::Tag::ShowFrame]),
        ]);
        assert_eq!(draws_nothing(&swf), BTreeSet::from([1, 3, 5, 6]));
    }

    #[test]
    fn a_projectile_looks_inside_a_clip_with_a_class_at_any_depth() {
        use swf::PlaceObjectAction::Place;
        // the clip two down has a class of its own, as one with a frame script does
        let swf = package(vec![
            clip(12, vec![place(Place(1), 1, Some((1.0, 0.0)), None), swf::Tag::ShowFrame]),
            clip(11, vec![place(Place(12), 1, Some((2.0, 0.0)), None), swf::Tag::ShowFrame]),
            clip(10, vec![place(Place(11), 1, Some((4.0, 0.0)), None), swf::Tag::ShowFrame]),
            linked(&[(12, "x_fla.Glow_3")]),
        ]);
        assert_eq!(drawn(&swf, 10, &pictures(&[1]), &[]), vec![vec![("p1".to_string(), 7.0, 0.0)]]);
    }

    #[test]
    fn a_projectiles_boxes_are_read_from_the_package_not_from_a_class_name() {
        use swf::PlaceObjectAction::Place;
        let swf = package(vec![
            square(3, swf::Color { r: 0x95, g: 0x66, b: 0x26, a: 0 }),
            // a clip of one clear shape, a clip that draws a picture under a box's class name
            clip(13, vec![place(Place(3), 1, None, None), swf::Tag::ShowFrame]),
            clip(14, vec![place(Place(2), 1, None, None), swf::Tag::ShowFrame]),
            clip(10, vec![
                place(Place(1), 1, Some((1.0, 0.0)), Some("attackBox")),
                place(Place(13), 2, Some((2.0, 0.0)), None),
                place(Place(14), 3, Some((3.0, 0.0)), None),
                swf::Tag::ShowFrame,
            ]),
            linked(&[(14, "x_fla.CollisonBox_6")]),
        ]);
        // the placement under a box's name and the clip that paints nothing are no art; the
        // clip that draws is, whatever its class is called
        assert_eq!(drawn(&swf, 10, &pictures(&[1, 2, 3]), &[]), vec![vec![("p2".to_string(), 3.0, 0.0)]]);
    }

    #[test]
    fn an_animation_draws_a_linked_clip_it_places_and_no_clip_that_paints_nothing() {
        use swf::PlaceObjectAction::Place;
        let label = swf::Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str("zz_move"), is_anchor: false });
        // the fighter's timeline shows clip 30 under a label; the animation places a clip the
        // package links under a name of its own (31), a clip of one clear shape under a class
        // name that says nothing (33) and a clip that draws under a box's class name (34)
        let mut root = vec![label];
        root.extend((1..=15).map(|d| place(Place(30), d, None, Some("stance"))));
        root.push(swf::Tag::ShowFrame);
        let swf = package(vec![
            square(3, swf::Color { r: 0x95, g: 0x66, b: 0x26, a: 0 }),
            clip(31, vec![place(Place(1), 1, Some((1.0, 0.0)), None), swf::Tag::ShowFrame]),
            clip(33, vec![place(Place(3), 1, None, None), swf::Tag::ShowFrame]),
            clip(34, vec![place(Place(2), 1, None, None), swf::Tag::ShowFrame]),
            clip(30, vec![
                place(Place(31), 1, Some((4.0, 0.0)), None),
                place(Place(33), 2, None, None),
                place(Place(34), 3, Some((8.0, 0.0)), None),
                swf::Tag::ShowFrame,
            ]),
            clip(20, root),
            linked(&[(20, "x"), (31, "spark"), (33, "x_fla.Thing_2"), (34, "x_fla.CollisonBox_6")]),
        ]);
        let img = pictures(&[1, 2, 3]);
        let symbols = BTreeMap::from([(20, "x".to_string()), (31, "spark".to_string()), (33, "x_fla.Thing_2".to_string()), (34, "x_fla.CollisonBox_6".to_string())]);
        let (anims, _) = build_anim_frame_images(&swf, "x", &BTreeMap::new(), &symbols, &img.shape_to_bitmap, &BTreeMap::new(), &img.images, &[]);
        assert_eq!(anims.keys().collect::<Vec<_>>(), vec!["zz_move"], "only what the timeline shows as an animation is one");
        let shown: Vec<(String, f64)> = anims["zz_move"].frames[&0].iter().map(|e| (e.symbol_name.clone(), e.local_matrix.tx)).collect();
        assert_eq!(shown, vec![("p1".to_string(), 5.0), ("p2".to_string(), 8.0)]);
    }
    /// `tag`'s placement as a mask over the depths up to `to`
    fn mask(tag: swf::Tag<'static>, to: u16) -> swf::Tag<'static> {
        let swf::Tag::PlaceObject(mut po) = tag else { return tag };
        po.clip_depth = Some(to);
        swf::Tag::PlaceObject(po)
    }

    const CLEAR: swf::Color = swf::Color { r: 0x95, g: 0x66, b: 0x26, a: 0 };

    #[test]
    fn what_a_mask_is_made_of_is_kept_however_clear() {
        use swf::PlaceObjectAction::Place;
        let swf = package(vec![
            square(3, CLEAR),
            square(4, CLEAR),
            clip(13, vec![place(Place(3), 1, None, None), swf::Tag::ShowFrame]),
            clip(14, vec![place(Place(4), 1, None, None), swf::Tag::ShowFrame]),
            clip(10, vec![mask(place(Place(13), 1, None, None), 5), place(Place(1), 2, Some((1.0, 0.0)), None), place(Place(14), 3, None, None), swf::Tag::ShowFrame]),
        ]);
        // the mask and the shape it is made of draw; the clear clip placed as art does not
        assert_eq!(draws_nothing(&swf), BTreeSet::from([4, 14]));
        // the picture under the mask comes out cut to it, not whole
        let shown = extract_projectile_frame_images_from_swf_skipping(&swf, "x", 10, &pictures(&[1, 3, 4]), &[]).unwrap().frames;
        assert!(shown[0].as_deref().is_some_and(|s| s.starts_with("p1_cut_")), "{shown:?}");
    }

    #[test]
    fn a_projectiles_depth_swapped_to_a_thing_with_no_picture_draws_nothing() {
        use swf::PlaceObjectAction::{Place, Replace};
        // an effect that ends by swapping its picture for an empty shape (9 has no picture)
        let swf = package(vec![
            clip(10, vec![place(Place(1), 1, Some((1.0, 0.0)), None), swf::Tag::ShowFrame, place(Replace(9), 1, None, None), swf::Tag::ShowFrame]),
        ]);
        assert_eq!(drawn(&swf, 10, &pictures(&[1]), &[]), vec![vec![("p1".to_string(), 1.0, 0.0)], vec![]]);
    }

    #[test]
    fn a_projectile_draws_no_hidden_placement_and_fades_by_the_formats_own_measure() {
        use swf::PlaceObjectAction::Place;
        let hidden = match place(Place(1), 1, None, None) {
            swf::Tag::PlaceObject(mut po) => { po.is_visible = Some(false); swf::Tag::PlaceObject(po) }
            t => t,
        };
        // (an opacity offset is in 255ths of full)
        let faded = match place(Place(2), 2, None, None) {
            swf::Tag::PlaceObject(mut po) => {
                po.color_transform = Some(swf::ColorTransform { a_multiply: swf::Fixed8::ZERO, a_add: 51, ..Default::default() });
                swf::Tag::PlaceObject(po)
            }
            t => t,
        };
        let swf = package(vec![clip(10, vec![hidden, faded, swf::Tag::ShowFrame])]);
        let parts = extract_projectile_frame_images_from_swf_skipping(&swf, "x", 10, &pictures(&[1, 2]), &[]).unwrap().parts;
        let shown: Vec<(&str, f64)> = parts[0].iter().map(|p| (p.sym.as_str(), p.mat.alpha)).collect();
        assert_eq!(shown, vec![("p2", 0.2)]);
    }

    /// what the animation `zz_move` shows on each frame, its clip being `tags`: each picture and
    /// the depths it masks
    fn animated(defs: Vec<swf::Tag<'static>>, tags: Vec<swf::Tag<'static>>, ids: &[u16]) -> Vec<Vec<(String, Option<u16>)>> {
        use swf::PlaceObjectAction::Place;
        let mut root = vec![swf::Tag::FrameLabel(swf::FrameLabel { label: swf::SwfStr::from_utf8_str("zz_move"), is_anchor: false })];
        root.extend((1..=15).map(|d| place(Place(30), d, None, Some("stance"))));
        root.push(swf::Tag::ShowFrame);
        let mut all = defs;
        all.extend([clip(30, tags), clip(20, root), linked(&[(20, "x")])]);
        let (swf, img) = (package(all), pictures(ids));
        let symbols = BTreeMap::from([(20, "x".to_string())]);
        let (anims, _) = build_anim_frame_images(&swf, "x", &BTreeMap::new(), &symbols, &img.shape_to_bitmap, &BTreeMap::new(), &img.images, &[]);
        let a = &anims["zz_move"];
        (0..a.total_frames).map(|f| a.frames.get(&f).map(|v| v.iter().map(|e| (e.symbol_name.clone(), e.clips)).collect()).unwrap_or_default()).collect()
    }

    #[test]
    fn an_animations_depth_holds_only_what_is_placed_there_now() {
        use swf::PlaceObjectAction::{Place, Replace};
        let p = |n: &str| (n.to_string(), None);
        // a picture swapped for a clear shape, for a shape with no picture, for a clip and for a box
        let shown = animated(vec![square(3, CLEAR), clip(31, vec![place(Place(4), 1, None, None), swf::Tag::ShowFrame])], vec![
            place(Place(1), 1, None, None), place(Place(2), 2, None, None), place(Place(1), 3, None, None), place(Place(1), 4, None, None),
            place(Place(1), 5, None, None), swf::Tag::ShowFrame,
            place(Replace(3), 1, None, None), place(Replace(9), 3, None, None), place(Replace(31), 4, None, None),
            place(Replace(2), 5, None, Some("attackBox")), swf::Tag::ShowFrame,
        ], &[1, 2, 3, 4]);
        assert_eq!(shown, vec![vec![p("p1"), p("p2"), p("p1"), p("p1"), p("p1")], vec![p("p2"), p("p4")]]);
    }

    #[test]
    fn an_animation_draws_no_placement_the_source_hides() {
        use swf::PlaceObjectAction::Place;
        let hide = |t: swf::Tag<'static>| match t {
            swf::Tag::PlaceObject(mut po) => { po.is_visible = Some(false); swf::Tag::PlaceObject(po) }
            t => t,
        };
        let shown = animated(vec![clip(31, vec![place(Place(2), 1, None, None), swf::Tag::ShowFrame])], vec![
            hide(place(Place(1), 1, None, None)), hide(place(Place(31), 2, None, None)), place(Place(3), 3, None, None), swf::Tag::ShowFrame,
        ], &[1, 2, 3]);
        assert_eq!(shown, vec![vec![("p3".to_string(), None)]]);
    }

    #[test]
    fn an_animations_mask_that_is_a_clip_of_a_clear_shape_still_masks() {
        use swf::PlaceObjectAction::Place;
        let shown = animated(vec![square(3, CLEAR), clip(13, vec![place(Place(3), 1, None, None), swf::Tag::ShowFrame])], vec![
            mask(place(Place(13), 1, None, None), 5), place(Place(1), 2, None, None), swf::Tag::ShowFrame,
        ], &[1, 3]);
        assert_eq!(shown, vec![vec![("p1".to_string(), None), ("p3".to_string(), Some(5))]]);
    }
    fn hide(tag: swf::Tag<'static>) -> swf::Tag<'static> {
        let swf::Tag::PlaceObject(mut po) = tag else { return tag };
        po.is_visible = Some(false);
        swf::Tag::PlaceObject(po)
    }

    #[test]
    fn an_animations_hidden_mask_still_masks() {
        use swf::PlaceObjectAction::Place;
        // a picture placed hidden as a mask, and a clip placed hidden as one
        let shown = |id: u16| animated(vec![clip(13, vec![place(Place(3), 1, None, None), swf::Tag::ShowFrame])], vec![
            hide(mask(place(Place(id), 1, None, None), 5)), place(Place(1), 2, None, None), swf::Tag::ShowFrame,
        ], &[1, 3]);
        assert_eq!(shown(3), vec![vec![("p3".to_string(), Some(5)), ("p1".to_string(), None)]]);
        assert_eq!(shown(13), vec![vec![("p1".to_string(), None), ("p3".to_string(), Some(5))]]);
    }

    #[test]
    fn a_projectiles_hidden_mask_cuts_and_is_not_drawn() {
        use swf::PlaceObjectAction::Place;
        let img = pictures(&[1, 3]);
        let cut = |tags: Vec<swf::Tag<'static>>| {
            let mut all = vec![clip(13, vec![hide(place(Place(3), 1, None, None)), swf::Tag::ShowFrame])];
            all.push(clip(10, tags));
            let out = extract_projectile_frame_images_from_swf_skipping(&package(all), "x", 10, &img, &[]).unwrap();
            (out.frames[0].clone().unwrap_or_default(), out.parts[0].iter().map(|p| p.sym.clone()).collect::<Vec<_>>())
        };
        // a picture placed hidden as a mask; a clip placed hidden as one, what it holds hidden too
        for hidden in [hide(mask(place(Place(3), 1, None, None), 5)), hide(mask(place(Place(13), 1, None, None), 5))] {
            let (first, parts) = cut(vec![hidden, place(Place(1), 2, Some((1.0, 0.0)), None), swf::Tag::ShowFrame]);
            assert!(first.starts_with("p1_cut_"), "{first}");
            assert!(!parts.contains(&"p3".to_string()), "{parts:?}");
        }
        // (hidden in a clip that masks nothing, it is not drawn)
        assert_eq!(cut(vec![place(Place(13), 1, None, None), place(Place(1), 2, None, None), swf::Tag::ShowFrame]), ("p1".to_string(), vec!["p1".to_string()]));
    }
}

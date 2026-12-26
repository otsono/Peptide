//! Aseprite's own files read into pictures, each frame as Aseprite shows it: the layers that are on, in the order the
//! frame has them, blended and faded as they are set to. written from the published format notes
//! (github.com/aseprite/aseprite, docs/ase-file-specs.md); the blending follows asefile's (see NOTICE).

use image::{Rgba, RgbaImage};
use std::io::Read;
use std::rc::Rc;

/// a frame as it shows, and how long for in milliseconds
pub type Shown = (RgbaImage, f64);

/// past this many pixels a canvas, or all its frames together, is taken for a broken file rather than drawn
const MOST_PIXELS: usize = 1 << 28;
const MOST_IN_ALL: usize = 1 << 32;
/// how deep groups may lie in one another
const MOST_LEVELS: u16 = 256;

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.0.len() { return Err("the file is cut short".into()); }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, String> { Ok(self.take(1)?[0]) }
    fn u16(&mut self) -> Result<u16, String> { let b = self.take(2)?; Ok(u16::from_le_bytes([b[0], b[1]])) }
    fn i16(&mut self) -> Result<i16, String> { Ok(self.u16()? as i16) }
    fn u32(&mut self) -> Result<u32, String> { let b = self.take(4)?; Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])) }
    fn text(&mut self) -> Result<(), String> { let n = self.u16()? as usize; self.take(n).map(|_| ()) }
    /// `n` bytes packed with zlib
    fn unpack(&mut self, n: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(self.0).take(n as u64).read_to_end(&mut out).map_err(|e| format!("a picture in it does not unpack: {e}"))?;
        if out.len() < n { return Err("a picture in it is cut short".into()); }
        Ok(out)
    }
}

struct Layer { visible: bool, reference: bool, background: bool, group: bool, level: u16, blend: u16, opacity: u8, tileset: Option<u32> }

/// a picture as the file keeps it, its pixels in the file's own color mode
struct Art { w: usize, h: usize, pixels: Vec<u8> }

struct Tiles { w: usize, cells: Vec<u32>, id: u32, flip_x: u32, flip_y: u32, swap: u32 }

enum Content { Picture(Art), Linked(usize), Tiles(Tiles) }

struct Cel { x: i32, y: i32, opacity: u8, z: i32, content: Content }

struct Tileset { id: u32, empty: u32, count: usize, art: Art }

type Palette = Vec<[u8; 4]>;

struct Frame { ms: f64, cels: Vec<Option<Cel>>, palette: Rc<Palette> }

struct File { w: usize, h: usize, depth: usize, clear: u8, compose: bool, layers: Vec<Layer>, tilesets: Vec<Tileset>, frames: Vec<Frame> }

/// every frame of an Aseprite file, each drawn as it is asked for
pub fn frames(bytes: &[u8]) -> Result<impl ExactSizeIterator<Item = Result<Shown, String>>, String> {
    let file = read(bytes)?;
    Ok((0..file.frames.len()).map(move |f| Ok((file.draw(f)?, file.frames[f].ms))))
}

fn read(bytes: &[u8]) -> Result<File, String> {
    let mut b = Bytes(bytes);
    b.u32()?;
    if b.u16()? != 0xA5E0 { return Err("not an Aseprite file".into()); }
    let count = b.u16()?;
    let (w, h, depth) = (b.u16()? as usize, b.u16()? as usize, b.u16()? as usize / 8);
    if !matches!(depth, 1 | 2 | 4) { return Err("its color mode is not one Aseprite has".into()); }
    if w == 0 || h == 0 || w * h > MOST_PIXELS || w * h * count as usize > MOST_IN_ALL { return Err(format!("its {count} frames of {w} by {h} are too much to draw")); }
    let flags = b.u32()?;
    let speed = b.u16()?;
    b.take(8)?;
    let clear = b.u8()?;
    b.take(128 - 29)?;
    let mut file = File { w, h, depth, clear, compose: flags & 2 != 0, layers: Vec::new(), tilesets: Vec::new(), frames: Vec::new() };
    let mut palette = Rc::new(Palette::new());
    let mut new_palette = false;
    for _ in 0..count {
        let size = b.u32()? as usize;
        let mut f = Bytes(b.take(size.checked_sub(4).ok_or("the file is broken")?)?);
        if f.u16()? != 0xF1FA { return Err("one of its frames does not read".into()); }
        let old = f.u16()? as u32;
        let ms = f.u16()?;
        f.take(2)?;
        let chunks = match f.u32()? { 0 => old, n => n };
        let mut cels: Vec<Option<Cel>> = Vec::new();
        for _ in 0..chunks {
            let size = f.u32()? as usize;
            let mut c = Bytes(f.take(size.checked_sub(4).ok_or("the file is broken")?)?);
            match c.u16()? {
                0x2004 => file.layers.push(layer(&mut c, flags)?),
                0x2005 => {
                    let at = c.u16()? as usize;
                    if at >= file.layers.len() { return Err("a cel is on a layer it does not have".into()); }
                    if cels.len() <= at { cels.resize_with(at + 1, || None); }
                    cels[at] = Some(cel(&mut c, depth)?);
                }
                0x2019 => { new_palette = true; palette_part(&mut c, Rc::make_mut(&mut palette))?; }
                // (the older kinds of palette are written beside the newer one for older readers)
                kind @ (0x0004 | 0x0011) if !new_palette => old_palette(&mut c, Rc::make_mut(&mut palette), kind == 0x0011)?,
                0x2023 => if let Some(t) = tileset(&mut c, depth)? { file.tilesets.push(t); },
                _ => {}
            }
        }
        file.frames.push(Frame { ms: if ms > 0 { ms } else { speed } as f64, cels, palette: palette.clone() });
    }
    if file.frames.is_empty() { return Err("it has no frames".into()); }
    Ok(file)
}

fn layer(c: &mut Bytes, flags: u32) -> Result<Layer, String> {
    let bits = c.u16()?;
    let kind = c.u16()?;
    let level = c.u16()?;
    if level > MOST_LEVELS { return Err("its groups are nested too deep".into()); }
    c.take(4)?;
    let blend = c.u16()?;
    let opacity = c.u8()?;
    c.take(3)?;
    c.text()?;
    Ok(Layer {
        visible: bits & 1 != 0, background: bits & 8 != 0, reference: bits & 64 != 0, group: kind == 1, level, blend,
        opacity: if flags & 1 != 0 { opacity } else { 255 },
        tileset: if kind == 2 { Some(c.u32()?) } else { None },
    })
}

fn cel(c: &mut Bytes, depth: usize) -> Result<Cel, String> {
    let (x, y, opacity, kind, z) = (c.i16()? as i32, c.i16()? as i32, c.u8()?, c.u16()?, c.i16()? as i32);
    c.take(5)?;
    let content = match kind {
        1 => Content::Linked(c.u16()? as usize),
        0 | 2 => {
            let (w, h) = (c.u16()? as usize, c.u16()? as usize);
            let n = w * h * depth;
            Content::Picture(Art { w, h, pixels: if kind == 0 { c.take(n)?.to_vec() } else { c.unpack(n)? } })
        }
        3 => {
            let (w, h, bits) = (c.u16()? as usize, c.u16()? as usize, c.u16()?);
            if bits != 32 { return Err("its tiles are kept in a way this does not read".into()); }
            let (id, flip_x, flip_y, swap) = (c.u32()?, c.u32()?, c.u32()?, c.u32()?);
            c.take(10)?;
            let cells = c.unpack(w * h * 4)?.as_chunks::<4>().0.iter().map(|t| u32::from_le_bytes(*t)).collect();
            Content::Tiles(Tiles { w, cells, id, flip_x, flip_y, swap })
        }
        _ => return Err("one of its cels is of a kind this does not read".into()),
    };
    Ok(Cel { x, y, opacity, z, content })
}

fn palette_part(c: &mut Bytes, p: &mut Palette) -> Result<(), String> {
    let (size, first, last) = (c.u32()? as usize, c.u32()? as usize, c.u32()? as usize);
    c.take(8)?;
    // (a pixel names one of 256 colors at most)
    p.resize(size.min(256), [0; 4]);
    for i in first..=last {
        let named = c.u16()? & 1 != 0;
        let q = c.take(4)?;
        if let Some(to) = p.get_mut(i) { *to = [q[0], q[1], q[2], q[3]]; }
        if named { c.text()?; }
    }
    Ok(())
}

fn old_palette(c: &mut Bytes, p: &mut Palette, six_bit: bool) -> Result<(), String> {
    let mut at = 0;
    for _ in 0..c.u16()? {
        at += c.u8()? as usize;
        let n = match c.u8()? { 0 => 256, n => n as usize };
        for _ in 0..n {
            let q = c.take(3)?;
            let full = |v: u8| if six_bit { (v & 63) << 2 | (v & 63) >> 4 } else { v };
            if at < 256 { if p.len() <= at { p.resize(at + 1, [0; 4]); } p[at] = [full(q[0]), full(q[1]), full(q[2]), 255]; }
            at += 1;
        }
    }
    Ok(())
}

/// a tileset with its tiles in the file (one kept in another file has none to draw)
fn tileset(c: &mut Bytes, depth: usize) -> Result<Option<Tileset>, String> {
    let (id, flags, count, w, h) = (c.u32()?, c.u32()?, c.u32()? as usize, c.u16()? as usize, c.u16()? as usize);
    c.take(16)?;
    c.text()?;
    if flags & 1 != 0 { c.take(8)?; }
    if flags & 2 == 0 { return Ok(None); }
    c.u32()?;
    let n = (w * h * depth).checked_mul(count).filter(|n| *n <= MOST_PIXELS * 4).ok_or("its tileset is too big")?;
    Ok(Some(Tileset { id, empty: if flags & 4 != 0 { 0 } else { u32::MAX }, count, art: Art { w, h: h * count, pixels: c.unpack(n)? } }))
}

impl File {
    fn draw(&self, frame: usize) -> Result<RgbaImage, String> {
        let mut out = RgbaImage::new(self.w as u32, self.h as u32);
        self.draw_layers(frame, 0, self.layers.len(), &mut out)?;
        Ok(out)
    }

    /// the end of the group at `i`: the first layer after it that is not inside it
    fn end_of(&self, i: usize) -> usize {
        (i + 1..self.layers.len()).find(|&n| self.layers[n].level <= self.layers[i].level).unwrap_or(self.layers.len())
    }

    /// draws layers `from..to` onto `out`. a file set to compose its groups draws each group as one picture first
    fn draw_layers(&self, frame: usize, from: usize, to: usize, out: &mut RgbaImage) -> Result<(), String> {
        let mut items = Vec::new();
        let (mut i, mut hidden, mut place) = (from, from, 0);
        while i < to {
            let l = &self.layers[i];
            // (a hidden layer still counts in the order a cel's own shift goes by, a hidden group's layers too)
            if !l.visible { hidden = hidden.max(if l.group { self.end_of(i) } else { i + 1 }); }
            let cel = self.frames[frame].cels.get(i).and_then(|c| c.as_ref());
            let z = cel.map_or(0, |c| c.z);
            if i >= hidden && !l.reference && (cel.is_some() || (l.group && self.compose)) { items.push((!l.background, place + z, z, i)); }
            // (the background stays at the back whatever is moved)
            place += 1;
            i = if l.group && self.compose { self.end_of(i) } else { i + 1 };
        }
        items.sort();
        for (_, _, _, i) in items {
            let l = &self.layers[i];
            if l.group {
                let mut whole = RgbaImage::new(self.w as u32, self.h as u32);
                self.draw_layers(frame, i + 1, self.end_of(i), &mut whole)?;
                for (to, px) in out.pixels_mut().zip(whole.pixels()) { *to = blend(l.blend, *to, *px, l.opacity as i32); }
            } else if let Some(cel) = &self.frames[frame].cels[i] { self.draw_cel(frame, i, cel, out)?; }
        }
        Ok(())
    }

    fn draw_cel(&self, frame: usize, i: usize, cel: &Cel, out: &mut RgbaImage) -> Result<(), String> {
        let (mut from, mut hops) = (cel, 0);
        while let Content::Linked(to) = from.content {
            hops += 1;
            from = self.frames.get(to).and_then(|f| f.cels.get(i)).and_then(|c| c.as_ref()).filter(|_| hops <= self.frames.len()).ok_or("a cel is linked to one it does not have")?;
        }
        let l = &self.layers[i];
        let opacity = mul(cel.opacity as i32, l.opacity as i32);
        let mut put = |x: i32, y: i32, art: &Art, at: usize| {
            if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 { return; }
            let px = self.color(frame, art, at, l.background);
            let to = out.get_pixel_mut(x as u32, y as u32);
            *to = blend(l.blend, *to, px, opacity);
        };
        match &from.content {
            Content::Picture(art) => for y in 0..art.h { for x in 0..art.w { put(cel.x + x as i32, cel.y + y as i32, art, y * art.w + x); } },
            Content::Tiles(map) => {
                // (a tileset kept in another file has nothing here to draw)
                let Some(set) = self.tilesets.iter().find(|t| Some(t.id) == l.tileset) else { return Ok(()) };
                let (w, h) = (set.art.w, if set.count == 0 { 0 } else { set.art.h / set.count });
                for (n, &cell) in map.cells.iter().enumerate() {
                    let tile = (cell & map.id) as usize;
                    if cell == set.empty || (set.empty == 0 && tile == 0) || tile >= set.count { continue; }
                    let (left, top) = (cel.x + ((n % map.w) * w) as i32, cel.y + ((n / map.w) * h) as i32);
                    for y in 0..h { for x in 0..w {
                        let mut sx = if cell & map.flip_x != 0 { w - 1 - x } else { x };
                        let mut sy = if cell & map.flip_y != 0 { h - 1 - y } else { y };
                        if cell & map.swap != 0 { std::mem::swap(&mut sx, &mut sy); }
                        if sx < w && sy < h { put(left + x as i32, top + y as i32, &set.art, (tile * h + sy) * w + sx); }
                    } }
                }
            }
            Content::Linked(_) => {}
        }
        Ok(())
    }

    fn color(&self, frame: usize, art: &Art, at: usize, background: bool) -> Rgba<u8> {
        let p = &art.pixels[at * self.depth..][..self.depth];
        Rgba(match p {
            [n] if *n == self.clear && !background => [0; 4],
            [n] => self.frames[frame].palette.get(*n as usize).copied().unwrap_or([0; 4]),
            [v, a] => [*v, *v, *v, *a],
            _ => [p[0], p[1], p[2], p[3]],
        })
    }
}

// ── BLENDING, rounded as Aseprite rounds it

fn mul(a: i32, b: i32) -> i32 { let t = a * b + 0x80; ((t >> 8) + t) >> 8 }
fn div(a: i32, b: i32) -> i32 { (a * 255 + b / 2) / b }

fn normal(back: Rgba<u8>, src: Rgba<u8>, opacity: i32) -> Rgba<u8> {
    let alpha = mul(src[3] as i32, opacity);
    if back[3] == 0 { return Rgba([src[0], src[1], src[2], alpha as u8]); }
    if src[3] == 0 { return back; }
    let ba = back[3] as i32;
    let total = alpha + ba - mul(ba, alpha);
    let on = |i: usize| (back[i] as i32 + (src[i] as i32 - back[i] as i32) * alpha / total) as u8;
    Rgba([on(0), on(1), on(2), total as u8])
}

fn merge(back: Rgba<u8>, src: Rgba<u8>, opacity: i32) -> Rgba<u8> {
    let on = |i: usize| (back[i] as i32 + mul(src[i] as i32 - back[i] as i32, opacity)) as u8;
    let alpha = on(3);
    if alpha == 0 { return Rgba([0; 4]); }
    if back[3] == 0 { return Rgba([src[0], src[1], src[2], alpha]); }
    if src[3] == 0 { return Rgba([back[0], back[1], back[2], alpha]); }
    Rgba([on(0), on(1), on(2), alpha])
}

fn blend(mode: u16, back: Rgba<u8>, src: Rgba<u8>, opacity: i32) -> Rgba<u8> {
    if mode == 0 || back[3] == 0 { return normal(back, src, opacity); }
    let mixed = if (12..=15).contains(&mode) { by_hue(mode, back, src) } else {
        let on = |i: usize| channel(mode, back[i] as i32, src[i] as i32).clamp(0, 255) as u8;
        Rgba([on(0), on(1), on(2), src[3]])
    };
    let mixed = normal(back, mixed, opacity);
    let ba = back[3] as i32;
    merge(merge(normal(back, src, opacity), mixed, ba), mixed, mul(ba, mul(src[3] as i32, opacity)))
}

fn channel(mode: u16, b: i32, s: i32) -> i32 {
    let screen = |b: i32, s: i32| b + s - mul(b, s);
    let hard = |b: i32, s: i32| if s < 128 { mul(b, s << 1) } else { screen(b, (s << 1) - 255) };
    match mode {
        1 => mul(b, s),
        2 => screen(b, s),
        3 => hard(s, b),
        4 => b.min(s),
        5 => b.max(s),
        6 => if b == 0 { 0 } else if b >= 255 - s { 255 } else { div(b, 255 - s) },
        7 => if b == 255 { 255 } else if 255 - b >= s { 0 } else { 255 - div(255 - b, s) },
        8 => hard(b, s),
        9 => {
            let (b, s) = (b as f64 / 255.0, s as f64 / 255.0);
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            let r = if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (d - b) };
            (r * 255.0 + 0.5) as i32
        }
        10 => (b - s).abs(),
        11 => b + s - 2 * mul(b, s),
        16 => b + s,
        17 => b - s,
        18 => if b == 0 { 0 } else if b >= s { 255 } else { div(b, s) },
        _ => s,
    }
}

fn by_hue(mode: u16, back: Rgba<u8>, src: Rgba<u8>) -> Rgba<u8> {
    let of = |c: Rgba<u8>| [c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0];
    let sat = |c: [f64; 3]| c[0].max(c[1].max(c[2])) - c[0].min(c[1].min(c[2]));
    let (b, s) = (of(back), of(src));
    let c = match mode {
        12 => with_lum(with_sat(s, sat(b)), lum(b)),
        13 => with_lum(with_sat(b, sat(s)), lum(b)),
        14 => with_lum(s, lum(b)),
        _ => with_lum(b, lum(s)),
    };
    Rgba([(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, src[3]])
}

fn lum(c: [f64; 3]) -> f64 { 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2] }

fn with_lum(c: [f64; 3], want: f64) -> [f64; 3] {
    let by = want - lum(c);
    let mut c = c.map(|v| v + by);
    let l = lum(c);
    let (min, max) = (c[0].min(c[1].min(c[2])), c[0].max(c[1].max(c[2])));
    if min < 0.0 { c = c.map(|v| l + (v - l) * l / (l - min)); }
    if max > 1.0 { c = c.map(|v| l + (v - l) * (1.0 - l) / (max - l)); }
    c
}

fn with_sat(c: [f64; 3], sat: f64) -> [f64; 3] {
    let (min, max) = (c[0].min(c[1].min(c[2])), c[0].max(c[1].max(c[2])));
    if max > min { c.map(|v| (v - min) * sat / (max - min)) } else { [0.0; 3] }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn all(bytes: &[u8]) -> Result<Vec<Shown>, String> { frames(bytes)?.collect() }

    fn words(v: &[u16]) -> Vec<u8> { v.iter().flat_map(|n| n.to_le_bytes()).collect() }

    fn chunk(kind: u16, data: Vec<u8>) -> Vec<u8> { [((data.len() + 6) as u32).to_le_bytes().to_vec(), words(&[kind]), data].concat() }

    pub fn layer(bits: u16, kind: u16, level: u16, opacity: u8) -> Vec<u8> { chunk(0x2004, [words(&[bits, kind, level, 0, 0, 0]), vec![opacity, 0, 0, 0, 0, 0]].concat()) }

    /// a one pixel cel of `color` at `x`, 0
    pub fn cel(at: u16, x: i16, z: i16, color: [u8; 4]) -> Vec<u8> {
        chunk(0x2005, [words(&[at, x as u16, 0]), vec![255], words(&[0, z as u16]), vec![0; 5], words(&[1, 1]), color.to_vec()].concat())
    }

    /// a file of 2 by 1 canvases
    pub fn file(flags: u32, frames: &[(u16, Vec<Vec<u8>>)]) -> Vec<u8> { canvas([2, 1, 32], 0, flags, frames) }

    /// a file of canvases so wide and high, its pixels of so many bits, `clear` the number of the clear color
    fn canvas(size: [u16; 3], clear: u8, flags: u32, frames: &[(u16, Vec<Vec<u8>>)]) -> Vec<u8> {
        let body: Vec<u8> = frames.iter().flat_map(|(ms, chunks)| {
            let data = chunks.concat();
            [((data.len() + 16) as u32).to_le_bytes().to_vec(), words(&[0xF1FA, chunks.len() as u16, *ms, 0, 0, 0]), data].concat()
        }).collect();
        let mut head = [((body.len() + 128) as u32).to_le_bytes().to_vec(), words(&[0xA5E0, frames.len() as u16, size[0], size[1], size[2]]), flags.to_le_bytes().to_vec(), words(&[70])].concat();
        head.resize(128, 0);
        head[28] = clear;
        [head, body].concat()
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn a_frame_shows_its_layers_in_its_own_order_without_the_hidden_and_reference_ones() {
        let layers = |first: u16| vec![layer(first, 0, 0, 255), layer(1, 0, 0, 255), layer(0, 0, 0, 255), layer(65, 0, 0, 255)];
        let over = |z| [layers(1), vec![cel(0, 0, z, RED), cel(1, 0, 0, BLUE), cel(2, 1, 0, RED), cel(3, 1, 0, RED)]].concat();
        let got = all(&file(1, &[(100, over(0)), (0, vec![cel(0, 0, 1, RED), cel(1, 0, 0, BLUE)])])).unwrap();
        assert_eq!(got[0].0.get_pixel(0, 0).0, BLUE);
        assert_eq!(got[0].0.get_pixel(1, 0).0, [0; 4]);
        // (moved one up on the second frame alone, which takes the file's own speed for want of one)
        assert_eq!(got[1].0.get_pixel(0, 0).0, RED);
        assert_eq!((got[0].1, got[1].1), (100.0, 70.0));
    }

    #[test]
    fn a_group_fades_as_one_picture_and_a_hidden_one_hides_what_is_in_it() {
        let of = |bits, flags| all(&file(flags, &[(50, vec![layer(bits, 1, 0, 128), layer(1, 0, 1, 255), layer(1, 0, 1, 255), layer(1, 0, 0, 255), cel(1, 0, 0, RED), cel(2, 0, 0, BLUE), cel(3, 1, 0, RED)])])).unwrap().remove(0).0;
        assert_eq!(of(1, 3).get_pixel(0, 0).0, [0, 0, 255, 128]);
        // (a file whose groups' opacity is not in use does not fade)
        assert_eq!(of(1, 1).get_pixel(0, 0).0, BLUE);
        for flags in [1, 3] {
            assert_eq!(of(0, flags).get_pixel(0, 0).0, [0; 4]);
            assert_eq!(of(0, flags).get_pixel(1, 0).0, RED);
        }
    }

    #[test]
    fn a_layer_moved_below_the_background_still_shows() {
        let got = all(&file(1, &[(50, vec![layer(9, 0, 0, 255), layer(1, 0, 0, 255), cel(0, 0, 0, RED), cel(1, 0, -1, BLUE)])])).unwrap();
        assert_eq!(got[0].0.get_pixel(0, 0).0, BLUE);
    }

    #[test]
    fn a_file_cut_short_anywhere_is_an_error_not_a_crash() {
        let whole = file(3, &[(50, vec![layer(1, 1, 0, 128), layer(1, 0, 1, 255), cel(1, 0, 0, RED)])]);
        for n in 0..whole.len() { assert!(all(&whole[..n]).is_err(), "{n}"); }
        assert!(all(&whole).is_ok());
    }

    /// a layer over the others: what its blend mode is, and its opacity
    fn blended(mode: u16, opacity: u8) -> Vec<u8> { chunk(0x2004, [words(&[1, 0, 0, 0, 0, mode]), vec![opacity, 0, 0, 0, 0, 0]].concat()) }

    /// a cel of `size` pixels, as they are (0) or packed (2)
    fn art(layer: u16, at: [i16; 2], opacity: u8, kind: u16, size: [u16; 2], pixels: &[u8]) -> Vec<u8> {
        let held = if kind == 2 { packed(pixels) } else { pixels.to_vec() };
        chunk(0x2005, [words(&[layer, at[0] as u16, at[1] as u16]), vec![opacity], words(&[kind, 0]), vec![0; 5], words(&size), held].concat())
    }

    fn packed(bytes: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut z, bytes).unwrap();
        z.finish().unwrap()
    }

    /// each blend mode over a solid backdrop, over it at about half, and over one that is itself half
    /// there: what the W3C's compositing formulas give (worked out apart, in real numbers), the last
    /// going from the plain color to the mixed one twice by how much backdrop there is, as Aseprite
    /// does. to within the two steps rounding every product to a byte can add up to
    #[test]
    fn every_blend_mode_mixes_as_its_formula_says() {
        // (and over a dark color, by a light one: soft light has a formula of its own for a channel up to a quarter)
        let (back, over, dark, light) = ([200, 100, 80], [60, 150, 220], [13, 128, 51], [240, 250, 230]);
        type Color = [u8; 4];
        let want: [(&str, Color, Color, Color, Color); 19] = [
            ("normal", [60, 150, 220, 255], [130, 125, 150, 255], [60, 150, 220, 255], [240, 250, 230, 255]),
            ("multiply", [47, 59, 69, 255], [123, 79, 74, 255], [50, 81, 106, 255], [12, 125, 46, 255]),
            ("screen", [213, 191, 231, 255], [206, 146, 156, 255], [175, 181, 228, 255], [241, 253, 235, 255]),
            ("overlay", [171, 118, 138, 255], [185, 109, 109, 255], [143, 126, 158, 255], [24, 250, 92, 255]),
            ("darken", [60, 100, 80, 255], [130, 100, 80, 255], [60, 112, 115, 255], [13, 128, 51, 255]),
            ("lighten", [200, 150, 220, 255], [200, 125, 150, 255], [165, 150, 220, 255], [240, 250, 230, 255]),
            ("dodge", [255, 243, 255, 255], [228, 172, 168, 255], [207, 220, 246, 255], [221, 255, 255, 255]),
            ("burn", [21, 0, 52, 255], [110, 50, 66, 255], [31, 37, 94, 255], [0, 125, 29, 255]),
            ("hard light", [94, 127, 207, 255], [147, 114, 144, 255], [86, 133, 210, 255], [227, 250, 215, 255]),
            ("soft light", [177, 111, 126, 255], [189, 105, 103, 255], [148, 120, 149, 255], [41, 179, 102, 255]),
            ("difference", [140, 50, 140, 255], [170, 75, 110, 255], [120, 75, 160, 255], [227, 122, 179, 255]),
            ("exclusion", [166, 132, 162, 255], [183, 116, 121, 255], [140, 137, 176, 255], [229, 127, 189, 255]),
            ("hue", [75, 142, 195, 255], [137, 121, 138, 255], [71, 144, 201, 255], [57, 115, 0, 255]),
            ("saturation", [224, 91, 64, 255], [212, 95, 72, 255], [183, 105, 103, 255], [73, 93, 79, 255]),
            ("color", [57, 147, 217, 255], [128, 124, 149, 255], [58, 148, 218, 255], [80, 90, 70, 255]),
            ("luminosity", [203, 103, 83, 255], [201, 101, 81, 255], [167, 115, 117, 255], [228, 255, 237, 255]),
            ("add", [255, 250, 255, 255], [228, 175, 168, 255], [207, 225, 246, 255], [253, 255, 255, 255]),
            ("subtract", [140, 0, 0, 255], [170, 50, 40, 255], [120, 37, 55, 255], [0, 0, 0, 255]),
            ("divide", [255, 170, 93, 255], [228, 135, 86, 255], [207, 165, 124, 255], [14, 131, 57, 255]),
        ];
        let mut wrong = Vec::new();
        for (mode, (name, solid, half, over_half, on_dark)) in (0u16..).zip(want) {
            for (back, over, opacity, under, want) in [(back, over, 255, 255, solid), (back, over, 128, 255, half), (back, over, 255, 128, over_half), (dark, light, 255, 255, on_dark)] {
                let px = |c: [u8; 3], a: u8| [c[0], c[1], c[2], a];
                let got = all(&file(1, &[(50, vec![layer(1, 0, 0, 255), blended(mode, opacity), cel(0, 0, 0, px(back, under)), cel(1, 0, 0, px(over, 255))])])).unwrap().remove(0).0.get_pixel(0, 0).0;
                if got.iter().zip(want).any(|(a, b)| a.abs_diff(b) > 2) { wrong.push(format!("{name} of {over:?} at {opacity} over {back:?} {under}: {got:?} for {want:?}")); }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    const PAINT: [[u8; 4]; 4] = [[10, 20, 30, 255], [200, 40, 40, 255], [40, 200, 40, 255], [40, 40, 200, 255]];

    /// a palette as the newer kind of chunk has it, its first color with a name
    fn palette(colors: &[[u8; 4]]) -> Vec<u8> {
        let mut data = [colors.len() as u32, 0, colors.len() as u32 - 1].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        data.extend([0; 8]);
        for (i, c) in colors.iter().enumerate() {
            data.extend(words(&[(i == 0) as u16]));
            data.extend(c);
            if i == 0 { data.extend(words(&[3])); data.extend(b"sky"); }
        }
        chunk(0x2019, data)
    }

    /// colors by number: the clear one shows only on the background, a cel goes over the canvas's edge,
    /// is packed or not or another frame's, and each frame draws in the palette it has
    #[test]
    fn a_file_of_numbered_colors_draws_in_its_palette() {
        let first = vec![palette(&PAINT), layer(9, 0, 0, 255), layer(1, 0, 0, 255),
            art(0, [0, 0], 255, 0, [3, 2], &[1, 1, 1, 1, 0, 0]), art(1, [-1, 0], 255, 2, [3, 3], &[3, 2, 1, 3, 0, 9, 3, 3, 3])];
        let mut redder = PAINT;
        redder[2] = [250, 250, 0, 255];
        let link = chunk(0x2005, [words(&[1, 1, 1]), vec![255], words(&[1, 0]), vec![0; 5], words(&[0])].concat());
        let got = all(&canvas([3, 2, 8], 1, 0, &[(50, first), (50, vec![palette(&redder), link])])).unwrap();
        let rows = |f: usize| got[f].0.rows().map(|r| r.map(|p| p.0).collect::<Vec<_>>()).collect::<Vec<_>>();
        let [sky, red, green, blue] = PAINT;
        // (a number past the palette is no color)
        assert_eq!(rows(0), [vec![green, red, red], vec![sky; 3]]);
        let none = [0; 4];
        assert_eq!(rows(1), [vec![none; 3], vec![none, blue, redder[2]]]);
    }

    /// a cel's own opacity and its layer's both fade it, and gray pixels are a gray and how much of it
    #[test]
    fn gray_pixels_and_faded_cels() {
        let got = all(&canvas([2, 1, 16], 0, 1, &[(50, vec![layer(1, 0, 0, 128), art(0, [0, 0], 128, 2, [2, 1], &[90, 255, 30, 0])])])).unwrap();
        assert_eq!((got[0].0.get_pixel(0, 0).0, got[0].0.get_pixel(1, 0).0[3]), ([90, 90, 90, 64], 0));
        // (a file that says its layers' opacity is not in use has only the cel's)
        let got = all(&canvas([2, 1, 16], 0, 0, &[(50, vec![layer(1, 0, 0, 128), art(0, [0, 0], 128, 2, [2, 1], &[90, 255, 30, 0])])])).unwrap();
        assert_eq!(got[0].0.get_pixel(0, 0).0, [90, 90, 90, 128]);
    }

    /// the older palettes: colors skipped to, of eight bits or of six, and left alone beside a newer one
    #[test]
    fn the_older_palettes_are_read_where_there_is_no_newer_one() {
        let old = |kind: u16| chunk(kind, [words(&[2]), vec![1, 1, 63, 32, 16], vec![0, 1, 1, 2, 3]].concat());
        let draw = |chunks: Vec<Vec<u8>>| {
            let got = all(&canvas([2, 1, 8], 0, 0, &[(50, [chunks, vec![layer(1, 0, 0, 255), art(0, [0, 0], 255, 0, [2, 1], &[1, 2])]].concat())])).unwrap();
            [got[0].0.get_pixel(0, 0).0, got[0].0.get_pixel(1, 0).0]
        };
        assert_eq!(draw(vec![old(0x0004)]), [[63, 32, 16, 255], [1, 2, 3, 255]]);
        assert_eq!(draw(vec![old(0x0011)]), [[255, 130, 65, 255], [4, 8, 12, 255]]);
        assert_eq!(draw(vec![palette(&PAINT), old(0x0004)]), [PAINT[1], PAINT[2]]);
    }

    /// a layer of tiles: each one as it is, turned over either way, on its side, and the empty one
    #[test]
    fn a_layer_of_tiles_draws_each_as_it_is_turned() {
        let [a, b, c, d] = PAINT;
        let tiles = [[[0u8; 4]; 4], [a, b, c, d], [d, d, a, a]].concat().concat();
        let held = packed(&tiles);
        let u32s = |v: &[u32]| v.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        let set = chunk(0x2023, [u32s(&[7, 2 | 4, 3]), words(&[2, 2]), vec![0; 16], words(&[1]), b"t".to_vec(), u32s(&[held.len() as u32]), held].concat());
        let of = chunk(0x2004, [words(&[1, 2, 0, 0, 0, 0]), vec![255, 0, 0, 0, 0, 0], u32s(&[7])].concat());
        let (x, y, side) = (0x2000_0000u32, 0x4000_0000u32, 0x8000_0000u32);
        let cells = u32s(&[1, 1 | x, 1 | y, 1 | side, 1 | side | x, 0, 2, 9]);
        let map = chunk(0x2005, [words(&[0, 0, 0]), vec![255], words(&[3, 0]), vec![0; 5], words(&[4, 2, 32]), u32s(&[0x1FFF_FFFF, x, y, side]), vec![0; 10], packed(&cells)].concat());
        let got = all(&canvas([8, 4, 32], 0, 1, &[(50, vec![set, of, map])])).unwrap().remove(0).0;
        let rows: Vec<String> = got.rows().map(|r| r.map(|p| PAINT.iter().position(|c| *c == p.0).map_or('.', |i| b"ABCD"[i] as char)).collect()).collect();
        // (on its side and turned over: a quarter turn to the right)
        assert_eq!(rows, ["ABBACDAC", "CDDCABBD", "CA..DD..", "DB..AA.."]);
    }
}

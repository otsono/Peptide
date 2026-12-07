//! code and pictures of our own, added to a package: a block of compiled code, pictures its
//! classes are linked to, and a call into it at the start of a method the package already has.
//! the tags go in the first frame, the code before the links that name its classes
//! (docs/SSF2_PACKAGE_FORMAT.md).

use crate::abc_codec::{self, TraitKindData};
use crate::clip_write::{next_id, tag_ranges};
use anyhow::{anyhow, bail, Result};
use std::io::Write;

/// the longest side a picture of a package can have
pub const MAX_SIDE: u32 = 8191;

/// a picture a class of the added code is linked to (a `BitmapData` of its own)
pub struct Picture {
    pub class: String,
    pub width: u32,
    pub height: u32,
    /// straight (not premultiplied) RGBA, row by row
    pub rgba: Vec<u8>,
}

/// the package with `abc` added as a code block of its own and each picture linked to its class
pub fn add_code(swf_bytes: &[u8], name: &str, abc: &[u8], pictures: &[Picture]) -> Result<Vec<u8>> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let data = &buf.data;
    let ranges = tag_ranges(data)?;
    let code_of = |a: usize| u16::from_le_bytes([data[a], data[a + 1]]) >> 6;
    // (just before the first frame is shown)
    let first_frame = ranges.iter().position(|&(a, _)| code_of(a) == 1).ok_or_else(|| anyhow!("the package shows no frame"))?;
    let mut id = next_id(data, &ranges)?;
    let mut added = Vec::new();
    let mut links: Vec<(u16, String)> = Vec::new();
    for p in pictures {
        if p.rgba.len() != (p.width * p.height * 4) as usize { bail!("picture {} is not {}x{}", p.class, p.width, p.height); }
        // (the most a picture of a package can be on a side)
        if !(1..=MAX_SIDE).contains(&p.width) || !(1..=MAX_SIDE).contains(&p.height) { bail!("picture {} is {}x{}: a package's pictures are 1 to {MAX_SIDE} on a side", p.class, p.width, p.height); }
        // ARGB, each colour already multiplied by its alpha, compressed
        let mut argb = Vec::with_capacity(p.rgba.len());
        for px in p.rgba.chunks(4) {
            let a = px[3] as u32;
            let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            argb.extend_from_slice(&[px[3], m(px[0]), m(px[1]), m(px[2])]);
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&argb)?;
        let packed = z.finish()?;
        let mut body = Vec::with_capacity(packed.len() + 7);
        body.extend_from_slice(&id.to_le_bytes());
        body.push(5);
        body.extend_from_slice(&(p.width as u16).to_le_bytes());
        body.extend_from_slice(&(p.height as u16).to_le_bytes());
        body.extend_from_slice(&packed);
        added.extend(long_tag(36, &body));
        links.push((id, p.class.clone()));
        id = id.checked_add(1).ok_or_else(|| anyhow!("the package has no character id left for a picture"))?;
    }
    let mut body = Vec::with_capacity(abc.len() + name.len() + 5);
    body.extend_from_slice(&1u32.to_le_bytes());           // (its scripts run when a name they define is first looked up)
    body.extend_from_slice(name.as_bytes());
    body.push(0);
    body.extend_from_slice(abc);
    added.extend(long_tag(82, &body));
    if !links.is_empty() {
        let mut body = Vec::new();
        body.extend_from_slice(&(links.len() as u16).to_le_bytes());
        for (id, class) in &links { body.extend_from_slice(&id.to_le_bytes()); body.extend_from_slice(class.as_bytes()); body.push(0); }
        added.extend(long_tag(76, &body));
    }
    let mut out = Vec::with_capacity(data.len() + added.len() + 2);
    for (i, (a, b)) in ranges.iter().enumerate() {
        if i == first_frame { out.extend_from_slice(&added); }
        out.extend_from_slice(&data[*a..*b]);
    }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok(swf_out)
}

fn long_tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.extend_from_slice(&((code << 6) | 0x3f).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// the package with a call to `package.class.method(this)` put at the start of `member`, on every
/// class of its code that extends `base` and has a `member` of its own. gives back the classes called from.
pub fn call_from(swf_bytes: &[u8], base: &str, member: &str, (package, class, method): (&str, &str, &str)) -> Result<(Vec<u8>, Vec<String>)> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let data = &buf.data;
    let ranges = tag_ranges(data)?;
    let mut hooked = Vec::new();
    let mut out = Vec::with_capacity(data.len() + 256);
    for &(a, b) in &ranges {
        let head = u16::from_le_bytes([data[a], data[a + 1]]);
        let body_at = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
        if head >> 6 != 82 { out.extend_from_slice(&data[a..b]); continue; }
        let body = &data[body_at..b];
        let name_end = 4 + body[4..].iter().position(|c| *c == 0).ok_or_else(|| anyhow!("a code block's name runs on"))?;
        let mut abc = abc_codec::parse(&body[name_end + 1..])?;
        let mut touched = false;
        for ci in 0..abc.instances.len() {
            if abc.multiname_local(abc.instances[ci].super_name).as_deref() != Some(base) { continue; }
            let Some(m) = abc.instances[ci].traits.iter().find_map(|t| match t.data {
                TraitKindData::Method { method, .. } if abc.multiname_local(t.name).as_deref() == Some(member) => Some(method),
                _ => None,
            }) else { continue };
            let Some(bi) = abc.bodies.iter().position(|x| x.method == m) else { continue };
            let pkg = abc.intern_string(package);
            let pkg_ns = abc.intern_namespace(0x16, pkg);
            let cls = abc.intern_string(class);
            let q = abc.intern_qname(pkg_ns, cls);
            let public = abc.intern_string("");
            let public_ns = abc.intern_namespace(0x16, public);
            let meth = abc.intern_string(method);
            let mq = abc.intern_qname(public_ns, meth);
            // findpropstrict q; getproperty q; getlocal0; callpropvoid mq 1
            let mut code = vec![0x5d];
            u30(&mut code, q);
            code.push(0x66);
            u30(&mut code, q);
            code.push(0xd0);
            code.push(0x4f);
            u30(&mut code, mq);
            u30(&mut code, 1);
            let body = &mut abc.bodies[bi];
            let n = code.len() as u32;
            code.extend_from_slice(&body.code);
            body.code = code;
            for e in &mut body.exceptions { e.from += n; e.to += n; e.target += n; }
            body.max_stack = body.max_stack.max(2);
            body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1);
            touched = true;
            hooked.push(abc.multiname_local(abc.instances[ci].name).unwrap_or_default());
        }
        if !touched { out.extend_from_slice(&data[a..b]); continue; }
        let mut nb = body[..name_end + 1].to_vec();
        nb.extend(abc_codec::write(&abc));
        out.extend(long_tag(82, &nb));
    }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, hooked))
}

fn u30(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 { b |= 0x80; }
        out.push(b);
        if v == 0 { break; }
    }
}

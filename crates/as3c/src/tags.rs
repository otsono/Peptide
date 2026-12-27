//! a movie's top-level tags, as bytes.

use anyhow::{anyhow, bail, Result};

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

/// a tag with its length written in full
pub fn long_tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.extend_from_slice(&((code << 6) | 0x3f).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// a code block's tag
pub fn code_tag(name: &str, abc: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(abc.len() + name.len() + 5);
    body.extend_from_slice(&1u32.to_le_bytes());           // (its scripts run when a name they define is first looked up)
    body.extend_from_slice(name.as_bytes());
    body.push(0);
    body.extend_from_slice(abc);
    long_tag(82, &body)
}

/// the movie with the tags in `added` put just before its first frame is shown
pub fn before_first_frame(swf_bytes: &[u8], added: &[u8]) -> Result<Vec<u8>> {
    let buf = swf::decompress_swf(swf_bytes)?;
    let data = &buf.data;
    let ranges = tag_ranges(data)?;
    let first_frame = ranges.iter().position(|&(a, _)| u16::from_le_bytes([data[a], data[a + 1]]) >> 6 == 1).ok_or_else(|| anyhow!("the package shows no frame"))?;
    let mut out = Vec::with_capacity(data.len() + added.len() + 2);
    for (i, (a, b)) in ranges.iter().enumerate() {
        if i == first_frame { out.extend_from_slice(added); }
        out.extend_from_slice(&data[*a..*b]);
    }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok(swf_out)
}

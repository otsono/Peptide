use anyhow::{anyhow, Result};
use flate2::read::ZlibDecoder;
use std::io::Read;

/// Decompress SSF to raw SWF bytes.
/// Handles four cases:
///   1. Already a raw SWF (FWS/CWS/ZWS magic) — pass through as-is
///   2. SSF2 `DAT*.ssf` container: a raw zlib stream wrapping a small index header
///      followed by a single embedded SWF — unwrap to that inner SWF
///   3. SSF-wrapped: 4-byte SWF length + 4-byte garbage header size + zlib payload
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 3 {
        return Err(anyhow!("File too small"));
    }

    // Check if it's already a raw SWF
    match [data[0], data[1], data[2]] {
        [b'F', b'W', b'S'] | [b'C', b'W', b'S'] | [b'Z', b'W', b'S'] => {
            log::debug!("File is already a raw SWF, skipping SSF decompression");
            return Ok(as_flash_reads(data.to_vec()));
        }
        _ => {}
    }

    // SSF2 ships its characters/stages/items as `DAT<n>.ssf` archives. Each one is
    // a *raw* zlib stream (starting at offset 0, no SSF preamble) that inflates to:
    //   u32 BE  inner SWF length
    //   u32 BE  index entry count N
    //   N × u32 BE  exported symbol ids carried by this archive
    //   <inner SWF>  (exactly `inner SWF length` bytes)
    // The embedded SWF is the same pre-decompiled character SWF the rest of the
    // pipeline already understands, so we just hand it back. Detection is by trial:
    // we only treat the file as a DAT archive if the inflate succeeds *and* the
    // index header points at a valid SWF, which keeps the SSF-wrapped format below
    // from ever being misread.
    if let Some(inner_swf) = try_extract_dat(data) {
        log::info!(
            "SSF2 DAT archive detected — extracted embedded SWF ({} bytes)",
            inner_swf.len()
        );
        return Ok(as_flash_reads(inner_swf));
    }

    if data.len() < 8 {
        return Err(anyhow!("SSF too small (< 8 bytes)"));
    }

    let swf_len = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let header_size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;

    log::debug!("SSF: expected SWF length = {}, garbage header size = {}", swf_len, header_size);

    // Guard against integer overflow on 32-bit targets where usize == u32:
    // an attacker-controlled header_size near usize::MAX could wrap with
    // `8 + header_size` and land back inside the buffer.
    let compressed_start = match 8usize.checked_add(header_size) {
        Some(s) => s,
        None => return Err(anyhow!(
            "SSF header_size {} overflows when added to fixed 8-byte preamble",
            header_size
        )),
    };
    if compressed_start > data.len() {
        return Err(anyhow!("SSF header_size {} extends past end of file", header_size));
    }

    let compressed_data = &data[compressed_start..];
    log::debug!("Compressed payload: {} bytes starting at offset {}", compressed_data.len(), compressed_start);

    // Try zlib decompression first
    let mut decoder = ZlibDecoder::new(compressed_data);
    let mut swf = Vec::with_capacity(swf_len.min(64 * 1024 * 1024));
    match decoder.read_to_end(&mut swf) {
        Ok(_) => {
            log::debug!("Zlib decompressed to {} bytes (expected {})", swf.len(), swf_len);
        }
        Err(e) => {
            // Already uncompressed? Check if it starts with FWS magic
            if compressed_data.starts_with(b"FWS") {
                log::debug!("Payload already uncompressed (FWS magic)");
                swf = compressed_data.to_vec();
            } else {
                return Err(anyhow!("Failed to decompress SSF payload: {}", e));
            }
        }
    }

    // Validate SWF magic bytes
    if swf.len() < 3 {
        return Err(anyhow!("Decompressed SWF too small ({} bytes)", swf.len()));
    }
    match [swf[0], swf[1], swf[2]] {
        [b'F', b'W', b'S'] => log::debug!("SWF magic: FWS (uncompressed)"),
        [b'C', b'W', b'S'] => log::debug!("SWF magic: CWS (zlib-compressed SWF)"),
        [b'Z', b'W', b'S'] => log::debug!("SWF magic: ZWS (LZMA-compressed SWF)"),
        other => return Err(anyhow!("Invalid SWF magic bytes: {:?}", other)),
    }

    Ok(as_flash_reads(swf))
}

/// a SWF as Flash Player reads it. a `PlaceObject3` can carry the has-image flag without the
/// has-class-name flag (some tools leave it on a tag that only moves its object). the player reads
/// a class name only where the tag says it has one; the SWF reader also reads one for an image
/// placed with no character id, and runs off the end of such a tag. the image flag is cleared
/// there (in sprites too), so every reader reads the tag as the player does. a tag that places a
/// character keeps it: with a character id the flag is what has the player draw a bitmap placed
/// by its id, and the reader reads no class name for it. a zlib-compressed SWF
/// comes back uncompressed; anything that isn't a whole SWF comes back as it was.
pub fn as_flash_reads(swf: Vec<u8>) -> Vec<u8> {
    let mut swf = match swf.get(..3) {
        Some(b"CWS") if swf.len() > 8 => {
            let mut body = Vec::new();
            if ZlibDecoder::new(&swf[8..]).read_to_end(&mut body).is_err() { return swf; }
            let mut out = Vec::with_capacity(body.len() + 8);
            out.extend_from_slice(b"FWS");
            out.push(swf[3]);
            out.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        }
        Some(b"FWS") if swf.len() > 9 => swf,
        _ => return swf,
    };
    // (past the frame size, a rectangle of 5-bit-counted fields, and the frame rate and count)
    let bits = (swf[8] >> 3) as usize;
    let start = 8 + (5 + 4 * bits).div_ceil(8) + 4;
    let mut open = vec![swf.len()];
    let mut at = start;
    while let Some(&end) = open.last() {
        if at + 2 > end { open.pop(); at = end; continue; }
        let head = u16::from_le_bytes([swf[at], swf[at + 1]]);
        let (code, mut len, mut body) = (head >> 6, (head & 0x3f) as usize, at + 2);
        if len == 0x3f {
            if body + 4 > end { open.pop(); at = end; continue; }
            len = u32::from_le_bytes([swf[body], swf[body + 1], swf[body + 2], swf[body + 3]]) as usize;
            body += 4;
        }
        let next = body.saturating_add(len).min(end);
        match code {
            // a sprite's own tags, after its id and frame count
            39 if body + 4 <= next => { open.push(next); at = body + 4; continue; }
            // has image (0x10) without has class name (0x08) or a character (0x02)
            70 if body + 2 <= next => {
                let more = swf[body + 1];
                if more & 0x10 != 0 && more & 0x08 == 0 && swf[body] & 0x02 == 0 { swf[body + 1] = more & !0x10; }
            }
            0 => { open.pop(); at = end; continue; }
            _ => {}
        }
        at = next;
        if at >= end { open.pop(); }
    }
    swf
}

/// Upper bound on the DAT index-entry count. Real archives top out around a
/// dozen entries; this only guards a misread `count` from forcing a huge
/// allocation / out-of-bounds slice before we can reject a non-DAT file.
const DAT_MAX_INDEX_ENTRIES: u32 = 4096;

/// Try to read `data` as an SSF2 `DAT*.ssf` archive and return the embedded SWF.
///
/// Returns `None` (never an error) for anything that isn't a DAT archive, so the
/// caller can cleanly fall through to the other SSF layouts. The whole detection
/// is validation-gated: we require a clean zlib inflate, a self-consistent index
/// header, and a real SWF magic at the computed offset before committing — so the
/// SSF-wrapped format (whose leading bytes are a little-endian length, not a zlib
/// stream) is never mistaken for a DAT archive.
/// a `DAT*.ssf` archive with its SWF replaced: the same index the archive carried, the new SWF
/// after it, compressed the way the game reads it. `None` when `original` is not such an archive.
pub fn rewrap_dat(original: &[u8], swf: &[u8]) -> Option<Vec<u8>> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    try_extract_dat(original)?;
    let mut buf = Vec::new();
    ZlibDecoder::new(original).read_to_end(&mut buf).ok()?;
    let count = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
    let header = 8 + count * 4;
    let mut raw = Vec::with_capacity(header + swf.len());
    raw.extend_from_slice(&(swf.len() as u32).to_be_bytes());
    raw.extend_from_slice(&buf[4..header]);
    raw.extend_from_slice(swf);
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw).ok()?;
    enc.finish().ok()
}

/// a package with its SWF replaced, in the container `original` came in: a `DAT*.ssf` archive,
/// the length-and-header wrapper (its header kept as it was), or a bare SWF.
pub fn rewrap(original: &[u8], swf: &[u8]) -> Vec<u8> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    if let Some(dat) = rewrap_dat(original, swf) { return dat; }
    let bare = original.len() >= 3 && matches!(&original[..3], b"FWS" | b"CWS" | b"ZWS");
    if !bare && original.len() >= 8 {
        let header = u32::from_le_bytes([original[4], original[5], original[6], original[7]]) as usize;
        if let Some(end) = 8usize.checked_add(header).filter(|e| *e <= original.len()) {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            if enc.write_all(swf).is_ok() {
                if let Ok(z) = enc.finish() {
                    let mut out = Vec::with_capacity(end + z.len());
                    out.extend_from_slice(&(swf.len() as u32).to_le_bytes());
                    out.extend_from_slice(&original[4..end]);
                    out.extend_from_slice(&z);
                    return out;
                }
            }
        }
    }
    swf.to_vec()
}

fn try_extract_dat(data: &[u8]) -> Option<Vec<u8>> {
    // zlib stream header: CM=8 (deflate) and the 16-bit big-endian (CMF,FLG) is a
    // multiple of 31. This is a cheap pre-filter; the inflate below is the real test.
    if data.len() < 2 || data[0] & 0x0f != 0x08 {
        return None;
    }
    if !((data[0] as u16) << 8 | data[1] as u16).is_multiple_of(31) {
        return None;
    }

    let mut decoder = ZlibDecoder::new(data);
    let mut buf = Vec::new();
    if decoder.read_to_end(&mut buf).is_err() {
        return None;
    }

    // Need at least the two leading u32s (inner length + entry count).
    if buf.len() < 8 {
        return None;
    }
    let inner_len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let count = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    if count > DAT_MAX_INDEX_ENTRIES {
        return None;
    }

    // Header = the two u32s + `count` u32 index entries. The remainder must be
    // exactly the embedded SWF.
    let header_size = 8usize.checked_add((count as usize).checked_mul(4)?)?;
    let end = header_size.checked_add(inner_len)?;
    if end != buf.len() {
        return None;
    }

    let inner = &buf[header_size..end];
    if inner.len() < 3 {
        return None;
    }
    match [inner[0], inner[1], inner[2]] {
        [b'F', b'W', b'S'] | [b'C', b'W', b'S'] | [b'Z', b'W', b'S'] => Some(inner.to_vec()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    /// Build a fake DAT archive: zlib( [be inner_len][be count][count entries][swf] ).
    fn make_dat(inner_swf: &[u8], entries: &[u32]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&(inner_swf.len() as u32).to_be_bytes());
        payload.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for e in entries {
            payload.extend_from_slice(&e.to_be_bytes());
        }
        payload.extend_from_slice(inner_swf);

        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&payload).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn extracts_inner_swf_from_dat() {
        // A minimal but valid SWF header: FWS, version, file length, then padding.
        let mut swf = b"FWS\x0f".to_vec();
        swf.extend_from_slice(&[0u8; 64]);
        let dat = make_dat(&swf, &[0x194f, 0xb4e, 0xebc, 0x6a9]);

        let out = decompress(&dat).expect("DAT should decompress");
        assert_eq!(out, swf, "extracted SWF must be byte-identical to the embedded one");
    }

    #[test]
    fn dat_with_no_index_entries() {
        let mut swf = b"FWS\x06".to_vec();
        swf.extend_from_slice(&[0u8; 16]);
        let dat = make_dat(&swf, &[]);
        assert_eq!(decompress(&dat).unwrap(), swf);
    }

    #[test]
    fn raw_swf_passes_through_untouched() {
        let mut swf = b"FWS\x0f".to_vec();
        swf.extend_from_slice(&[1u8; 32]);
        assert_eq!(decompress(&swf).unwrap(), swf);
    }

    #[test]
    fn zlib_stream_that_isnt_a_dat_is_rejected() {
        // Valid zlib, but the inflated bytes are not a DAT (no SWF magic at offset).
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"not a dat archive, just some compressed text padding...")
            .unwrap();
        let blob = enc.finish().unwrap();
        assert!(try_extract_dat(&blob).is_none());
    }

    #[test]
    fn truncated_dat_is_rejected() {
        let mut swf = b"FWS\x0f".to_vec();
        swf.extend_from_slice(&[0u8; 64]);
        let dat = make_dat(&swf, &[1, 2]);
        // Lopping bytes off the compressed stream must not panic, just decline.
        assert!(try_extract_dat(&dat[..dat.len() / 2]).is_none());
    }
}


#[cfg(test)]
mod flash_reads_tests {
    /// a tag that only moves its object, with the image flag and no class name: the flag is
    /// cleared, inside a sprite as at the top, and nothing else moves. a tag placing a bitmap by
    /// its id keeps the flag
    #[test]
    fn an_image_flag_with_no_class_name_is_read_as_flash_reads_it() {
        let place = |flags: u8, flags2: u8| -> Vec<u8> { let body = [flags, flags2, 1, 0, 7, 0]; let mut t = ((70u16 << 6) | body.len() as u16).to_le_bytes().to_vec(); t.extend_from_slice(&body); t };
        let mut sprite_body = vec![5u8, 0, 1, 0];
        sprite_body.extend(place(0x01, 0x10));
        sprite_body.extend(place(0x03, 0x10));
        sprite_body.extend_from_slice(&[0, 0]);
        let mut tags = ((39u16 << 6) | 0x3f).to_le_bytes().to_vec();
        tags.extend_from_slice(&(sprite_body.len() as u32).to_le_bytes());
        tags.extend(sprite_body);
        tags.extend(place(0x01, 0x18));
        tags.extend_from_slice(&[0, 0]);
        // (a frame size of 0-bit fields: one byte, then the rate and count)
        let mut swf = b"FWS\x0f".to_vec();
        let body: Vec<u8> = [vec![0u8], vec![0, 30, 1, 0], tags].concat();
        swf.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        swf.extend(body);
        let out = super::as_flash_reads(swf.clone());
        assert_eq!(out.len(), swf.len());
        let flags: Vec<u8> = out.windows(4).filter(|w| (w[0] == 0x01 || w[0] == 0x03) && w[2] == 1 && w[3] == 0).map(|w| w[1]).collect();
        assert_eq!(flags, vec![0x00, 0x10, 0x18], "the moving tag loses the image flag; the one placing a bitmap by id and the one with a class name keep it");
    }
}

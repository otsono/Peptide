//! SSF2's own content inventory: what exists, what each thing IS, and which file holds it.
//!
//! GROUND ZERO for a conversion. The game does not infer what a package is from its name, it
//! carries an inventory with the type stated, so reading that inventory needs no vocabulary and
//! cannot miss content whose author picked words we do not know.
//!
//! The decode chain, the cipher's quirks, and the type vocabulary are recorded in
//! `docs/SSF2_MANIFEST_INTERNALS.local.md`, which is deliberately untracked: detailed SSF2
//! internals do not belong in the repository, the same rule that applies to Fraymakers.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The decode keys are NOT carried here. They belong to the installed game, so they are recovered
/// from it: the movie's own constant pool is scanned for the shape a key has, and each candidate is
/// tried until one produces valid JSON. That keeps nothing of the game's in this repository, and it
/// survives the keys changing in a later build.
fn key_candidates(abc_blocks: &[Vec<u8>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for blk in abc_blocks {
        let Ok(abc) = crate::abc_parser::parse(blk) else { continue };
        for s in &abc.strings {
            let t: &str = s;
            // the shape: 8-4-4-4-12 hex with dashes
            let parts: Vec<&str> = t.split('-').collect();
            if parts.len() == 5
                && [8usize, 4, 4, 4, 12] == parts.iter().map(|p| p.len()).collect::<Vec<_>>()[..]
                && t.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            {
                out.push(t.to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Try every candidate key and keep the one that yields JSON.
fn decode_with_any_key(b64_text: &str, keys: &[String]) -> Result<serde_json::Value> {
    for k in keys {
        if let Ok(v) = decode_asset(b64_text, k) {
            if v.is_object() { return Ok(v); }
        }
    }
    Err(anyhow!("no key in the movie's own constants decoded this asset"))
}

/// One thing the game can load, exactly as the manifest states it.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Entry {
    /// The package's own filename (`lucario.ssf`).
    #[serde(default)]
    pub file: String,
    /// What it actually ships as (`DAT59.ssf`), which is what is on disk.
    #[serde(default, rename = "file_pub")]
    pub file_pub: String,
    #[serde(default)]
    pub guid: String,
    /// Display name, where the manifest carries one.
    #[serde(default)]
    pub name: String,
}

/// The inventory, by content type. Keys are CONTENT IDS (`lucario`, `finaldestination`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Inventory {
    #[serde(default)]
    pub character: BTreeMap<String, Entry>,
    #[serde(default)]
    pub stage: BTreeMap<String, Entry>,
    #[serde(default)]
    pub misc: BTreeMap<String, Entry>,
    #[serde(default)]
    pub extra: BTreeMap<String, Entry>,
    #[serde(default)]
    pub modes: BTreeMap<String, Entry>,
    #[serde(default)]
    pub menu: BTreeMap<String, Entry>,
    /// the game's music, a package to each track
    #[serde(default)]
    pub music: BTreeMap<String, Entry>,
}

fn b64_decode(text: &str) -> Result<Vec<u8>> {
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let (mut acc, mut bits, mut out) = (0u32, 0u32, Vec::new());
    for c in text.bytes() {
        let Some(v) = val(c) else { continue }; // whitespace and '=' padding
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// Base64, then subtract the cycling key. Both quirks below are reproduced rather than corrected,
/// because the game's output is what has to be matched. See the local notes.
fn decode_step(b64_text: &str, key: &str) -> Result<Vec<u8>> {
    let decoded = b64_decode(b64_text.trim())?;
    let chars: Vec<u8> = String::from_utf8(decoded)
        .map(|s| s.chars().map(|c| c as u32 as u8).collect())
        .unwrap_or_default();
    let kb: Vec<u8> = key.bytes().collect();
    let n = kb.len();
    Ok(chars.iter().enumerate()
        .map(|(i, c)| {
            let idx = if i % n == 0 { n - 1 } else { (i % n) - 1 };
            c.wrapping_sub(kb[idx])
        })
        .collect())
}

/// Decode one of the embedded JSON assets.
fn decode_asset(b64_text: &str, key: &str) -> Result<serde_json::Value> {
    let stage = decode_step(b64_text, key)?;
    let json = b64_decode(String::from_utf8_lossy(&stage).trim())?;
    serde_json::from_slice(&json).context("decoded manifest is not JSON")
}

/// The payload of the embedded asset whose class name contains `want`.
fn embedded_asset(swf_bytes: &[u8], want: &str) -> Result<String> {
    let buf = swf::decompress_swf(swf_bytes).map_err(|e| anyhow!("decompress: {e}"))?;
    let parsed = swf::parse_swf(&buf).map_err(|e| anyhow!("parse: {e}"))?;
    let mut id_for_class: Option<u16> = None;
    let mut blobs: BTreeMap<u16, Vec<u8>> = BTreeMap::new();
    for tag in &parsed.tags {
        match tag {
            swf::Tag::SymbolClass(links) => {
                for l in links {
                    let name = l.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string();
                    if name.contains(want) { id_for_class = Some(l.id); }
                }
            }
            swf::Tag::DefineBinaryData(b) => { blobs.insert(b.id, b.data.to_vec()); }
            _ => {}
        }
    }
    let id = id_for_class.ok_or_else(|| anyhow!("no embedded asset class matching {want:?}"))?;
    let blob = blobs.get(&id).ok_or_else(|| anyhow!("asset {want:?} has no binary data"))?;
    Ok(String::from_utf8_lossy(blob).to_string())
}

/// Read the whole inventory, following the boot manifest to the package that holds the rest.
/// `data_dir` is the game's data directory, where the shipped packages live.
pub fn read(ssf2_swf: &Path, data_dir: &Path) -> Result<Inventory> {
    let swf_bytes = std::fs::read(ssf2_swf)
        .with_context(|| format!("reading {}", ssf2_swf.display()))?;
    let boot_txt = embedded_asset(&swf_bytes, "manifestJSON")?;
    let keys = key_candidates(&crate::swf_parser::parse(&swf_bytes)?.abc_blocks);
    let boot = decode_with_any_key(&boot_txt, &keys)?;

    let mut inv: Inventory = serde_json::from_value(boot.clone()).unwrap_or_default();

    // The boot manifest carries no characters or stages: those are declared by the package it
    // names under `misc.mappings`, which is where the real inventory lives.
    let mapping_file = boot.get("misc")
        .and_then(|m| m.get("mappings"))
        .and_then(|m| m.get("file_pub").or_else(|| m.get("file")))
        .and_then(|f| f.as_str())
        .ok_or_else(|| anyhow!("boot manifest declares no misc.mappings package"))?;
    let mappings_path = data_dir.join(mapping_file);
    let raw = std::fs::read(&mappings_path)
        .with_context(|| format!("reading mappings package {}", mappings_path.display()))?;
    // a shipped package is a zlib stream around the movie
    let inner = inflate(&raw).unwrap_or(raw);
    let meta_txt = embedded_asset_scan(&inner)?;
    // the package's key is its own, so its constants are searched too
    let mut pkg_keys = keys.clone();
    if let Ok(parsed) = crate::swf_parser::parse(&inner) {
        pkg_keys.extend(key_candidates(&parsed.abc_blocks));
    }
    let meta = decode_with_any_key(&meta_txt, &pkg_keys)?;
    let full: Inventory = serde_json::from_value(meta).unwrap_or_default();
    if !full.character.is_empty() { inv.character = full.character; }
    if !full.stage.is_empty() { inv.stage = full.stage; }
    if !full.extra.is_empty() { inv.extra = full.extra; }
    if !full.music.is_empty() { inv.music = full.music; }
    Ok(inv)
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).ok()?;
    Some(out)
}

/// The mappings package does not present as a plain movie, so its embedded asset is found by its
/// SHAPE rather than by walking tags: one very long run of base64 text.
fn embedded_asset_scan(data: &[u8]) -> Result<String> {
    let mut best: (usize, usize) = (0, 0); // (start, len)
    let (mut start, mut len) = (0usize, 0usize);
    let is_b64 = |c: u8| c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'=';
    for (i, &c) in data.iter().enumerate() {
        if is_b64(c) {
            if len == 0 { start = i; }
            len += 1;
        } else {
            if len > best.1 { best = (start, len); }
            len = 0;
        }
    }
    if len > best.1 { best = (start, len); }
    if best.1 < 2000 { return Err(anyhow!("no embedded JSON asset found in mappings package")); }
    Ok(String::from_utf8_lossy(&data[best.0..best.0 + best.1]).to_string())
}

fn b64_encode(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= chunk.len() { out.push(ABC[(n >> (18 - 6 * k) & 63) as usize] as char) } else { out.push('=') }
        }
    }
    out
}

/// `decode_step` the other way: add the cycling key, then base64
fn encode_step(text: &[u8], key: &str) -> String {
    let kb: Vec<u8> = key.bytes().collect();
    let n = kb.len();
    let s: String = text.iter().enumerate().map(|(i, c)| {
        let idx = if i % n == 0 { n - 1 } else { (i % n) - 1 };
        char::from_u32(*c as u32 + kb[idx] as u32).unwrap_or('\0')
    }).collect();
    b64_encode(s.as_bytes())
}

/// `decode_asset` the other way
fn encode_asset(json: &serde_json::Value, key: &str) -> Result<String> {
    Ok(encode_step(b64_encode(&serde_json::to_vec(json)?).as_bytes(), key))
}

/// the mappings package as the game keeps it, and what it states (every fighter, stage and select
/// screen), so a copy can be made with something added
pub struct Mappings {
    /// the file the game reads it from, in its data directory
    pub file_pub: String,
    /// what it states, as the game reads it
    pub json: serde_json::Value,
    /// the package as it is on disk
    pub raw: Vec<u8>,
    key: String,
}

/// the installed game's mappings package
pub fn mappings(ssf2_swf: &Path, data_dir: &Path) -> Result<Mappings> {
    let swf_bytes = std::fs::read(ssf2_swf).with_context(|| format!("reading {}", ssf2_swf.display()))?;
    let boot = decode_with_any_key(&embedded_asset(&swf_bytes, "manifestJSON")?, &key_candidates(&crate::swf_parser::parse(&swf_bytes)?.abc_blocks))?;
    let file_pub = boot.get("misc").and_then(|m| m.get("mappings")).and_then(|m| m.get("file_pub").or_else(|| m.get("file")))
        .and_then(|f| f.as_str()).ok_or_else(|| anyhow!("boot manifest declares no misc.mappings package"))?.to_string();
    let raw = std::fs::read(data_dir.join(&file_pub)).with_context(|| format!("reading mappings package {file_pub}"))?;
    let swf = crate::ssf::decompress(&raw)?;
    let mut keys = key_candidates(&crate::swf_parser::parse(&swf_bytes)?.abc_blocks);
    keys.extend(key_candidates(&crate::swf_parser::parse(&swf)?.abc_blocks));
    let text = blob(&swf)?.1;
    let key = keys.iter().find(|k| decode_asset(&text, k).is_ok_and(|v| v.is_object())).cloned()
        .ok_or_else(|| anyhow!("no key in the game's own constants decoded the mappings"))?;
    let json = decode_asset(&text, &key)?;
    Ok(Mappings { file_pub, json, raw, key })
}

/// the package's one embedded data tag: where it is (start, end of the whole tag) and its text
fn blob(swf_bytes: &[u8]) -> Result<((usize, usize), String)> {
    let buf = swf::decompress_swf(swf_bytes).map_err(|e| anyhow!("decompress: {e}"))?;
    let data = &buf.data;
    let mut found = None;
    for (s, e) in crate::clip_write::tag_ranges(data)? {
        let head = u16::from_le_bytes([data[s], data[s + 1]]);
        if head >> 6 != 87 { continue }
        if found.is_some() { bail!("the mappings package holds more than one embedded asset") }
        let body = if head & 0x3f == 0x3f { s + 6 } else { s + 2 };
        // (the character id, then four reserved bytes)
        found = Some(((s, e), String::from_utf8_lossy(&data[body + 6..e]).to_string()));
    }
    found.ok_or_else(|| anyhow!("the mappings package holds no embedded asset"))
}

impl Mappings {
    /// the package with `json` in place of what it stated, in the container the game reads
    pub fn package(&self, json: &serde_json::Value) -> Result<Vec<u8>> {
        let swf_bytes = crate::ssf::decompress(&self.raw)?;
        let buf = swf::decompress_swf(&swf_bytes[..]).map_err(|e| anyhow!("decompress: {e}"))?;
        let data = &buf.data;
        let ((s, e), _) = blob(&swf_bytes)?;
        let head = u16::from_le_bytes([data[s], data[s + 1]]);
        let body = if head & 0x3f == 0x3f { s + 6 } else { s + 2 };
        let mut tag_body = data[body..body + 6].to_vec();
        tag_body.extend_from_slice(encode_asset(json, &self.key)?.as_bytes());
        let mut tags = data[..s].to_vec();
        tags.extend_from_slice(&(87u16 << 6 | 0x3f).to_le_bytes());
        tags.extend_from_slice(&(tag_body.len() as u32).to_le_bytes());
        tags.extend_from_slice(&tag_body);
        tags.extend_from_slice(&data[e..]);
        let h = &buf.header;
        let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
        let mut out = Vec::new();
        swf::write::write_swf_raw_tags(&header, &tags, &mut out).map_err(|e| anyhow!("writing the mappings: {e}"))?;
        crate::ssf::rewrap_dat(&self.raw, &out).ok_or_else(|| anyhow!("the mappings package is not in the container the game reads"))
    }
}

/// `json` (what the mappings state) with a fighter the game does not have: its entry as the game
/// keeps one, a place on the select screen (at the end of its shortest row, before the random
/// chip where that row holds it) and in the random pool. a fighter already there is left as it is.
pub fn add_fighter(json: &mut serde_json::Value, id: &str, entry: serde_json::Value) {
    let Some(all) = json.get_mut("character").and_then(|c| c.as_object_mut()) else { return };
    if all.contains_key(id) { return }
    let ids: Vec<String> = all.keys().cloned().collect();
    all.insert(id.to_string(), entry);
    if let Some(rows) = json.pointer_mut("/character_select_screen/rows").and_then(|r| r.as_array_mut()) {
        // (a chip that is not a fighter, the random one, stays at the end of its row)
        let is_fighter = |v: &serde_json::Value| v.as_str().is_some_and(|x| ids.iter().any(|i| i == x));
        if let Some(row) = rows.iter_mut().filter_map(|r| r.as_array_mut()).rev().min_by_key(|r| r.len()) {
            let at = row.iter().rposition(is_fighter).map_or(0, |i| i + 1);
            row.insert(at, serde_json::Value::String(id.to_string()));
        }
    }
    if let Some(pool) = json.pointer_mut("/random_characters/characters").and_then(|r| r.as_array_mut()) {
        pool.push(serde_json::Value::String(id.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_asset_encoded_decodes_to_what_it_was() {
        let v = serde_json::json!({"character": {"x": {"file": "x.ssf", "name": "Éx"}}, "list": [1, 2, 3]});
        let key = "0123abcd-ef01-2345-6789-abcdef012345";
        assert_eq!(decode_asset(&encode_asset(&v, key).unwrap(), key).unwrap(), v);
        assert_eq!(b64_decode(&b64_encode(b"ab")).unwrap(), b"ab");
    }

    #[test]
    fn a_new_fighter_goes_on_the_shortest_row_before_the_random_chip() {
        let mut j = serde_json::json!({
            "character": {"a": {}, "b": {}, "c": {}},
            "character_select_screen": {"rows": [["a", "b"], ["c", "random"]]},
            "random_characters": {"characters": ["a", "b", "c"]},
        });
        add_fighter(&mut j, "n", serde_json::json!({"file": "n.ssf"}));
        assert_eq!(j["character_select_screen"]["rows"], serde_json::json!([["a", "b"], ["c", "n", "random"]]));
        assert_eq!(j["random_characters"]["characters"], serde_json::json!(["a", "b", "c", "n"]));
        assert_eq!(j["character"]["n"]["file"], "n.ssf");
        // (and one the game has is left alone)
        let before = j.clone();
        add_fighter(&mut j, "a", serde_json::json!({}));
        assert_eq!(j, before);
    }
}

//! A survey, not a gate: does the `swf` crate's tag writer keep what its reader read?
//!
//! Run with `--ignored --nocapture`. Every tag of a movie is written on its own with the crate's
//! writer and read back with its reader. Bytes are not compared, since the writer is free to
//! spell a shape or a matrix in different widths; what is compared is the tag that comes back.
//! a tag that fails to write, fails to read back, or reads back different is tallied by kind,
//! and the first of each kind is named so it can be looked at.
//!
//! The corpus sample is five stages and five characters; `SURVEY_ALL=1` reads every
//! package, and `SURVEY_DIR=<dir>` reads every package and movie under a directory.

mod common;

use std::collections::BTreeMap;
use swf::Tag;

fn kind(tag: &Tag) -> String {
    let text = format!("{tag:?}");
    text.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string()
}

/// `None` when the tag survives; otherwise what went wrong, with the kind of the tag at fault
/// (a sprite's own child when the sprite is what differs).
fn round_trip(tag: &Tag, version: u8) -> Option<(String, String)> {
    let mut out = Vec::new();
    if let Err(e) = swf::write::write_tag(tag, version, &mut out) {
        return Some((kind(tag), format!("did not write ({e})")));
    }
    let mut reader = swf::read::Reader::new(&out, version);
    let back = match reader.read_tag() {
        Ok(back) => back,
        Err(e) => return Some((kind(tag), format!("did not read back ({e})"))),
    };
    // compared as text as well, so a NaN does not make a tag unequal to itself
    if back == *tag || format!("{back:?}") == format!("{tag:?}") {
        return None;
    }
    if let Tag::DefineSprite(sprite) = tag {
        if let Some(inner) = sprite.tags.iter().find_map(|t| round_trip(t, version)) {
            return Some(inner);
        }
    }
    Some((kind(tag), "read back different".to_string()))
}

#[test]
#[ignore]
fn survey_tag_writer_round_trip() {
    let (mut movies, mut tags) = (0usize, 0usize);
    // (kind, what went wrong) -> (how many, the first place it was seen)
    let mut faults: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    common::for_each_survey_movie(&common::survey_sample(), |rel, bytes| {
        let Ok(buf) = swf::decompress_swf(bytes) else { println!("{rel}: not a movie"); return };
        let Ok(parsed) = swf::parse_swf(&buf) else { println!("{rel}: did not parse"); return };
        movies += 1;
        let version = parsed.header.version();
        for (i, tag) in parsed.tags.iter().enumerate() {
            tags += 1;
            *kinds.entry(kind(tag)).or_insert(0usize) += 1;
            if let Some(fault) = round_trip(tag, version) {
                let seen = faults.entry(fault).or_insert((0, format!("{rel} tag {i}")));
                seen.0 += 1;
            }
        }
    });

    for ((kind, what), (count, first)) in &faults {
        println!("{kind}: {what}, {count} times (first: {first})");
    }
    let tally: Vec<String> = kinds.iter().map(|(k, n)| format!("{k} {n}")).collect();
    println!("tags read: {}", tally.join(", "));
    println!("\n=== {movies} movies, {tags} top-level tags, {} kinds of fault ===", faults.len());
}

/// One tag's raw bytes split into (body, bytes after it), with the header taken off.
fn split_tag(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let head = u16::from_le_bytes([*data.first()?, *data.get(1)?]);
    let (len, at) = match head & 0x3f {
        0x3f => (u32::from_le_bytes(data.get(2..6)?.try_into().ok()?) as usize, 6),
        short => (short as usize, 2),
    };
    Some((data.get(at..at + len)?, &data[at + len..]))
}

#[derive(Default)]
struct Bytes {
    same: usize,
    same_length: usize,
    other_length: usize,
    first: String,
}

/// Walk a run of raw tags, rewriting each and holding the result against the bytes it came from.
/// A sprite is not compared whole: its children are walked, so a difference is named where it is.
fn compare_bytes(mut data: &[u8], version: u8, place: &str, tally: &mut BTreeMap<String, Bytes>) {
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
    let mut index = 0;
    while let Some((body, rest)) = split_tag(data) {
        let raw = &data[..data.len() - rest.len()];
        data = rest;
        index += 1;
        let Ok(tag) = swf::read::Reader::new(raw, version).read_tag() else { continue };
        if let Tag::DefineSprite(_) = tag {
            if body.len() >= 4 { compare_bytes(&body[4..], version, &format!("{place} sprite {index}"), tally); }
            continue;
        }
        let mut out = Vec::new();
        if swf::write::write_tag(&tag, version, &mut out).is_err() { continue; }
        let Some((wrote, _)) = split_tag(&out) else { continue };
        let entry = tally.entry(kind(&tag)).or_default();
        if wrote == body { entry.same += 1; continue; }
        if wrote.len() == body.len() { entry.same_length += 1 } else { entry.other_length += 1 }
        if entry.first.is_empty() {
            let at = body.iter().zip(wrote).position(|(a, b)| a != b).unwrap_or(body.len().min(wrote.len()));
            let from = at.saturating_sub(6);
            entry.first = format!("{place} tag {index}: {} bytes became {}, first at {at}: read [{}], wrote [{}]",
                body.len(), wrote.len(),
                hex(&body[from..(at + 10).min(body.len())]), hex(&wrote[from.min(wrote.len())..(at + 10).min(wrote.len())]));
        }
    }
}

/// Where the rewritten bytes of a tag are not the bytes that were read. Some of this is the
/// writer choosing its own widths; what is worth reading is a kind that has no widths to choose.
#[test]
#[ignore]
fn survey_tag_writer_bytes() {
    let mut tally: BTreeMap<String, Bytes> = BTreeMap::new();
    common::for_each_survey_movie(&common::survey_sample(), |rel, bytes| {
        let Ok(buf) = swf::decompress_swf(bytes) else { return };
        compare_bytes(&buf.data, buf.header.version(), rel, &mut tally);
    });
    for (kind, b) in &tally {
        if b.same_length + b.other_length == 0 { println!("{kind}: all {} identical", b.same); continue; }
        println!("{kind}: {} identical, {} differ in place, {} differ in length\n    {}",
            b.same, b.same_length, b.other_length, b.first);
    }
}

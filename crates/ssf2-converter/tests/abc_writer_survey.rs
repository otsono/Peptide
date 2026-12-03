//! A survey, not a gate: does the `swf` crate's ABC writer give back the bytes it read?
//!
//! Run with `--ignored --nocapture`. Each ABC block is read with the crate's reader, written with
//! its writer, and compared with the input. A block that does not come back identical is reported
//! with where the bytes first part and whether the rewritten block still READS as the same file,
//! which separates a different spelling of the same content from content that was lost.
//!
//! The interpreter movie this repo ships is always checked, so the survey says something on a
//! checkout with no corpus. The corpus sample is five stages and five characters.

mod common;

use swf::avm2::{read::Reader, write::Writer};

fn abc_blocks(swf_bytes: &[u8]) -> Vec<Vec<u8>> {
    let Ok(buf) = swf::decompress_swf(swf_bytes) else { return vec![] };
    let Ok(parsed) = swf::parse_swf(&buf) else { return vec![] };
    parsed.tags.iter().filter_map(|t| match t {
        swf::Tag::DoAbc2(a) => Some(a.data.to_vec()),
        swf::Tag::DoAbc(d) => Some(d.to_vec()),
        _ => None,
    }).collect()
}

/// What one block did on the way through the reader and back out of the writer.
enum Outcome {
    Identical,
    /// Different bytes; `same_content` is whether reading them gives the same file again.
    Differs { at: usize, before: usize, after: usize, same_content: bool },
    Failed(String),
}

fn round_trip(abc: &[u8]) -> Outcome {
    let parsed = match Reader::new(abc).read() {
        Ok(p) => p,
        Err(e) => return Outcome::Failed(format!("read: {e}")),
    };
    let mut out = Vec::new();
    if let Err(e) = Writer::new(&mut out).write(parsed.clone()) {
        return Outcome::Failed(format!("write: {e}"));
    }
    if out == abc { return Outcome::Identical; }
    let at = abc.iter().zip(out.iter()).position(|(a, b)| a != b)
        .unwrap_or(abc.len().min(out.len()));
    // compared as text, so a NaN in the double pool does not make a file unequal to itself
    let same_content = Reader::new(&out).read()
        .map(|again| format!("{again:?}") == format!("{parsed:?}"))
        .unwrap_or(false);
    Outcome::Differs { at, before: abc.len(), after: out.len(), same_content }
}

#[test]
#[ignore]
fn survey_writer_round_trip() {
    let mut movies: Vec<(String, Vec<u8>)> = Vec::new();

    let interp = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/ssf2_interp/peptide_interp.swf");
    if let Ok(bytes) = std::fs::read(&interp) {
        movies.push(("peptide_interp.swf".into(), bytes));
    }

    let dir = common::ssfs_dir();
    if dir.exists() {
        let stages = ["battlefield", "bombfactory", "crateria", "fourside", "huecomundo"]
            .iter().map(|s| format!("stages/{s}.ssf"));
        let chars = ["sandbag", "mario", "kirby", "zelda", "bowser"]
            .iter().map(|s| format!("{s}.ssf"));
        for rel in stages.chain(chars) {
            let Ok(raw) = std::fs::read(dir.join(&rel)) else { println!("{rel}: not in the corpus"); continue };
            let Ok(bytes) = ssf2_converter::ssf::decompress(&raw) else { println!("{rel}: did not unwrap"); continue };
            movies.push((rel, bytes));
        }
    } else {
        println!("no corpus at {}; checking the interpreter movie only", dir.display());
    }

    let (mut blocks, mut identical, mut respelled, mut lost, mut failed) = (0, 0, 0, 0, 0);
    for (name, bytes) in &movies {
        for (i, abc) in abc_blocks(bytes).iter().enumerate() {
            blocks += 1;
            match round_trip(abc) {
                Outcome::Identical => identical += 1,
                Outcome::Differs { at, before, after, same_content } => {
                    if same_content { respelled += 1 } else { lost += 1 }
                    println!("{name} block {i}: differs at byte {at} of {before} (rewritten: {after} bytes), {}",
                        if same_content { "reads back as the same file" } else { "READS BACK DIFFERENT" });
                }
                Outcome::Failed(e) => { failed += 1; println!("{name} block {i}: {e}"); }
            }
        }
    }
    println!("\n=== {} movies, {blocks} ABC blocks: {identical} identical, {respelled} same content in \
        different bytes, {lost} changed content, {failed} failed ===", movies.len());
}

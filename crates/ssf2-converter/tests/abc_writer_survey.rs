//! A survey, not a gate: does the `swf` crate's ABC writer give back the bytes it read?
//!
//! Run with `--ignored --nocapture`. Each ABC block is read with the crate's reader, written with
//! its writer, and compared with the input. A block that does not come back identical is reported
//! with where the bytes first part and whether the rewritten block still READS as the same file,
//! which separates a different spelling of the same content from content that was lost.
//!
//! The interpreter movie this repo ships is always checked, so the survey says something on a
//! checkout with no corpus. The corpus sample is five stages and five characters; `SURVEY_ALL=1`
//! reads every package, and `SURVEY_DIR=<dir>` reads every package and movie under a directory.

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
    // only the ABC blocks are kept, so a whole corpus does not sit in memory
    let mut movies: Vec<(String, Vec<Vec<u8>>)> = Vec::new();

    let interp = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/ssf2_interp/peptide_interp.swf");
    if let Ok(bytes) = std::fs::read(&interp) {
        movies.push(("peptide_interp.swf".into(), abc_blocks(&bytes)));
    }

    if common::ssfs_dir().exists() || std::env::var("SURVEY_DIR").is_ok() {
        common::for_each_survey_movie(&common::survey_sample(), |name, bytes| movies.push((name.to_string(), abc_blocks(bytes))));
    } else {
        println!("no corpus at {}; checking the interpreter movie only", common::ssfs_dir().display());
    }

    let mut total_bytes = 0usize;
    let (mut blocks, mut identical, mut respelled, mut lost, mut failed) = (0, 0, 0, 0, 0);
    for (name, abcs) in &movies {
        for (i, abc) in abcs.iter().enumerate() {
            blocks += 1;
            total_bytes += abc.len();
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
    println!("\n=== {} movies, {blocks} ABC blocks ({total_bytes} bytes): {identical} identical, {respelled} same content in \
        different bytes, {lost} changed content, {failed} failed ===", movies.len());
}

/// The same question one level down: a method body is opaque bytes to the block writer, so each
/// instruction is read with the crate's reader, written with its writer, and compared.
#[test]
#[ignore]
fn survey_instruction_round_trip() {
    use std::collections::BTreeMap;
    use swf::extensions::ReadSwfExt;

    let (mut bodies, mut instructions) = (0usize, 0usize);
    // (instruction, what went wrong) -> (how many, the first place it was seen)
    let mut faults: BTreeMap<(String, &'static str), (usize, String)> = BTreeMap::new();
    let mut seen_kinds: BTreeMap<String, usize> = BTreeMap::new();
    common::for_each_survey_movie(&common::survey_sample(), |rel, bytes| {
        for abc in abc_blocks(bytes) {
            let Ok(file) = Reader::new(&abc).read() else { continue };
            for (b, body) in file.method_bodies.iter().enumerate() {
                bodies += 1;
                let code = &body.code[..];
                let mut reader = Reader::new(code);
                while reader.pos(code) < code.len() {
                    let at = reader.pos(code);
                    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                    let place = |wrote: &[u8], end: usize| format!("{rel} body {b} at {at}: read [{}], wrote [{}]",
                        hex(&code[at..end.min(at + 16)]), hex(wrote));
                    let op = match reader.read_op() {
                        Ok(op) => op,
                        Err(_) => {
                            let fault = (format!("byte {:#04x}", code[at]), "did not read");
                            faults.entry(fault).or_insert_with(|| (0, place(&[], code.len()))).0 += 1;
                            break;
                        }
                    };
                    instructions += 1;
                    let text = format!("{op:?}");
                    let kind = text.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string();
                    *seen_kinds.entry(kind.clone()).or_insert(0) += 1;
                    let mut out = Vec::new();
                    let what = match Writer::new(&mut out).write_op(&op) {
                        Err(_) => "did not write",
                        Ok(()) if out != code[at..reader.pos(code)] => "wrote different bytes",
                        Ok(()) => continue,
                    };
                    faults.entry((kind, what)).or_insert_with(|| (0, place(&out, reader.pos(code)))).0 += 1;
                }
            }
        }
    });

    for ((kind, what), (count, first)) in &faults {
        println!("{kind}: {what}, {count} times (first: {first})");
    }
    println!("\n=== {bodies} method bodies, {instructions} instructions of {} kinds, {} kinds of fault ===",
        seen_kinds.len(), faults.len());
}

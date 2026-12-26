//! the whole output of one conversion held to a recorded copy, so any change to it is seen and read
//! as a diff. the scripts, stats, entities and notes are kept as text in `golden/hero`; the `.meta`
//! files (identities) as hashes in `golden/meta.txt`, which also lists the pictures and sounds by what
//! is in them.
//!
//! to record it anew after a change that is meant:
//! `PEPTIDE_RECORD_GOLDEN=1 cargo test -p ssf2_converter --test suite golden`
//! (it writes the files and fails, so recording is never a pass; run it again without)

use crate::common;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// what is kept as text, by its path in the project
fn kept(path: &str) -> bool { ["hx", "entity", "json", "palettes", "fraytools"].iter().any(|x| path.ends_with(&format!(".{x}"))) }

/// what a picture shows, not how it is packed: its size, its first pixel and its last (rgba), and
/// how many pixels each of its commonest colours has
fn picture(b: &[u8]) -> String {
    let img = image::load_from_memory(b).unwrap().to_rgba8();
    let hex = |p: &image::Rgba<u8>| p.0.iter().map(|c| format!("{c:02x}")).collect::<String>();
    let mut counts = BTreeMap::new();
    for p in img.pixels() { *counts.entry(hex(p)).or_insert(0) += 1; }
    let mut most: Vec<(String, i32)> = counts.into_iter().collect();
    most.sort_by_key(|(_, n)| -n);
    let (w, h) = img.dimensions();
    let most: String = most.iter().take(3).map(|(c, n)| format!(" {n}x{c}")).collect();
    format!("{w}x{h} from {} to {}:{most}", hex(img.get_pixel(0, 0)), hex(img.get_pixel(w - 1, h - 1)))
}

/// what a wav holds: its rate, channels, length and how loud it gets (of 128)
fn sound(b: &[u8]) -> String {
    let file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
    std::fs::write(file.path(), b).unwrap();
    let pcm = ssf2_converter::sound_extractor::decode_file(file.path()).unwrap();
    let loudest = pcm.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f64 / 256.0;
    format!("{} Hz, {} channel(s), {} long, {loudest:.0} loud", pcm.sample_rate, pcm.channels, pcm.samples.len() / pcm.channels as usize)
}

fn listed(files: &BTreeMap<String, Vec<u8>>) -> String {
    files.iter().filter(|(p, _)| !kept(p)).map(|(p, b)| {
        let what = match p.rsplit('.').next().unwrap() { "meta" => format!("{:x}", Sha256::digest(b))[..16].to_string(), "png" => picture(b), "wav" => sound(b), _ => "-".into() };
        format!("{p}: {what}\n")
    }).collect()
}

/// json written on one line, laid out over many
fn readable(text: String) -> String {
    if text.lines().count() > 1 { return text }
    serde_json::from_str::<serde_json::Value>(&text).map_or(text, |v| serde_json::to_string_pretty(&v).unwrap() + "\n")
}

/// where two texts part, with a few lines around it
fn parting(was: &str, now: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (was.lines().collect(), now.lines().collect());
    let at = (0..a.len().max(b.len())).find(|i| a.get(*i) != b.get(*i)).unwrap_or(0);
    let show = |l: &[&str], mark: &str| l.iter().skip(at).take(4).map(|l| format!("    {mark} {l}\n")).collect::<String>();
    format!("  from line {}\n{}{}", at + 1, show(&a, "-"), show(&b, "+"))
}

#[test]
fn the_hero_converts_as_recorded() {
    let home = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/suite/golden");
    let now: BTreeMap<String, Vec<u8>> = common::hero().files.iter().map(|(p, b)| (p.strip_prefix("hero/").expect("one project").to_string(), b.clone())).collect();
    let mut texts: BTreeMap<String, String> = now.iter().filter(|(p, _)| kept(p)).map(|(p, b)| (format!("hero/{p}"), readable(String::from_utf8(b.clone()).unwrap()))).collect();
    texts.insert("meta.txt".into(), listed(&now));
    if std::env::var("PEPTIDE_RECORD_GOLDEN").is_ok() {
        let _ = std::fs::remove_dir_all(home.join("hero"));
        for (p, t) in &texts {
            let to = home.join(p);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, t).unwrap();
        }
        panic!("recorded {} files in {}: read the diff, then run the tests again without PEPTIDE_RECORD_GOLDEN", texts.len(), home.display());
    }
    let was: BTreeMap<String, String> = common::files_in(&home).into_iter().map(|(p, b)| (p, String::from_utf8(b).unwrap())).collect();
    let mut wrong = String::new();
    for p in was.keys().chain(texts.keys()).collect::<std::collections::BTreeSet<_>>() {
        match (was.get(p), texts.get(p)) {
            (Some(_), None) => wrong += &format!("{p}: not written any more\n"),
            (None, Some(_)) => wrong += &format!("{p}: new\n"),
            (Some(a), Some(b)) if a != b => wrong += &format!("{p}: changed\n{}", parting(a, b)),
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "the conversion is not what was recorded (how to record it anew is at the top of golden.rs):\n{wrong}");
}

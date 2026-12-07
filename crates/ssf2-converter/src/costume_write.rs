//! a fighter's colours written back into the game's costume table: the other half of `palette_gen`.
//!
//! the table is one archive the game keeps for every fighter, so an edit makes a copy of it with
//! only the colours that changed given their new number, the same way `declared_write` gives a
//! stat its new number: every number of the code is tagged, the table read again the way an import
//! reads it, and each colour that differs lands on the instruction that pushed it. nothing here
//! knows how the table lays itself out.

use crate::abc_parser::{self, CostumeNumbers};
use crate::declared_write::{encode, origin_of, rewrite, tagged, write_u30};
use anyhow::Result;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const OP_PUSHINT: u8 = 0x2D;
const OP_PUSHUINT: u8 = 0x2E;

/// what a write did
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Written {
    /// each costume colour given a new number
    pub changed: Vec<String>,
    /// colour edits the table has no single number for
    pub not_written: Vec<String>,
}

/// the archive the game keeps its costume table in, among the files beside `dir`
pub fn table_near(dir: &Path) -> Option<PathBuf> { crate::convert::costume_source_near(dir) }

/// a palettes file's costumes: each one's name, and for each colour of the art (its RGB) the RGB
/// the costume makes it
fn costumes_of(palettes: &Value) -> (Vec<u32>, Vec<(String, Vec<u32>)>) {
    let rgb = |s: &str| u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok().map(|c| c & 0xFF_FFFF);
    let slots: Vec<(&str, u32)> = palettes["colors"].as_array().into_iter().flatten()
        .filter_map(|c| Some((c["$id"].as_str()?, rgb(c["color"].as_str()?)?))).collect();
    let maps = palettes["maps"].as_array().into_iter().flatten().filter_map(|m| {
        let by_slot: BTreeMap<&str, u32> = m["colors"].as_array().into_iter().flatten()
            .filter_map(|c| Some((c["paletteColorId"].as_str()?, rgb(c["targetColor"].as_str()?)?))).collect();
        Some((m["name"].as_str()?.to_string(), slots.iter().map(|(id, art)| by_slot.get(id).copied().unwrap_or(*art)).collect()))
    }).collect();
    (slots.iter().map(|s| s.1).collect(), maps)
}

/// the colour number `n` (as the code pushed it) is, as RGB
fn rgb_of(n: f64) -> u32 { (n as i64 as u32) & 0xFF_FFFF }

/// one colour of the table to set: costume `costume` of the fighter's list, its slot `slot`
#[derive(Clone, Debug)]
struct Want { costume: usize, slot: usize, value: f64, said: String }

/// the archive (as the game keeps it) with `fighter`'s costumes as the palettes file `now` has
/// them, where they differ from `was` (the file as imported); none when no colour of it changed.
pub fn write(archive: &[u8], fighter: &str, was: &Value, now: &Value) -> Result<(Option<Vec<u8>>, Written)> {
    let mut written = Written::default();
    let ((art_was, was_maps), (art_now, now_maps)) = (costumes_of(was), costumes_of(now));
    if art_was != art_now { written.not_written.push("the art's own colours (the palette's colours, not a costume's)".into()); }
    let was_by: BTreeMap<&str, &Vec<u32>> = was_maps.iter().map(|(n, c)| (n.as_str(), c)).collect();
    let now_by: BTreeMap<&str, &Vec<u32>> = now_maps.iter().map(|(n, c)| (n.as_str(), c)).collect();
    for n in was_by.keys().filter(|n| !now_by.contains_key(*n)) { written.not_written.push(format!("costume {n}: taken out (the table keeps it)")); }
    // each colour a costume changes: (costume, art RGB, RGB now)
    let mut edits: Vec<(String, u32, u32)> = Vec::new();
    for (name, colours) in &now_maps {
        let Some(old) = was_by.get(name.as_str()) else { written.not_written.push(format!("costume {name}: new (the table has no entry to put it in)")); continue };
        for (i, (c, o)) in colours.iter().zip(old.iter()).enumerate() {
            if c != o { if let Some(art) = art_was.get(i) { edits.push((name.clone(), *art, *c)); } }
        }
    }
    if edits.is_empty() { return Ok((None, written)) }

    let swf = crate::ssf::decompress(archive)?;
    let mut done: Vec<Want> = Vec::new();
    let out = crate::abc_inject::patch_bytes_with(&swf, |blocks| {
        for bi in 0..blocks.len() {
            let lossy = abc_parser::parse(&crate::abc_codec::write(blocks.block(bi)))?;
            let table = abc_parser::scan_costume_numbers(&lossy);
            let Some(key) = crate::palette_gen::costume_key(table.keys(), fighter) else { continue };
            let list: &Vec<CostumeNumbers> = &table[&key];
            let mut wants: Vec<Want> = Vec::new();
            for (name, art, rgb) in &edits {
                let Some(ci) = list.iter().position(|(c, _, rs)| c.name == *name && !rs.is_empty()) else {
                    written.not_written.push(format!("costume {name}: the table has none of that name for {key}"));
                    continue
                };
                let (_, cs, rs) = &list[ci];
                let Some(slot) = cs.iter().position(|n| rgb_of(*n) == *art) else {
                    written.not_written.push(format!("costume {name}: colour {art:06X} of the art is not one it swaps"));
                    continue
                };
                let old = rs[slot] as i64 as u32;
                if old & 0xFF_FFFF == *rgb { continue }
                let value = ((old & 0xFF00_0000) | rgb) as f64;
                wants.push(Want { costume: ci, slot, value, said: format!("costume {name}: {art:06X} worn as {rgb:06X} (was {:06X})", old & 0xFF_FFFF) });
            }
            if wants.is_empty() { break }
            let (t, origins) = tagged(&lossy);
            let tags = abc_parser::scan_costume_numbers(&t);
            let Some(tlist) = tags.get(&key) else { anyhow::bail!("the costume table reads differently with its numbers tagged") };
            // the instruction each wanted colour comes from, by body; two colours from one instruction have to agree
            let mut at: BTreeMap<usize, BTreeMap<usize, (f64, String)>> = BTreeMap::new();
            for w in wants {
                let tag = tlist.get(w.costume).and_then(|(_, _, rs)| rs.get(w.slot)).copied();
                let Some((o, negated)) = tag.and_then(|t| origin_of(t, &origins)) else {
                    written.not_written.push(format!("{} (worked out, not pushed as a number)", w.said));
                    continue
                };
                let v = if negated { -w.value } else { w.value };
                match at.entry(o.body).or_default().get(&o.at) {
                    Some((other, by)) if *other != v => { written.not_written.push(format!("{} (one number with {by})", w.said)); continue }
                    Some(_) => {}
                    None => { at.get_mut(&o.body).unwrap().insert(o.at, (v, w.said.clone())); }
                }
                written.changed.push(w.said.clone());
                done.push(w);
            }
            if at.is_empty() { break }
            let abc = blocks.block_mut(bi);
            for (body, list) in at {
                let code = &abc.bodies[body].code;
                let ops: Vec<(usize, u8)> = list.keys().map(|a| (*a, code[*a])).collect();
                let mut bytes: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
                for ((a, op), (v, _)) in ops.into_iter().zip(list.values()) {
                    // the kind of number it was pushed as, where the new one is one
                    let new = if op == OP_PUSHUINT && *v >= 0.0 && *v <= u32::MAX as f64 && v.fract() == 0.0 {
                        let u = *v as u32;
                        let idx = match abc.uints.iter().position(|x| *x == u) { Some(i) => i + 1, None => { abc.uints.push(u); abc.uints.len() } };
                        let mut b = vec![OP_PUSHUINT];
                        write_u30(&mut b, idx as u32);
                        b
                    } else if op == OP_PUSHINT && *v >= i32::MIN as f64 && *v <= i32::MAX as f64 && v.fract() == 0.0 {
                        let i = *v as i32;
                        let idx = match abc.ints.iter().position(|x| *x == i) { Some(k) => k + 1, None => { abc.ints.push(i); abc.ints.len() } };
                        let mut b = vec![OP_PUSHINT];
                        write_u30(&mut b, idx as u32);
                        b
                    } else {
                        encode(*v, false, &mut abc.doubles)
                    };
                    bytes.insert(a, new);
                }
                let b = &mut abc.bodies[body];
                let new = rewrite(&b.code, &mut b.exceptions, &bytes);
                b.code = new;
            }
            break
        }
        Ok(())
    })?;
    // (each colour written is read back the way an import reads it)
    if !done.is_empty() {
        let parsed = crate::swf_parser::parse(&out)?;
        let mut read: Option<Vec<CostumeNumbers>> = None;
        for block in &parsed.abc_blocks {
            let Ok(abc) = abc_parser::parse(block) else { continue };
            let t = abc_parser::scan_costume_numbers(&abc);
            if let Some(k) = crate::palette_gen::costume_key(t.keys(), fighter) { read = t.get(&k).cloned(); break }
        }
        let read = read.ok_or_else(|| anyhow::anyhow!("the costume table has no costumes for {fighter} read back"))?;
        for w in &done {
            let got = read.get(w.costume).and_then(|(_, _, rs)| rs.get(w.slot)).copied();
            if got.map(|g| g as i64 as u32) != Some(w.value as i64 as u32) { anyhow::bail!("{}: written, but the table reads {got:?}", w.said) }
        }
    }
    if written.changed.is_empty() { return Ok((None, written)) }
    Ok((Some(crate::ssf::rewrap(archive, &out)), written))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn palettes(red: &str) -> Value {
        json!({
            "colors": [{ "$id": "a", "color": "0xFF102030" }, { "$id": "b", "color": "0xFF405060" }],
            "maps": [
                { "name": "Default", "colors": [{ "paletteColorId": "a", "targetColor": "0xFFAA0000" }, { "paletteColorId": "b", "targetColor": "0xFF405060" }] },
                { "name": "Red", "colors": [{ "paletteColorId": "a", "targetColor": red }, { "paletteColorId": "b", "targetColor": "0xFF405060" }] },
            ]
        })
    }

    #[test]
    fn a_palettes_file_reads_as_each_costume_s_colour_for_each_colour_of_the_art() {
        let (art, maps) = costumes_of(&palettes("0xFFFF0000"));
        assert_eq!(art, vec![0x102030, 0x405060]);
        assert_eq!(maps[1], ("Red".to_string(), vec![0xFF0000, 0x405060]));
    }

    #[test]
    fn nothing_changed_writes_nothing_and_a_new_costume_is_said() {
        let (bytes, w) = write(&[], "mario", &palettes("0xFFFF0000"), &palettes("0xFFFF0000")).unwrap();
        assert!(bytes.is_none() && w.changed.is_empty() && w.not_written.is_empty());
        let mut now = palettes("0xFFFF0000");
        now["maps"].as_array_mut().unwrap().push(json!({ "name": "Mine", "colors": [] }));
        let (bytes, w) = write(&[], "mario", &palettes("0xFFFF0000"), &now).unwrap();
        assert!(bytes.is_none() && w.changed.is_empty() && w.not_written.iter().any(|n| n.contains("Mine")), "{w:?}");
    }
}

//! a fighter's colours written back into the game's costume table: the other half of `palette_gen`.
//!
//! the table is one archive the game keeps for every fighter, so an edit makes a copy of it with
//! only what changed: a colour is given its new number the same way `declared_write` gives a stat
//! its own (every number of the code tagged, the table read again the way an import reads it, and
//! each colour landing on the instruction that pushed it). a costume taken out is its statement
//! taken out of the code, and a new one is a copy of the statement of one the fighter has, with the
//! new costume's numbers in it. the fighter's whole list is read back afterwards, and every other
//! fighter's has to read as it did. nothing here knows how the table lays itself out.

use crate::abc_parser::{self, CostumeNumbers};
use crate::declared_write::{encode, instructions, origin_of, rewrite, tagged, write_u30, Origin};
use crate::disasm::{self, Ops};
use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const OP_PUSHINT: u8 = 0x2D;
const OP_PUSHUINT: u8 = 0x2E;

/// what a write did
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Written {
    /// what was written, said
    pub changed: Vec<String>,
    /// colour edits the table has no place for
    pub not_written: Vec<String>,
}

/// the archive the game keeps its costume table in, among the files beside `dir`
pub fn table_near(dir: &Path) -> Option<PathBuf> { crate::convert::costume_source_near(dir) }

/// the four lists of a costume: the in-match art's colours and what it swaps them for, then the
/// portrait's
const COLORS: usize = 0;
const REPLACEMENTS: usize = 1;
const PA_COLORS: usize = 2;
const PA_REPLACEMENTS: usize = 3;
fn list(n: &CostumeNumbers, l: usize) -> &Vec<f64> {
    match l { COLORS => &n.colors, REPLACEMENTS => &n.replacements, PA_COLORS => &n.pa_colors, _ => &n.pa_replacements }
}

fn rgb_of(n: f64) -> u32 { (n as i64 as u32) & 0xFF_FFFF }
fn hex(s: &str) -> Option<u32> { u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok().map(|c| c & 0xFF_FFFF) }

/// one colour slot of a palettes file: its id, its colour then and now, and the portrait colour it
/// stands for when it is one of the portrait's own slots
struct Slot { id: String, was: u32, now: u32, portrait: Option<u32> }

/// the id a costume of a palettes file is known by (its name, where it has none)
fn id_of(map: &Value) -> &str { map["$id"].as_str().or(map["name"].as_str()).unwrap_or_default() }

/// each costume of a palettes file, in order: its id, its name, and the colour it makes each slot
fn maps_of(p: &Value) -> Vec<(String, String, BTreeMap<String, u32>)> {
    p["maps"].as_array().into_iter().flatten().filter_map(|m| Some((id_of(m).to_string(), m["name"].as_str()?.to_string(),
        m["colors"].as_array().into_iter().flatten().filter_map(|c| Some((c["paletteColorId"].as_str()?.to_string(), hex(c["targetColor"].as_str()?)?))).collect()))).collect()
}

/// where a slot's colour sits in a costume: (list, index) for its swap colour, and for its own
fn places(s: &Slot, n: &CostumeNumbers) -> Vec<(usize, usize)> {
    let at = |l: usize, c: u32| list(n, l).iter().position(|x| rgb_of(*x) == c);
    match s.portrait {
        Some(pc) => at(PA_COLORS, pc).map(|k| vec![(PA_REPLACEMENTS, k)]).unwrap_or_default(),
        // (an in-match colour the portrait swaps the same way is one slot for both)
        None => [(COLORS, REPLACEMENTS), (PA_COLORS, PA_REPLACEMENTS)].iter().filter_map(|(c, r)| at(*c, s.was).map(|k| (*r, k))).collect(),
    }
}

/// what of the costumes the table has no place for, whichever way it states them: their names, and an
/// order other than its own with new ones at the end
fn names_and_order(was: &Value, now: &Value, written: &mut Written) {
    let list = |p: &Value| -> Vec<(String, String)> { p["maps"].as_array().into_iter().flatten().map(|m| (id_of(m).to_string(), m["name"].as_str().unwrap_or("costume").to_string())).collect() };
    let (was, now) = (list(was), list(now));
    for (id, name) in &now {
        if let Some((_, old)) = was.iter().find(|w| &w.0 == id && &w.1 != name) { written.not_written.push(format!("costume {old}: renamed {name}, and the game keeps no names for costumes")); }
    }
    let kept = was.iter().filter(|w| now.iter().any(|n| n.0 == w.0));
    let new = now.iter().filter(|n| !was.iter().any(|w| w.0 == n.0));
    if !kept.chain(new).map(|c| &c.0).eq(now.iter().map(|c| &c.0)) { written.not_written.push("the costumes' order: the game's list keeps its own, with new costumes at its end".into()); }
}

/// whether a fighter goes without a costume the project took out: its default and its teams' stay
fn may_go(n: &CostumeNumbers, written: &mut Written) -> bool {
    let stays = n.costume.team || n.costume.name == "Default";
    if stays { written.not_written.push(format!("costume {}: taken out, but it stays: a fighter needs its default and its teams' costumes", n.costume.name)); }
    !stays
}

/// one number of a costume to set: costume, list, index, the number, and what it is said as
#[derive(Clone, Debug)]
struct Want { costume: usize, list: usize, at: usize, value: f64, said: String }

/// the archive (as the game keeps it) with `fighter`'s costumes as the palettes file `now` has
/// them, where they differ from `was` (the file as imported). `portrait`: the slots that stand for
/// the portrait's own colours (`palette_gen::take_portrait_slots`). the archive comes back only
/// when something was written. a fighter the archive has no costumes for is given an entry of its
/// own with every costume of `now`, written the way the archive writes another fighter's.
pub fn write(archive: &[u8], fighter: &str, was: &Value, now: &Value, portrait: &BTreeMap<String, u32>) -> Result<(Option<Vec<u8>>, Written)> {
    let mut written = Written::default();
    if was == now { return Ok((None, written)) }
    // a fighter the table has nothing for is given an entry of its own: all its costumes are new
    // there, so nothing of it is compared with the import
    let swf = crate::ssf::decompress(archive)?;
    let absent = !crate::swf_parser::parse(&swf)?.abc_blocks.iter().filter_map(|b| abc_parser::parse(b).ok())
        .any(|a| crate::palette_gen::costume_key(abc_parser::scan_costume_numbers(&a).keys(), fighter).is_some());
    // a fighter whose costumes are colour settings over the whole art
    let blocks = crate::swf_parser::parse(&swf)?.abc_blocks;
    if !absent && blocks.iter().filter_map(|b| abc_parser::parse(b).ok()).any(|a| {
        let t = abc_parser::scan_costume_numbers(&a);
        crate::palette_gen::costume_key(t.keys(), fighter).is_some_and(|k| t[&k].iter().any(|n| !n.costume.adjust.is_empty()))
    }) { return write_settings(archive, &swf, fighter, was, now) }
    let colours = |p: &Value| -> BTreeMap<String, u32> { p["colors"].as_array().into_iter().flatten().filter_map(|c| Some((c["$id"].as_str()?.to_string(), hex(c["color"].as_str()?)?))).collect() };
    if absent {
        let worn = |p: &Value| maps_of(p).into_iter().map(|m| (m.0, m.2)).collect::<Vec<_>>();
        if colours(was) == colours(now) && worn(was) == worn(now) { names_and_order(was, now, &mut written); return Ok((None, written)) }
    } else { names_and_order(was, now, &mut written); }
    let was = if absent { now } else { was };
    let now_colours = colours(now);
    let slots: Vec<Slot> = was["colors"].as_array().into_iter().flatten().filter_map(|c| {
        let id = c["$id"].as_str()?.to_string();
        let w = hex(c["color"].as_str()?)?;
        Some(Slot { now: now_colours.get(&id).copied().unwrap_or(w), was: w, portrait: portrait.get(&id).copied(), id })
    }).collect();
    for id in now_colours.keys().filter(|id| !slots.iter().any(|s| &s.id == *id)) { written.not_written.push(format!("colour {id}: new to the palette (the art has no colour for it)")); }
    for s in slots.iter().filter(|s| !now_colours.contains_key(&s.id)) { written.not_written.push(format!("colour {:06X}: taken out of the palette, but the art has it and the costumes still swap it", s.portrait.unwrap_or(s.was))); }
    let (was_maps, now_maps) = (if absent { Vec::new() } else { maps_of(was) }, maps_of(now));
    let changed_art = slots.iter().any(|s| s.was != s.now);
    let gone: Vec<&String> = was_maps.iter().filter(|w| !now_maps.iter().any(|m| m.0 == w.0)).map(|w| &w.1).collect();
    let new: Vec<&(String, String, BTreeMap<String, u32>)> = now_maps.iter().filter(|m| !was_maps.iter().any(|w| w.0 == m.0)).collect();
    let recoloured: Vec<(&String, &BTreeMap<String, u32>, &BTreeMap<String, u32>)> = now_maps.iter()
        .filter_map(|(id, _, m)| was_maps.iter().find(|w| &w.0 == id).filter(|w| &w.2 != m).map(|w| (&w.1, &w.2, m))).collect();
    if !changed_art && gone.is_empty() && new.is_empty() && recoloured.is_empty() { return Ok((None, written)) }

    let mut expect: Option<(String, Vec<[Vec<f64>; 4]>, BTreeMap<String, Vec<CostumeNumbers>>)> = None;
    let out = crate::abc_inject::patch_bytes_with(&swf, |blocks| {
        for bi in 0..blocks.len() {
            let lossy = abc_parser::parse(&crate::abc_codec::write(blocks.block(bi)))?;
            let table = abc_parser::scan_costume_numbers(&lossy);
            // (one the table lacks is written as the table writes one it has: the first with a costume of each kind)
            let own = |n: &CostumeNumbers| !n.costume.team && n.costume.name != "Default" && !n.replacements.is_empty();
            let Some(key) = (if absent { table.iter().find(|(_, l)| l.iter().any(|n| n.costume.name == "Default" && !n.replacements.is_empty()) && l.iter().any(own)).map(|(k, _)| k.clone()) }
                else { crate::palette_gen::costume_key(table.keys(), fighter) }) else { continue };
            let have: &Vec<CostumeNumbers> = &table[&key];
            let find = |name: &str| have.iter().position(|n| n.costume.name == name && !n.replacements.is_empty());
            let mut wants: Vec<Want> = Vec::new();
            // a costume's colours
            for (name, was_m, now_m) in &recoloured {
                let Some(ci) = find(name) else { written.not_written.push(format!("costume {name}: the table has none of that name for {key}")); continue };
                for s in slots.iter().filter(|s| now_colours.contains_key(&s.id)) {
                    let Some(n) = now_m.get(&s.id) else {
                        if was_m.contains_key(&s.id) { written.not_written.push(format!("costume {name}: colour {:06X} left out of it, and it keeps its swap", s.portrait.unwrap_or(s.was))); }
                        continue
                    };
                    if was_m.get(&s.id) == Some(n) { continue }
                    let at = places(s, &have[ci]);
                    if at.is_empty() { written.not_written.push(format!("costume {name}: colour {:06X} is not one it swaps", s.portrait.unwrap_or(s.was))); continue }
                    for (l, k) in at {
                        let old = list(&have[ci], l)[k] as i64 as u32;
                        if old & 0xFF_FFFF == *n { continue }
                        wants.push(Want { costume: ci, list: l, at: k, value: ((old & 0xFF00_0000) | n) as f64,
                            said: format!("costume {name}: {:06X} worn as {n:06X} (was {:06X}){}", s.portrait.unwrap_or(s.was), old & 0xFF_FFFF, if l >= PA_COLORS { " in the portrait" } else { "" }) });
                    }
                }
            }
            // the art's own colours, in every costume
            for s in slots.iter().filter(|s| s.was != s.now) {
                if s.portrait.is_some() { written.not_written.push(format!("portrait colour {:06X}: its slot's own colour is a key the menu art is drawn in", s.portrait.unwrap_or(0))); continue }
                for (ci, n) in have.iter().enumerate() {
                    for (l, k) in [COLORS, PA_COLORS].iter().filter_map(|l| list(n, *l).iter().position(|x| rgb_of(*x) == s.was).map(|k| (*l, k))) {
                        let old = list(n, l)[k] as i64 as u32;
                        wants.push(Want { costume: ci, list: l, at: k, value: ((old & 0xFF00_0000) | s.now) as f64, said: format!("costume {}: the art's {:06X} is {:06X}", n.costume.name, s.was, s.now) });
                    }
                }
            }
            let removed: BTreeSet<usize> = gone.iter().filter_map(|n| match find(n) {
                Some(ci) => may_go(&have[ci], &mut written).then_some(ci),
                None => { written.not_written.push(format!("costume {n}: taken out, but the table has none of that name for {key}")); None }
            }).collect();
            if wants.is_empty() && removed.is_empty() && new.is_empty() { break }

            let (t, origins) = tagged(&lossy);
            let tags = abc_parser::scan_costume_numbers(&t);
            let Some(tlist) = tags.get(&key).filter(|l| l.len() == have.len()) else { bail!("the costume table reads differently with its numbers tagged") };
            let origin = |ci: usize, l: usize, k: usize| -> Option<(Origin, bool)> { list(&tlist[ci], l).get(k).and_then(|t| origin_of(*t, &origins)) };
            // each costume's statement: the code from the one before it ends to its own end, holding
            // all of its numbers and no other costume's, with nothing jumping into it
            let statement = |ci: usize| -> Option<(usize, usize, usize)> {
                let mut own = Vec::new();
                for l in 0..4 { for k in 0..list(&tlist[ci], l).len() { own.push(origin(ci, l, k)?.0) } }
                let body = own.first()?.body;
                if own.iter().any(|o| o.body != body) { return None }
                let (lo, hi) = (own.iter().map(|o| o.at).min()?, own.iter().map(|o| o.at).max()?);
                let code = &blocks.block(bi).bodies[body].code;
                let ins = instructions(code);
                let ends = |c: u8| matches!(c, 0x4F | 0x61 | 0x68 | 0x29 | 0x63 | 0xD4..=0xD7 | 0x47 | 0x48);
                let start = ins.iter().take_while(|(a, _)| *a < lo).filter(|(a, _)| ends(code[*a])).last().map(|(a, l)| a + l).unwrap_or(0);
                let (end, end_len) = ins.iter().find(|(a, _)| *a > hi && ends(code[*a])).copied()?;
                if !matches!(code[end], 0x4F | 0x61 | 0x68) { return None }
                // (no jumps in or out, and no other costume's numbers inside)
                for (a, l) in &ins {
                    match disasm::op(code[*a]).map(|o| o.1) {
                        Some(Ops::Branch) => {
                            let mut p = a + 1;
                            let target = (a + l) as i64 + disasm::s24(code, &mut p) as i64;
                            let inside = |x: i64| x > start as i64 && x < (end + end_len) as i64;
                            if inside(*a as i64) || inside(target) { return None }
                        }
                        Some(Ops::Switch) if *a >= start && *a <= end => return None,
                        _ => {}
                    }
                }
                for cj in (0..have.len()).filter(|c| *c != ci) {
                    for l in 0..4 { for k in 0..list(&tlist[cj], l).len() {
                        if let Some((o, _)) = origin(cj, l, k) { if o.body == body && o.at >= start && o.at <= end { return None } }
                    } }
                }
                Some((body, start, end))
            };
            // the numbers to change, by body and address; two from one instruction have to agree
            let mut at: BTreeMap<usize, BTreeMap<usize, (f64, String)>> = BTreeMap::new();
            let mut done: Vec<Want> = Vec::new();
            for w in wants {
                if removed.contains(&w.costume) { continue }
                let Some((o, negated)) = origin(w.costume, w.list, w.at) else { written.not_written.push(format!("{} (worked out, not pushed as a number)", w.said)); continue };
                let v = if negated { -w.value } else { w.value };
                match at.entry(o.body).or_default().get(&o.at) {
                    Some((other, by)) if *other != v => { written.not_written.push(format!("{} (one number with {by})", w.said)); continue }
                    Some(_) => {}
                    None => { at.get_mut(&o.body).unwrap().insert(o.at, (v, w.said.clone())); }
                }
                if !written.changed.contains(&w.said) { written.changed.push(w.said.clone()); }
                done.push(w);
            }
            // costumes taken out: their statements go
            let mut cut: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
            let mut kept_out = BTreeSet::new();
            for &ci in &removed {
                match statement(ci) {
                    Some((body, s, e)) => { cut.entry(body).or_default().push((s, e)); kept_out.insert(ci); written.changed.push(format!("costume {}: taken out", have[ci].costume.name)); }
                    None => written.not_written.push(format!("costume {}: taken out, but its entry is not a statement of its own", have[ci].costume.name)),
                }
            }
            // new costumes: a copy of the last of the fighter's own (not its default, not a team's),
            // with the new one's numbers, after the last statement kept
            let mut added: Vec<[Vec<f64>; 4]> = Vec::new();
            let mut insert: Option<(usize, usize, Vec<u8>)> = None;
            if absent {
                // the entry: the statement that starts the other fighter's list, then one of its
                // costumes' for each of this fighter's, each with this fighter's name where the
                // other's was pushed and this fighter's colours as its lists, whatever their length
                let stated: Vec<(usize, (usize, usize, usize))> = (0..have.len()).filter_map(|c| statement(c).map(|st| (c, st))).collect();
                let body = stated.first().map(|x| x.1 .0);
                let (first, last) = (stated.iter().map(|x| x.1 .1).min(), stated.iter().map(|x| x.1 .2).max());
                let template = |base: bool| stated.iter().rev().find(|(c, st)| Some(st.0) == body && if base { have[*c].costume.name == "Default" && !have[*c].replacements.is_empty() } else { own(&have[*c]) }).copied();
                let abc = blocks.block_mut(bi);
                let named = |abc: &crate::abc_codec::Abc, code: &[u8], a: usize| { let mut p = a + 1; code[a] == 0x2C && abc.strings.get(disasm::u30(code, &mut p).wrapping_sub(1) as usize).is_some_and(|t| *t == key) };
                let code = body.map(|b| abc.bodies[b].code.clone()).unwrap_or_default();
                let ins = instructions(&code);
                let ends = |c: u8| matches!(c, 0x4F | 0x61 | 0x68 | 0x29 | 0x63 | 0xD4..=0xD7 | 0x47 | 0x48);
                // (the statement before its first costume's, which has to name the fighter and nothing of a costume)
                let opens = first.and_then(|s| {
                    let end = ins.iter().rev().find(|(a, _)| *a < s).filter(|(a, _)| ends(code[*a]))?.0;
                    let start = ins.iter().take_while(|(a, _)| *a < end).filter(|(a, _)| ends(code[*a])).last().map(|(a, l)| a + l).unwrap_or(0);
                    ins.iter().any(|(a, _)| *a >= start && *a <= end && named(abc, &code, *a)).then_some((start, end))
                });
                // (a fighter the table names, with costumes that are not lists of colours, keeps them)
                let kept_another_way = ins.iter().any(|(a, _)| { let mut p = a + 1; code[*a] == 0x2C && abc.strings.get(disasm::u30(&code, &mut p).wrapping_sub(1) as usize).is_some_and(|t| t.eq_ignore_ascii_case(fighter)) });
                let name = { let mut op = vec![0x2C]; write_u30(&mut op, abc.intern_string(fighter)); op };
                let mut bytes = Vec::new();
                let mut longest = 0usize;
                match (body, opens, last) {
                    _ if kept_another_way => written.not_written.push(format!("the colours: the table keeps {fighter}'s costumes in a form that is not lists of colours")),
                    (Some(body), Some((os, oe)), Some(after)) => {
                        for (a, len) in ins.iter().filter(|(a, _)| *a >= os && *a <= oe) { if named(abc, &code, *a) { bytes.extend(&name) } else { bytes.extend_from_slice(&code[*a..a + len]) } }
                        for (id, map, m) in &new {
                            let base = now["maps"].as_array().into_iter().flatten().find(|x| id_of(x) == id.as_str())
                                .is_some_and(|x| x["pluginMetadata"].as_object().into_iter().flat_map(|p| p.values()).any(|p| p["isBase"] == true));
                            let Some((ti, (_, s, e))) = template(base).or_else(|| template(!base)) else { written.not_written.push(format!("costume {map}: the table has no costume written the way a new one can be")); continue };
                            // (each slot's own colour, and what this costume makes it; the bigger art wears the same)
                            let art: Vec<f64> = slots.iter().map(|sl| (0xFF00_0000 | sl.now) as f64).collect();
                            let worn: Vec<f64> = slots.iter().map(|sl| (0xFF00_0000 | m.get(&sl.id).copied().unwrap_or(sl.now)) as f64).collect();
                            let mut nums: [Vec<f64>; 4] = [art.clone(), worn.clone(), art, worn];
                            // where the template pushes each list: its numbers one after another, then the instruction that makes the list of them
                            let mut lists: Vec<(usize, usize, usize, usize)> = Vec::new();
                            let mut shaped = true;
                            for (l, list_nums) in nums.iter_mut().enumerate() {
                                let n = list(&tlist[ti], l).len();
                                if n == 0 { list_nums.clear(); continue }
                                let at: Option<Vec<usize>> = (0..n).map(|k| origin(ti, l, k).filter(|o| !o.1 && o.0.body == body).map(|o| o.0.at)).collect();
                                let made = at.as_ref().and_then(|at| ins.iter().find(|(a, _)| a > at.last().unwrap()).filter(|(a, _)| { let mut p = a + 1; code[*a] == 0x56 && disasm::u30(&code, &mut p) as usize == n }));
                                match (at, made) {
                                    (Some(at), Some((made, _))) if at.windows(2).all(|w| w[0] < w[1]) => lists.push((l, at[0], *at.last().unwrap(), *made)),
                                    _ => shaped = false,
                                }
                            }
                            if !shaped { written.not_written.push(format!("costume {map}: the table's costumes are not lists of colours a new one can be written as")); continue }
                            for (a, len) in ins.iter().filter(|(a, _)| *a >= s && *a <= e) {
                                if named(abc, &code, *a) { bytes.extend(&name); continue }
                                match lists.iter().find(|(_, from, to, made)| (*a >= *from && *a <= *to) || a == made) {
                                    Some((l, from, _, _)) if a == from => for v in &nums[*l] { bytes.extend(encode_like(code[*a], *v, abc)) },
                                    Some((l, _, _, made)) if a == made => { bytes.push(0x56); write_u30(&mut bytes, nums[*l].len() as u32) }
                                    Some(_) => {}
                                    None => bytes.extend_from_slice(&code[*a..a + len]),
                                }
                            }
                            longest = longest.max(nums.iter().map(Vec::len).max().unwrap_or(0));
                            written.changed.push(format!("costume {map}: new, in an entry of {fighter}'s own"));
                            added.push(nums);
                        }
                        if !added.is_empty() {
                            // (a list longer than any the code pushed needs the room on its stack)
                            let had = have.iter().flat_map(|n| (0..4).map(|l| list(n, l).len())).max().unwrap_or(0);
                            abc.bodies[body].max_stack += longest.saturating_sub(had) as u32;
                            insert = Some((body, after, bytes));
                        }
                    }
                    _ => for (_, map, _) in &new { written.not_written.push(format!("costume {map}: the table does not start a fighter's costumes in a way a new fighter's can be")); },
                }
            } else if !new.is_empty() {
                let like = (0..have.len()).rev().find(|c| own(&have[*c]));
                let after = (0..have.len()).rev().find(|c| !kept_out.contains(c));
                match (like.and_then(|c| statement(c).map(|s| (c, s))), after.and_then(statement)) {
                    (Some((li, (body, s, e))), Some((abody, _, aend))) if body == abody => {
                        let abc = blocks.block_mut(bi);
                        let code = abc.bodies[body].code.clone();
                        let mut bytes = Vec::new();
                        let ins: Vec<(usize, usize)> = instructions(&code).into_iter().filter(|(a, _)| *a >= s && *a <= e).collect();
                        // the template's numbers, by address: (list, index)
                        let mut slot_at: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
                        for l in 0..4 { for k in 0..list(&tlist[li], l).len() { if let Some((o, false)) = origin(li, l, k) { slot_at.insert(o.at, (l, k)); } } }
                        let mut nums_all = Vec::new();
                        for (_, name, m) in &new {
                            let mut nums: [Vec<f64>; 4] = [have[li].colors.clone(), have[li].replacements.clone(), have[li].pa_colors.clone(), have[li].pa_replacements.clone()];
                            for s in &slots {
                                let Some(c) = m.get(&s.id) else { continue };
                                let to = places(s, &have[li]);
                                if to.is_empty() && *c != s.now { written.not_written.push(format!("costume {name}: colour {:06X} is not one it swaps", s.portrait.unwrap_or(s.was))); }
                                for (l, k) in to { let old = nums[l][k] as i64 as u32; nums[l][k] = ((old & 0xFF00_0000) | c) as f64; }
                            }
                            for (a, len) in &ins {
                                match slot_at.get(a) {
                                    Some((l, k)) => bytes.extend(encode_like(code[*a], nums[*l][*k], abc)),
                                    None => bytes.extend_from_slice(&code[*a..a + len]),
                                }
                            }
                            written.changed.push(format!("costume {name}: new, after {}", have[after.unwrap_or(0)].costume.name));
                            nums_all.push(nums);
                        }
                        added = nums_all;
                        insert = Some((body, aend, bytes));
                    }
                    _ => for (_, name, _) in &new { written.not_written.push(format!("costume {name}: new, but {key} has no costume of its own to copy")); },
                }
            }
            if at.is_empty() && cut.is_empty() && insert.is_none() { break }
            let abc = blocks.block_mut(bi);
            let bodies: BTreeSet<usize> = at.keys().chain(cut.keys()).copied().chain(insert.iter().map(|i| i.0)).collect();
            for body in bodies {
                let code = abc.bodies[body].code.clone();
                let mut edits: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
                let ranges = cut.get(&body).cloned().unwrap_or_default();
                for (a, len) in instructions(&code) {
                    if ranges.iter().any(|(s, e)| a >= *s && a <= *e) { edits.insert(a, Vec::new()); continue }
                    if let Some((v, _)) = at.get(&body).and_then(|m| m.get(&a)) { edits.insert(a, encode_like(code[a], *v, abc)); }
                    if let Some((_, end, bytes)) = insert.as_ref().filter(|i| i.0 == body && i.1 == a) {
                        let mut b = edits.remove(&a).unwrap_or_else(|| code[a..a + len].to_vec());
                        b.extend_from_slice(bytes);
                        edits.insert(*end, b);
                    }
                }
                let b = &mut abc.bodies[body];
                b.code = rewrite(&code, &mut b.exceptions, &edits);
            }
            // what the fighter's list has to read as now, and everyone else's as it did
            let mut want_list: Vec<[Vec<f64>; 4]> = have.iter().map(|n| [n.colors.clone(), n.replacements.clone(), n.pa_colors.clone(), n.pa_replacements.clone()]).collect();
            for w in &done { want_list[w.costume][w.list][w.at] = w.value; }
            let mut want_list: Vec<[Vec<f64>; 4]> = want_list.into_iter().enumerate().filter(|(i, _)| !kept_out.contains(i)).map(|x| x.1).collect();
            if absent { expect = Some((fighter.to_string(), added, table.clone())); break }
            want_list.extend(added);
            let mut others = table.clone();
            others.remove(&key);
            expect = Some((key.clone(), want_list, others));
            break
        }
        Ok(())
    })?;
    let Some((key, want, others)) = expect else { return Ok((None, written)) };
    // (read back the way an import reads it)
    let parsed = crate::swf_parser::parse(&out)?;
    for block in &parsed.abc_blocks {
        let Ok(abc) = abc_parser::parse(block) else { continue };
        let mut t = abc_parser::scan_costume_numbers(&abc);
        let Some(got) = t.remove(&key) else { continue };
        let got: Vec<[Vec<f64>; 4]> = got.into_iter().map(|n| [n.colors, n.replacements, n.pa_colors, n.pa_replacements]).collect();
        let bits = |l: &Vec<[Vec<f64>; 4]>| l.iter().map(|c| c.iter().map(|v| v.iter().map(|x| *x as i64).collect::<Vec<_>>()).collect::<Vec<_>>()).collect::<Vec<_>>();
        if bits(&got) != bits(&want) { bail!("the costume table was written, but {key}'s costumes read back differently") }
        if t != others { bail!("the costume table was written, but another fighter's costumes read back differently") }
        return Ok((Some(crate::ssf::rewrap(archive, &out)), written));
    }
    bail!("the costume table has no costumes for {key} read back")
}

/// `write`, for a fighter whose costumes the table states as colour settings laid over the whole
/// art: each costume of the palettes file carries its settings, which go into its entry as they
/// are. a new costume is a copy of the last entry with its own settings, a costume taken out is its
/// entry taken out.
fn write_settings(archive: &[u8], swf: &[u8], fighter: &str, was: &Value, now: &Value) -> Result<(Option<Vec<u8>>, Written)> {
    type Settings = BTreeMap<String, f64>;
    let mut written = Written::default();
    // each costume by its id: its name, its settings (none on one that has only colours), the colours it makes
    let maps = |p: &Value| -> Vec<(String, String, Option<Settings>, Value)> {
        p["maps"].as_array().into_iter().flatten().map(|m| {
            let set = m["pluginMetadata"][crate::image_map::META]["adjust"].as_object().map(|a| a.iter()
                .filter(|(k, _)| abc_parser::COLOUR_SETTINGS.contains(&k.as_str())).filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect());
            (id_of(m).to_string(), m["name"].as_str().unwrap_or("costume").to_string(), set, m["colors"].clone())
        }).collect()
    };
    let (was_maps, now_maps) = (maps(was), maps(now));
    names_and_order(was, now, &mut written);
    let colours = |p: &Value| -> Vec<Value> { p["colors"].as_array().into_iter().flatten().map(|c| serde_json::json!([c["$id"], c["color"]])).collect() };
    if colours(was) != colours(now) { written.not_written.push(format!("the palette's own colours: {fighter}'s costumes are settings over the whole art, and name no colour of it")); }

    let mut expect: Option<(String, Vec<(bool, Settings)>, BTreeMap<String, Vec<CostumeNumbers>>)> = None;
    let out = crate::abc_inject::patch_bytes_with(swf, |blocks| {
        for bi in 0..blocks.len() {
            let lossy = abc_parser::parse(&crate::abc_codec::write(blocks.block(bi)))?;
            let table = abc_parser::scan_costume_numbers(&lossy);
            let Some(key) = crate::palette_gen::costume_key(table.keys(), fighter) else { continue };
            let have = &table[&key];
            let mut edits: BTreeMap<usize, Settings> = BTreeMap::new();
            let mut new: Vec<(&String, Settings)> = Vec::new();
            for (id, name, set, cols) in &now_maps {
                let old = was_maps.iter().find(|w| &w.0 == id);
                match (old, set) {
                    (Some((_, _, wset, wcols)), _) if wset == set => {
                        if wcols != cols { written.not_written.push(format!("costume {name}: colours changed one by one, where {fighter}'s costumes are settings over the whole art")) }
                    }
                    (Some((_, wname, ..)), Some(set)) => match have.iter().position(|n| &n.costume.name == wname && !n.costume.adjust.is_empty()) {
                        Some(ci) => { edits.insert(ci, set.clone()); }
                        None => written.not_written.push(format!("costume {name}: the table has none of that name for {key}")),
                    },
                    (None, Some(set)) => new.push((name, set.clone())),
                    (_, None) => written.not_written.push(format!("costume {name}: a list of colours, where {fighter}'s costumes are settings over the whole art")),
                }
            }
            let removed: BTreeSet<usize> = was_maps.iter().filter(|w| !now_maps.iter().any(|m| m.0 == w.0)).filter_map(|(_, name, ..)| {
                let at = have.iter().position(|n| &n.costume.name == name && !n.costume.adjust.is_empty());
                if at.is_none() { written.not_written.push(format!("costume {name}: taken out, but the table has none of that name for {key}")); }
                at.filter(|ci| may_go(&have[*ci], &mut written))
            }).collect();
            if edits.is_empty() && new.is_empty() && removed.is_empty() { break }
            // (an entry has to state something to be one)
            for set in edits.values_mut().chain(new.iter_mut().map(|n| &mut n.1)) { if set.is_empty() { set.insert("hue".into(), 0.0); } }

            let (t, origins) = tagged(&lossy);
            let tags = abc_parser::scan_costume_numbers(&t);
            let Some(tlist) = tags.get(&key).filter(|l| l.len() == have.len()) else { bail!("the costume table reads differently with its numbers tagged") };
            let abc = blocks.block_mut(bi);
            // each entry in the code: its body, where its statement starts, where its object's first
            // pair starts, what it states besides its settings, the instruction that makes the
            // object, the instruction that ends the statement
            type Entry = (usize, usize, usize, Vec<(usize, usize)>, usize, usize);
            let entry = |abc: &crate::abc_codec::Abc, ci: usize| -> Option<Entry> {
                let own: Vec<Origin> = tlist[ci].costume.adjust.values().map(|v| origin_of(*v, &origins).map(|o| o.0)).collect::<Option<_>>()?;
                let body = own.first()?.body;
                if own.iter().any(|o| o.body != body) { return None }
                let code = &abc.bodies[body].code;
                let ins = instructions(code);
                let made = ins.iter().position(|(a, _)| *a > own.iter().map(|o| o.at).max().unwrap_or(0) && code[*a] == 0x55)?;
                let pairs = { let mut p = ins[made].0 + 1; disasm::u30(code, &mut p) as usize };
                // (back over the pairs: a value is one push, turned negative or not, and a key is a string)
                let push = |c: u8| matches!(c, 0x24..=0x2A | 0x2C..=0x2F);
                let mut i = made;
                let mut besides = Vec::new();
                for _ in 0..pairs {
                    let end = i;
                    i = i.checked_sub(1)?;
                    if matches!(code[ins[i].0], 0x73 | 0x74 | 0x75 | 0x90) { i = i.checked_sub(1)?; }
                    if !push(code[ins[i].0]) || code[ins[i].0] == 0x2A { return None }
                    i = i.checked_sub(1)?;
                    if code[ins[i].0] != 0x2C { return None }
                    let name = { let mut p = ins[i].0 + 1; abc.strings.get(disasm::u30(code, &mut p).wrapping_sub(1) as usize)?.clone() };
                    if !abc_parser::COLOUR_SETTINGS.contains(&name.as_str()) { besides.push((ins[i].0, ins[end].0)); }
                }
                besides.reverse();
                let ends = |c: u8| matches!(c, 0x4F | 0x61 | 0x68 | 0x29 | 0x63 | 0xD4..=0xD7 | 0x47 | 0x48);
                let start = ins[..i].iter().rev().find(|(a, _)| ends(code[*a])).map_or(0, |(a, l)| a + l);
                let end = ins[made..].iter().find(|(a, _)| ends(code[*a]))?.0;
                if code[end] != 0x4F { return None }
                // (no jumps in or out)
                for (a, l) in &ins {
                    match disasm::op(code[*a]).map(|o| o.1) {
                        Some(Ops::Branch) => {
                            let mut p = a + 1;
                            let target = (a + l) as i64 + disasm::s24(code, &mut p) as i64;
                            if [*a as i64, target].iter().any(|x| *x > start as i64 && *x <= end as i64) { return None }
                        }
                        Some(Ops::Switch) if *a >= start && *a <= end => return None,
                        _ => {}
                    }
                }
                Some((body, start, ins[i].0, besides, ins[made].0, end))
            };
            let mut want: Vec<Option<(bool, Settings)>> = have.iter().map(|n| Some((n.costume.team, n.costume.adjust.clone()))).collect();
            let mut at: BTreeMap<usize, BTreeMap<usize, Vec<u8>>> = BTreeMap::new();
            // an object that states `keep`'s pairs and these settings
            let object = |abc: &mut crate::abc_codec::Abc, code: &[u8], keep: &[(usize, usize)], set: &Settings| -> Vec<u8> {
                let mut b = Vec::new();
                for (s, e) in keep { b.extend_from_slice(&code[*s..*e]); }
                for (k, v) in set {
                    let name = abc.intern_string(k);
                    b.push(0x2C);
                    write_u30(&mut b, name);
                    b.extend(encode(*v, false, &mut abc.doubles));
                }
                b.push(0x55);
                write_u30(&mut b, (keep.len() + set.len()) as u32);
                b
            };
            let mut widest = 0usize;
            for (ci, set) in &edits {
                let name = &have[*ci].costume.name;
                let Some((body, _, first, keep, made, _)) = entry(abc, *ci) else { written.not_written.push(format!("costume {name}: its entry is not a statement of its own")); continue };
                let code = abc.bodies[body].code.clone();
                let bytes = object(abc, &code, &keep, set);
                let e = at.entry(body).or_default();
                for (a, _) in instructions(&code).into_iter().filter(|(a, _)| *a >= first && *a < made) { e.insert(a, Vec::new()); }
                e.insert(made, bytes);
                widest = widest.max(keep.len() + set.len());
                let before = &have[*ci].costume.adjust;
                let said: Vec<String> = abc_parser::COLOUR_SETTINGS.iter().filter(|k| before.get(**k) != set.get(**k)).map(|k| {
                    let v = |s: &Settings| s.get(*k).map_or("not set".into(), |v| v.to_string());
                    format!("{k} {} (was {})", v(set), v(before))
                }).collect();
                written.changed.push(format!("costume {name}: {}", said.join(", ")));
                want[*ci] = Some((have[*ci].costume.team, set.clone()));
            }
            let mut added: Vec<(bool, Settings)> = Vec::new();
            if !new.is_empty() {
                let like = (0..have.len()).rev().find(|c| !have[*c].costume.adjust.is_empty() && !have[*c].costume.team);
                match (like.and_then(|c| entry(abc, c)), entry(abc, have.len() - 1)) {
                    (Some((body, start, first, _, made, end)), Some((abody, .., aend))) if body == abody => {
                        let code = abc.bodies[body].code.clone();
                        let len = |a: usize| instructions(&code).into_iter().find(|(x, _)| *x == a).map_or(0, |x| x.1);
                        let mut bytes = code[aend..aend + len(aend)].to_vec();
                        for (name, set) in new {
                            bytes.extend_from_slice(&code[start..first]);
                            bytes.extend(object(abc, &code, &[], &set));
                            bytes.extend_from_slice(&code[made + len(made)..end + len(end)]);
                            widest = widest.max(set.len());
                            written.changed.push(format!("costume {name}: new, after {}", have[have.len() - 1].costume.name));
                            added.push((false, set));
                        }
                        at.entry(body).or_default().insert(aend, bytes);
                    }
                    _ => for (name, _) in new { written.not_written.push(format!("costume {name}: new, but {key} has no costume of its own to copy")); },
                }
            }
            for ci in &removed {
                let name = &have[*ci].costume.name;
                let Some((body, start, _, _, _, end)) = entry(abc, *ci) else { written.not_written.push(format!("costume {name}: taken out, but its entry is not a statement of its own")); continue };
                let code = abc.bodies[body].code.clone();
                let e = at.entry(body).or_default();
                for (a, l) in instructions(&code).into_iter().filter(|(a, _)| *a >= start && *a <= end) {
                    // (new costumes sit on the last entry's end, and stay)
                    let kept = e.get(&a).filter(|_| a == end).map(|b| b[l..].to_vec()).unwrap_or_default();
                    e.insert(a, kept);
                }
                written.changed.push(format!("costume {name}: taken out"));
                want[*ci] = None;
            }
            if at.is_empty() { break }
            for (body, edits) in at {
                let b = &mut abc.bodies[body];
                b.max_stack = b.max_stack.max(8 + 2 * widest as u32);
                b.code = rewrite(&b.code.clone(), &mut b.exceptions, &edits);
            }
            let mut others = table.clone();
            others.remove(&key);
            expect = Some((key, want.into_iter().flatten().chain(added).collect(), others));
            break
        }
        Ok(())
    })?;
    let Some((key, want, others)) = expect else { return Ok((None, written)) };
    for block in &crate::swf_parser::parse(&out)?.abc_blocks {
        let Ok(abc) = abc_parser::parse(block) else { continue };
        let mut t = abc_parser::scan_costume_numbers(&abc);
        if t.is_empty() { continue }
        let got: Vec<(bool, Settings)> = t.remove(&key).unwrap_or_default().into_iter().map(|n| (n.costume.team, n.costume.adjust)).collect();
        if got != want { bail!("the costume table was written, but {key}'s costumes read back differently") }
        if t != others { bail!("the costume table was written, but another fighter's costumes read back differently") }
        return Ok((Some(crate::ssf::rewrap(archive, &out)), written));
    }
    bail!("the costume table has no costumes read back")
}

/// the instruction that pushes `v`, as the kind of number the one at its place pushed where it can be
fn encode_like(op: u8, v: f64, abc: &mut crate::abc_codec::Abc) -> Vec<u8> {
    let whole = v.fract() == 0.0;
    if op == OP_PUSHUINT && whole && (0.0..=u32::MAX as f64).contains(&v) {
        let u = v as u32;
        let idx = match abc.uints.iter().position(|x| *x == u) { Some(i) => i + 1, None => { abc.uints.push(u); abc.uints.len() } };
        let mut b = vec![OP_PUSHUINT];
        write_u30(&mut b, idx as u32);
        return b;
    }
    if op == OP_PUSHINT && whole && (i32::MIN as f64..=i32::MAX as f64).contains(&v) {
        let i = v as i32;
        let idx = match abc.ints.iter().position(|x| *x == i) { Some(k) => k + 1, None => { abc.ints.push(i); abc.ints.len() } };
        let mut b = vec![OP_PUSHINT];
        write_u30(&mut b, idx as u32);
        return b;
    }
    encode(v, false, &mut abc.doubles)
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
    fn a_slot_goes_to_its_colour_in_the_lists_that_carry_it() {
        let n = CostumeNumbers { costume: Default::default(), colors: vec![1.0, 0x102030 as f64], replacements: vec![0.0; 2],
            pa_colors: vec![0x102030 as f64, 7.0], pa_replacements: vec![0.0; 2] };
        let shared = Slot { id: "a".into(), was: 0x102030, now: 0x102030, portrait: None };
        assert_eq!(places(&shared, &n), vec![(REPLACEMENTS, 1), (PA_REPLACEMENTS, 0)]);
        let own = Slot { id: "p".into(), was: 0xABCDEF, now: 0xABCDEF, portrait: Some(7) };
        assert_eq!(places(&own, &n), vec![(PA_REPLACEMENTS, 1)]);
    }

    #[test]
    fn nothing_changed_writes_nothing() {
        let (bytes, w) = write(&[], "mario", &palettes("0xFFFF0000"), &palettes("0xFFFF0000"), &BTreeMap::new()).unwrap();
        assert!(bytes.is_none() && w.changed.is_empty() && w.not_written.is_empty());
    }
    /// a fighter the game's table has nothing for gets an entry of its own, written as the table
    /// writes the others: its costumes read back as the project has them, and every other fighter's
    /// as they were. skips without the corpus.
    #[test]
    fn a_fighter_the_table_lacks_is_given_its_costumes_and_the_others_keep_theirs() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ssf2-ssfs"));
        let Ok(archive) = std::fs::read(corpus.join("misc.ssf")) else { return };
        let table = |bytes: &[u8]| -> BTreeMap<String, Vec<CostumeNumbers>> {
            let parsed = crate::swf_parser::parse(&crate::ssf::decompress(bytes).unwrap()).unwrap();
            parsed.abc_blocks.iter().filter_map(|b| abc_parser::parse(b).ok()).map(|a| abc_parser::scan_costume_numbers(&a)).find(|t| !t.is_empty()).unwrap()
        };
        let before = table(&archive);
        let fighter = "ZzHero_1";
        assert!(crate::palette_gen::costume_key(before.keys(), fighter).is_none());
        let ids = ["a", "b", "c", "d", "e"];
        let worn = |name: &str, base: bool, cs: [&str; 5]| json!({ "name": name, "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "isBase": base } },
            "colors": ids.iter().zip(cs).map(|(id, c)| json!({ "paletteColorId": id, "targetColor": c })).collect::<Vec<_>>() });
        let art = ["0xFF102030", "0xFF405060", "0xFF708090", "0xFFA0B0C0", "0xFFD0E0F0"];
        let was = json!({ "colors": ids.iter().zip(art).map(|(id, c)| json!({ "$id": id, "color": c })).collect::<Vec<_>>(), "maps": [worn("Default", true, art)] });
        let mut now = was.clone();
        now["maps"] = json!([worn("Default", true, ["0xFF112233", art[1], art[2], art[3], art[4]]), worn("Night", false, ["0xFF000011", "0xFF000022", "0xFF000033", "0xFF000044", "0xFF000055"])]);
        let (bytes, w) = write(&archive, fighter, &was, &now, &BTreeMap::new()).unwrap();
        let bytes = bytes.unwrap_or_else(|| panic!("nothing written: {w:?}"));
        assert!(w.not_written.is_empty(), "{w:?}");
        let mut after = table(&bytes);
        let got = after.remove(fighter).expect("the fighter's own costumes");
        let argb = |l: &[&str]| l.iter().map(|c| u32::from_str_radix(&c[2..], 16).unwrap() as f64).collect::<Vec<_>>();
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].costume.name.as_str(), &got[0].colors, &got[0].replacements), ("Default", &argb(&art), &argb(&["0xFF112233", art[1], art[2], art[3], art[4]])));
        assert_eq!((&got[1].colors, &got[1].replacements), (&argb(&art), &argb(&["0xFF000011", "0xFF000022", "0xFF000033", "0xFF000044", "0xFF000055"])));
        assert!(!got[1].costume.team && got[1].costume.name != "Default");
        // (the bigger art wears the same)
        assert_eq!((&got[0].pa_colors, &got[0].pa_replacements), (&got[0].colors, &got[0].replacements));
        assert_eq!(after, before);
        // an import of that table finds the fighter's costumes as any other's
        assert_eq!(crate::palette_gen::costume_key(table(&bytes).keys(), fighter).as_deref(), Some(fighter));
        // one the table names, with costumes of another form than lists of colours, keeps those
        let (bytes, w) = write(&archive, "fox", &was, &now, &BTreeMap::new()).unwrap();
        assert!(bytes.is_none() && w.changed.is_empty() && w.not_written.len() == 2, "{w:?}");
        // and a fighter the table has is still written where it is
        let listed = before.keys().next().unwrap().clone();
        assert!(write(&archive, &listed, &was, &was, &BTreeMap::new()).unwrap().0.is_none());
    }

    /// costumes are known by their ids: one renamed keeps its place in the table, the default and the
    /// teams' stay, and what the table has no place for is said. skips without the corpus
    #[test]
    fn a_renamed_costume_keeps_its_place_and_what_has_none_is_said() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ssf2-ssfs"));
        let Ok(archive) = std::fs::read(corpus.join("misc.ssf")) else { eprintln!("skipped: no costume table"); return };
        let table = |raw: &[u8]| -> BTreeMap<String, Vec<CostumeNumbers>> {
            crate::swf_parser::parse(&crate::ssf::decompress(raw).unwrap()).unwrap().abc_blocks.iter().filter_map(|b| abc_parser::parse(b).ok())
                .map(|a| abc_parser::scan_costume_numbers(&a)).find(|t| !t.is_empty()).unwrap()
        };
        let before = table(&archive);
        let (fighter, have) = before.iter().find(|(_, l)| l[0].costume.name == "Default" && l.iter().any(|n| n.costume.team) && l.iter().filter(|n| !n.costume.team).count() > 2 && l.iter().all(|n| !n.replacements.is_empty())).unwrap();
        let art: Vec<u32> = have[0].colors.iter().map(|c| rgb_of(*c)).collect();
        let was = json!({ "colors": art.iter().enumerate().map(|(i, c)| json!({ "$id": i.to_string(), "color": format!("0xFF{c:06X}") })).collect::<Vec<_>>(),
            "maps": have.iter().enumerate().map(|(i, n)| json!({ "$id": format!("m{i}"), "name": n.costume.name,
                "colors": n.replacements.iter().take(art.len()).enumerate().map(|(i, c)| json!({ "paletteColorId": i.to_string(), "targetColor": format!("0xFF{:06X}", rgb_of(*c)) })).collect::<Vec<_>>() })).collect::<Vec<_>>() });
        let run = |now: &Value| write(&archive, fighter, &was, now, &BTreeMap::new()).unwrap();
        let team = have.iter().position(|n| n.costume.team).unwrap();
        // every costume renamed: nothing to write
        let mut now = was.clone();
        for m in now["maps"].as_array_mut().unwrap() { m["name"] = json!(format!("My {}", m["name"].as_str().unwrap())); }
        let (bytes, w) = run(&now);
        assert!(bytes.is_none() && w.changed.is_empty() && w.not_written.len() == have.len(), "{w:?}");
        // and one renamed and recoloured is recoloured where it is
        let mut now = was.clone();
        now["maps"][0]["name"] = json!("Normal");
        now["maps"][0]["colors"][0]["targetColor"] = json!("0xFF12FE34");
        let (bytes, w) = run(&now);
        assert_eq!(w.not_written.len(), 1, "{w:?}");
        let after = table(&bytes.unwrap());
        assert_eq!((after[fighter].len(), after[fighter][0].costume.name.as_str(), rgb_of(after[fighter][0].replacements[0])), (have.len(), "Default", 0x12FE34));
        // the default and a team's taken out, two swapped, a colour gone from the palette
        let mut now = was.clone();
        let maps = now["maps"].as_array_mut().unwrap();
        maps.remove(team);
        maps.remove(0);
        let (bytes, w) = run(&now);
        assert!(bytes.is_none() && w.not_written.len() == 2, "{w:?}");
        let mut now = was.clone();
        now["maps"].as_array_mut().unwrap().swap(1, 2);
        let (bytes, w) = run(&now);
        assert!(bytes.is_none() && w.not_written.len() == 1, "{w:?}");
        let mut now = was.clone();
        now["colors"].as_array_mut().unwrap().remove(0);
        for m in now["maps"].as_array_mut().unwrap() { m["colors"].as_array_mut().unwrap().remove(0); }
        let (bytes, w) = run(&now);
        assert!(bytes.is_none() && w.not_written.len() == 1, "{w:?}");
    }

    /// a fighter the table does not name gets no other fighter's costumes
    #[test]
    fn a_fighter_finds_its_own_costumes_and_no_others() {
        let keys = ["mario".to_string(), "game and watch".to_string()];
        let key = |n: &str| crate::palette_gen::costume_key(keys.iter(), n);
        assert_eq!((key("mario").as_deref(), key("Mario").as_deref(), key("GameAndWatch").as_deref()), (Some("mario"), Some("mario"), Some("game and watch")));
        assert_eq!((key("marioclone"), key("mar")), (None, None));
    }

    /// a fighter the table states by colour settings is read with them, and an edited, a new and a
    /// taken-out costume of its go into its entry and nobody else's. skips without the corpus
    #[test]
    fn costumes_stated_as_settings_are_read_and_written_back() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ssf2-ssfs"));
        let Ok(archive) = std::fs::read(corpus.join("misc.ssf")) else { eprintln!("skipped: no costume table"); return };
        let table = |raw: &[u8]| -> BTreeMap<String, Vec<CostumeNumbers>> {
            crate::swf_parser::parse(&crate::ssf::decompress(raw).unwrap()).unwrap().abc_blocks.iter().filter_map(|b| abc_parser::parse(b).ok())
                .map(|a| abc_parser::scan_costume_numbers(&a)).find(|t| !t.is_empty()).unwrap()
        };
        let before = table(&archive);
        let by_settings: Vec<&String> = before.iter().filter(|(_, l)| l.iter().any(|n| !n.costume.adjust.is_empty())).map(|x| x.0).collect();
        assert!(!by_settings.is_empty());
        for fighter in by_settings {
            let have = &before[fighter];
            assert!(have.iter().all(|n| !n.costume.adjust.is_empty()), "{fighter}: every costume one way");
            let map = |id: &str, name: &str, set: Option<&BTreeMap<String, f64>>| json!({ "$id": id, "name": name, "colors": [],
                "pluginMetadata": set.map_or(json!({}), |s| { let mut m = json!({}); m[crate::image_map::META] = json!({ "adjust": s }); m }) });
            let mut maps = vec![map("base", "Default", None)];
            maps.extend(have.iter().enumerate().map(|(i, n)| map(&i.to_string(), &n.costume.name, Some(&n.costume.adjust))));
            let was = json!({ "colors": [], "maps": maps });
            assert!(write(&archive, fighter, &was, &was, &BTreeMap::new()).unwrap().0.is_none());
            // the first: one setting changed, one added that it lacks, one gone. the last: taken out. two new ones
            let mut set = have[0].costume.adjust.clone();
            set.insert("hue".into(), -123.5);
            set.insert("alphaOffset".into(), -7.0);
            let lost = set.keys().find(|k| *k != "hue" && *k != "alphaOffset").unwrap().clone();
            set.remove(&lost);
            let mut now = was.clone();
            now["maps"][1] = map("0", &have[0].costume.name, Some(&set));
            let list = now["maps"].as_array_mut().unwrap();
            list.pop();
            let night: BTreeMap<String, f64> = [("saturation".to_string(), -100.0), ("redMultiplier".to_string(), 0.25)].into();
            list.insert(1, map("new-a", "Night", Some(&night)));
            list.push(map("new-b", "Plain", Some(&BTreeMap::new())));
            let (bytes, w) = write(&archive, fighter, &was, &now, &BTreeMap::new()).unwrap();
            // (one of the new ones was put second, and the game's list takes it last)
            assert!(w.not_written.len() == 1 && w.not_written[0].contains("order"), "{w:?}");
            let mut after = table(&bytes.unwrap());
            let mut want: Vec<(bool, BTreeMap<String, f64>)> = have.iter().map(|n| (n.costume.team, n.costume.adjust.clone())).collect();
            want[0].1 = set;
            want.pop();
            want.extend([(false, night), (false, [("hue".to_string(), 0.0)].into())]);
            assert_eq!(after.remove(fighter).unwrap().into_iter().map(|n| (n.costume.team, n.costume.adjust)).collect::<Vec<_>>(), want, "{fighter}");
            let mut others = before.clone();
            others.remove(fighter);
            assert_eq!(after, others);
            // a costume of single colours has no place there, and that is said
            let mut now = was.clone();
            now["maps"].as_array_mut().unwrap().push(map("list", "Listed", None));
            let (bytes, w) = write(&archive, fighter, &was, &now, &BTreeMap::new()).unwrap();
            assert!(bytes.is_none() && w.not_written.len() == 1, "{w:?}");
        }
    }

    #[test]
    fn a_games_costume_table_is_found_in_its_data_folder() {
        let dir = std::env::temp_dir().join(format!("peptide-game-table-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game/data")).unwrap();
        std::fs::write(dir.join("game/data/misc.ssf"), b"").unwrap();
        let of = |game: &Path| crate::shared_packages::data_of(game).as_deref().and_then(table_near);
        // (a folder is a game's when the game's movie is in it)
        assert_eq!(of(&dir.join("game")), None);
        std::fs::write(dir.join("game/SSF2.swf"), b"").unwrap();
        assert_eq!(of(&dir.join("game")), Some(dir.join("game/data/misc.ssf")));
        assert_eq!(of(&dir.join("game/data")), Some(dir.join("game/data/misc.ssf")));
        let _ = std::fs::remove_dir_all(&dir);
    }

}

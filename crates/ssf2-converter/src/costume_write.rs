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

/// each costume of a palettes file, by name, in order: the colour it makes each slot
fn maps_of(p: &Value) -> Vec<(String, BTreeMap<String, u32>)> {
    p["maps"].as_array().into_iter().flatten().filter_map(|m| Some((m["name"].as_str()?.to_string(),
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
    let was = if absent { now } else { was };
    let now_colours: BTreeMap<String, u32> = now["colors"].as_array().into_iter().flatten().filter_map(|c| Some((c["$id"].as_str()?.to_string(), hex(c["color"].as_str()?)?))).collect();
    let slots: Vec<Slot> = was["colors"].as_array().into_iter().flatten().filter_map(|c| {
        let id = c["$id"].as_str()?.to_string();
        let w = hex(c["color"].as_str()?)?;
        Some(Slot { now: now_colours.get(&id).copied().unwrap_or(w), was: w, portrait: portrait.get(&id).copied(), id })
    }).collect();
    for id in now_colours.keys().filter(|id| !slots.iter().any(|s| &s.id == *id)) { written.not_written.push(format!("colour {id}: new to the palette (the art has no colour for it)")); }
    let (was_maps, now_maps) = (if absent { Vec::new() } else { maps_of(was) }, maps_of(now));
    let changed_art = slots.iter().any(|s| s.was != s.now);
    let gone: Vec<&String> = was_maps.iter().map(|m| &m.0).filter(|n| !now_maps.iter().any(|m| &m.0 == *n)).collect();
    let new: Vec<&(String, BTreeMap<String, u32>)> = now_maps.iter().filter(|m| !was_maps.iter().any(|w| w.0 == m.0)).collect();
    let recoloured: Vec<(&String, &BTreeMap<String, u32>, &BTreeMap<String, u32>)> = now_maps.iter()
        .filter_map(|(n, m)| was_maps.iter().find(|w| &w.0 == n).filter(|w| &w.1 != m).map(|w| (n, &w.1, m))).collect();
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
                for s in &slots {
                    let (Some(w), Some(n)) = (was_m.get(&s.id), now_m.get(&s.id)) else { continue };
                    if w == n { continue }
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
                Some(ci) => Some(ci),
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
                        for (map, m) in &new {
                            let base = now["maps"].as_array().into_iter().flatten().find(|x| x["name"] == map.as_str())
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
                    _ => for (map, _) in &new { written.not_written.push(format!("costume {map}: the table does not start a fighter's costumes in a way a new fighter's can be")); },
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
                        for (name, m) in &new {
                            let mut nums: [Vec<f64>; 4] = [have[li].colors.clone(), have[li].replacements.clone(), have[li].pa_colors.clone(), have[li].pa_replacements.clone()];
                            for s in &slots {
                                let Some(c) = m.get(&s.id) else { continue };
                                for (l, k) in places(s, &have[li]) { let old = nums[l][k] as i64 as u32; nums[l][k] = ((old & 0xFF00_0000) | c) as f64; }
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
                    _ => for (name, _) in &new { written.not_written.push(format!("costume {name}: new, but {key} has no costume of its own to copy")); },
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
        assert!(bytes.is_none() && w.changed.is_empty() && w.not_written.len() == 1, "{w:?}");
        // and a fighter the table has is still written where it is
        let listed = before.keys().next().unwrap().clone();
        assert!(write(&archive, &listed, &was, &was, &BTreeMap::new()).unwrap().0.is_none());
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

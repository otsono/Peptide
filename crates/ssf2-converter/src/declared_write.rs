//! a fighter's declared values written back into its package: the other half of `declared`.
//!
//! only what changed is written, in place: each value the project's stats file differs on is the
//! one instruction of the package's code that pushes it, given the new number. everything else of
//! the package stays byte for byte as it was.
//!
//! which instruction a value comes from is found by asking the reader itself: every number in the
//! block is swapped for a tag of its own and the block read again, the same way an import reads it,
//! so a value lands where the reader put it and carries the tag of the instruction it came from.
//! nothing here knows how a package lays its stats out.

use crate::abc_parser::{self, AbcFile};
use crate::declared::Declared;
use crate::disasm::{self, Ops};
use std::collections::BTreeMap;

/// what a write did.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Written {
    /// values given a new number
    pub changed: Vec<String>,
    /// values that differ but have no single instruction of their own to change (worked out
    /// from others, new to the file, a field the package does not state)
    pub not_written: Vec<String>,
}

const OP_PUSHBYTE: u8 = 0x24;
const OP_PUSHSHORT: u8 = 0x25;
const OP_PUSHTRUE: u8 = 0x26;
const OP_PUSHFALSE: u8 = 0x27;
const OP_PUSHINT: u8 = 0x2D;
const OP_PUSHUINT: u8 = 0x2E;
const OP_PUSHDOUBLE: u8 = 0x2F;

/// a tag no package states: 2^40 and up, every one exact as a double
const TAG_BASE: f64 = 1_099_511_627_776.0;

/// where a number came from: block, body, the instruction's address, whether it pushed a bool
#[derive(Clone, Copy, Debug)]
pub(crate) struct Origin { pub(crate) body: usize, pub(crate) at: usize, pub(crate) boolean: bool }

/// each instruction of a body: (address, length)
fn instructions(bc: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < bc.len() {
        let start = at;
        let code = bc[at];
        at += 1;
        match disasm::op(code).map(|o| o.1) {
            None | Some(Ops::None) => {}
            Some(Ops::U8) => at += 1,
            Some(Ops::U30 | Ops::Name | Ops::Str | Ops::Int | Ops::Uint | Ops::Double) => { disasm::u30(bc, &mut at); }
            Some(Ops::NameArgs | Ops::U30U30) => { disasm::u30(bc, &mut at); disasm::u30(bc, &mut at); }
            Some(Ops::Branch) => at += 3,
            Some(Ops::Switch) => {
                at += 3;
                let n = disasm::u30(bc, &mut at);
                at += 3 * (n as usize + 1);
            }
            Some(Ops::Debug) => { at += 1; disasm::u30(bc, &mut at); at += 1; disasm::u30(bc, &mut at); }
        }
        out.push((start, at.min(bc.len()) - start));
    }
    out
}

/// the block with every number its code pushes swapped for a tag, and where each tag came from
pub(crate) fn tagged(abc: &AbcFile) -> (AbcFile, Vec<Origin>) {
    let mut t = abc.clone();
    let mut origins = Vec::new();
    for (bi, body) in abc.method_bodies.iter().enumerate() {
        let bc = &body.bytecode;
        let mut out = Vec::with_capacity(bc.len() + 16);
        for (at, len) in instructions(bc) {
            let code = bc[at];
            if matches!(code, OP_PUSHBYTE | OP_PUSHSHORT | OP_PUSHINT | OP_PUSHUINT | OP_PUSHDOUBLE | OP_PUSHTRUE | OP_PUSHFALSE) {
                let tag = TAG_BASE + origins.len() as f64;
                origins.push(Origin { body: bi, at, boolean: matches!(code, OP_PUSHTRUE | OP_PUSHFALSE) });
                out.push(OP_PUSHDOUBLE);
                write_u30(&mut out, t.doubles.len() as u32);
                t.doubles.push(tag);
            } else {
                out.extend_from_slice(&bc[at..at + len]);
            }
        }
        t.method_bodies[bi].bytecode = out;
    }
    (t, origins)
}

pub(crate) fn write_u30(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 { out.push(b); break; }
        out.push(b | 0x80);
    }
}

/// the origin a read value carries, and whether the reader negated it on the way
pub(crate) fn origin_of(v: f64, origins: &[Origin]) -> Option<(Origin, bool)> {
    let (k, negated) = if v >= TAG_BASE { (v - TAG_BASE, false) } else if v <= -TAG_BASE { (-v - TAG_BASE, true) } else { return None };
    (k.fract() == 0.0).then(|| origins.get(k as usize).map(|o| (*o, negated))).flatten()
}

/// every number of a Declared, by a path naming it
fn numbers(d: &Declared) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    if let Some(s) = &d.stats { for (k, v) in &s.values { out.insert(format!("stats.{k}"), *v); } }
    for (a, data) in &d.attacks {
        for (i, h) in data.hitboxes.iter().enumerate() { for (k, v) in h { out.insert(format!("attacks.{a}.hitboxes.{i}.{k}"), *v); } }
        for (k, v) in &data.stats { out.insert(format!("attacks.{a}.stats.{k}"), *v); }
    }
    for (p, data) in &d.projectiles {
        for (k, v) in &data.stats { out.insert(format!("projectiles.{p}.stats.{k}"), *v); }
        // (a flag read from a tag is a number to the reader)
        for (k, v) in &data.flags { out.insert(format!("projectiles.{p}.flags.{k}"), if *v { 1.0 } else { 0.0 }); }
        for (i, h) in data.hitboxes.iter().enumerate() { for (k, v) in h { out.insert(format!("projectiles.{p}.hitboxes.{i}.{k}"), *v); } }
    }
    out
}

fn read(abc: &AbcFile, fighter: &str) -> Declared {
    let (attacks, projectiles, stats) = abc_parser::declared_sources(abc, fighter);
    Declared { stats, attacks, projectiles }
}

/// the instruction that pushes `v`
pub(crate) fn encode(v: f64, boolean: bool, doubles: &mut Vec<f64>) -> Vec<u8> {
    if boolean { return vec![if v != 0.0 { OP_PUSHTRUE } else { OP_PUSHFALSE }]; }
    if v.fract() == 0.0 && (-128.0..=127.0).contains(&v) && !(v == 0.0 && v.is_sign_negative()) {
        return vec![OP_PUSHBYTE, v as i8 as u8];
    }
    // (the codec keeps the pool without its implied first entry)
    let idx = match doubles.iter().position(|d| d.to_bits() == v.to_bits()) {
        Some(i) => i + 1,
        None => { doubles.push(v); doubles.len() }
    };
    let mut out = vec![OP_PUSHDOUBLE];
    write_u30(&mut out, idx as u32);
    out
}

/// a body's code with some instructions replaced, its branches and handlers moved to match
pub(crate) fn rewrite(code: &[u8], exceptions: &mut [crate::abc_codec::Exception], edits: &BTreeMap<usize, Vec<u8>>) -> Vec<u8> {
    let list = instructions(code);
    // where each old address lands
    let mut shift: Vec<(usize, i64)> = Vec::new();
    let mut total = 0i64;
    for (at, len) in &list {
        if let Some(new) = edits.get(at) { total += new.len() as i64 - *len as i64; shift.push((*at + 1, total)); }
    }
    let moved = |old: usize| -> i64 {
        let d = shift.iter().take_while(|(from, _)| *from <= old).last().map(|x| x.1).unwrap_or(0);
        old as i64 + d
    };
    let s24 = |out: &mut Vec<u8>, v: i64| { let v = v as i32; out.extend_from_slice(&[(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]); };
    let mut out = Vec::with_capacity(code.len() + 32);
    for (at, len) in &list {
        if let Some(new) = edits.get(at) { out.extend_from_slice(new); continue; }
        let code_op = code[*at];
        match disasm::op(code_op).map(|o| o.1) {
            Some(Ops::Branch) => {
                let mut p = at + 1;
                let off = disasm::s24(code, &mut p) as i64;
                let target = (at + len) as i64 + off;
                out.push(code_op);
                s24(&mut out, moved(target as usize) - moved(at + len));
            }
            Some(Ops::Switch) => {
                let mut p = at + 1;
                let base = moved(*at);
                out.push(code_op);
                let default = disasm::s24(code, &mut p) as i64;
                s24(&mut out, moved((*at as i64 + default) as usize) - base);
                let n_at = p;
                let n = disasm::u30(code, &mut p);
                out.extend_from_slice(&code[n_at..p]);
                for _ in 0..=n {
                    let c = disasm::s24(code, &mut p) as i64;
                    s24(&mut out, moved((*at as i64 + c) as usize) - base);
                }
            }
            _ => out.extend_from_slice(&code[*at..at + len]),
        }
    }
    for e in exceptions.iter_mut() {
        e.from = moved(e.from as usize) as u32;
        e.to = moved(e.to as usize) as u32;
        e.target = moved(e.target as usize) as u32;
    }
    out
}

/// the package's SWF with `fighter`'s declared values as `want` states them, where they differ
/// from what it declares now.
pub fn write_into(swf: &[u8], fighter: &str, want: &Declared) -> anyhow::Result<(Vec<u8>, Written)> {
    let mut written = Written::default();
    let out = crate::abc_inject::patch_bytes_with(swf, |blocks| {
        let wanted = numbers(want);
        for bi in 0..blocks.len() {
            let lossy = abc_parser::parse(&crate::abc_codec::write(blocks.block(bi)))?;
            let has = read(&lossy, fighter);
            if has.stats.is_none() && has.attacks.is_empty() && has.projectiles.is_empty() { continue; }
            let now = numbers(&has);
            let differ: Vec<(&String, f64)> = wanted.iter().filter(|(k, v)| now.get(*k).is_none_or(|n| n.to_bits() != v.to_bits() && !(n.is_nan() && v.is_nan()))).map(|(k, v)| (k, *v)).collect();
            if differ.is_empty() { break; }
            let (t, origins) = tagged(&lossy);
            let tags = numbers(&read(&t, fighter));
            let mut edits: BTreeMap<usize, BTreeMap<usize, (f64, bool)>> = BTreeMap::new();
            for (path, v) in differ {
                // (a flag the reader keeps as a flag is a number once tagged)
                let tag = tags.get(path).or_else(|| tags.get(&path.replacen(".flags.", ".stats.", 1)));
                match tag.and_then(|t| origin_of(*t, &origins)) {
                    Some((o, negated)) => { edits.entry(o.body).or_default().insert(o.at, (if negated { -v } else { v }, o.boolean)); written.changed.push(path.clone()); }
                    None => written.not_written.push(path.clone()),
                }
            }
            if edits.is_empty() { break; }
            let abc = blocks.block_mut(bi);
            for (body, at) in edits {
                let mut doubles = std::mem::take(&mut abc.doubles);
                let code: BTreeMap<usize, Vec<u8>> = at.into_iter().map(|(a, (v, b))| (a, encode(v, b, &mut doubles))).collect();
                abc.doubles = doubles;
                let b = &mut abc.bodies[body];
                let new = rewrite(&b.code, &mut b.exceptions, &code);
                b.code = new;
            }
            break;
        }
        Ok(())
    })?;
    Ok((out, written))
}

/// what `fighter` declares in the package's SWF, read as an import reads it.
pub fn read_from(swf: &[u8], fighter: &str) -> anyhow::Result<Declared> {
    let parsed = crate::swf_parser::parse(swf)?;
    for block in &parsed.abc_blocks {
        let Ok(abc) = abc_parser::parse(block) else { continue };
        let d = read(&abc, fighter);
        if d.stats.is_some() || !d.attacks.is_empty() || !d.projectiles.is_empty() { return Ok(d); }
    }
    Ok(Declared::default())
}

/// one value that differs between two readings of a fighter: an attack box's field, by the names
/// the package itself uses (the attack as it names it, the box by its key), with both numbers
#[derive(Debug, Clone)]
pub struct BoxChange { pub attacks: Vec<String>, pub box_key: String, pub field: String, pub was: f64, pub now: f64 }

/// what changed between two SWFs of one package, as box changes; `None` when anything else
/// changed (a stat, a projectile, a box or field added or gone), which only a new reading carries.
pub fn box_changes(old: &[u8], new: &[u8], fighter: &str) -> anyhow::Result<Option<Vec<BoxChange>>> {
    let (a, b) = (read_from(old, fighter)?, read_from(new, fighter)?);
    let (na, nb) = (numbers(&a), numbers(&b));
    if na.keys().ne(nb.keys()) { return Ok(None); }
    // the names the package gives its attacks, by the name they are read under
    let mut raw: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let parsed = crate::swf_parser::parse(new)?;
    for block in &parsed.abc_blocks {
        let Ok(abc) = abc_parser::parse(block) else { continue };
        for s in &abc.strings {
            if abc_parser::is_attack_name(s) {
                let list = raw.entry(abc_parser::normalize_attack_name(s)).or_default();
                if !list.iter().any(|x| x == &**s) { list.push(s.to_string()); }
            }
        }
    }
    let mut out = Vec::new();
    for (path, now) in &nb {
        let was = na[path];
        if was.to_bits() == now.to_bits() { continue; }
        let parts: Vec<&str> = path.split('.').collect();
        let ["attacks", attack, "hitboxes", i, field] = parts.as_slice() else { return Ok(None) };
        let Some(hb) = i.parse::<usize>().ok().and_then(|i| b.attacks.get(*attack).and_then(|d| d.hitboxes.get(i))) else { return Ok(None) };
        let n = hb.get(abc_parser::BOX_INDEX_KEY).copied().unwrap_or(0.0) as usize;
        let Some(names) = raw.get(*attack) else { return Ok(None) };
        out.push(BoxChange { attacks: names.clone(), box_key: if n == 0 { "attackBox".to_string() } else { format!("attackBox{}", n + 1) }, field: field.to_string(), was, now: *now });
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_over_a_grown_instruction_still_lands_where_it_did() {
        // jump +2 over (pushbyte 5), then returnvoid; the push grows to a pushdouble
        let code = vec![0x10, 2, 0, 0, OP_PUSHBYTE, 5, 0x47];
        let mut doubles = vec![];
        let edits = BTreeMap::from([(4usize, encode(1.5, false, &mut doubles))]);
        let mut ex = vec![crate::abc_codec::Exception { from: 4, to: 6, target: 6, exc_type: 0, var_name: 0 }];
        let out = rewrite(&code, &mut ex, &edits);
        assert_eq!(out, vec![0x10, 2, 0, 0, OP_PUSHDOUBLE, 1, 0x47]);
        assert_eq!((ex[0].from, ex[0].to, ex[0].target), (4, 6, 6));
        // a three-byte double index moves what follows
        let mut many = vec![0.0; 200];
        let edits = BTreeMap::from([(4usize, encode(2.5, false, &mut many))]);
        let out = rewrite(&code, &mut ex, &edits);
        assert_eq!(out[..4], [0x10, 3, 0, 0]);
        assert_eq!(*out.last().unwrap(), 0x47);
        assert_eq!(ex[0].target, 7);
    }

    #[test]
    fn small_whole_numbers_and_bools_keep_their_short_form() {
        let mut d = vec![];
        assert_eq!(encode(15.0, false, &mut d), vec![OP_PUSHBYTE, 15]);
        assert_eq!(encode(-3.0, false, &mut d), vec![OP_PUSHBYTE, 0xFD]);
        assert_eq!(encode(0.0, true, &mut d), vec![OP_PUSHFALSE]);
        assert!(d.is_empty());
    }
}

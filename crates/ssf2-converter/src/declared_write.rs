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
use crate::disasm;
use as3c::bytecode::{instructions, rewrite, write_u30};
use std::collections::BTreeMap;

/// what a write did.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Written {
    /// values given a new number
    pub changed: Vec<String>,
    /// values that differ but have no single instruction of their own to change (worked out
    /// from others, new to the file, a field the package does not state)
    pub not_written: Vec<String>,
    /// attacks the package states none of, which no number of its own is there for (the caller's to put in)
    #[serde(skip)]
    pub new_attacks: Vec<String>,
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

const OP_NEWOBJECT: u8 = 0x55;
const OP_PUSHSTRING: u8 = 0x2C;

/// a stat put into the object the package states its stats in
struct Added {
    body: usize,
    /// the stat it goes after (the instruction pushing that stat's number) and the object made
    /// with it (the instruction making it, and how many pairs it was made with)
    beside: usize,
    made: usize,
    pairs: u32,
    key: String,
    value: f64,
}

impl Added {
    /// the two instructions as they become in `abc`: the stat's number, then the new stat's name
    /// and number; the object made with one more pair
    fn code(&self, abc: &mut crate::abc_codec::Abc) -> (Vec<u8>, Vec<u8>) {
        let code = &abc.bodies[self.body].code;
        let len = instructions(code).into_iter().find(|(a, _)| *a == self.beside).map(|x| x.1).unwrap_or(0);
        let mut beside = code[self.beside..self.beside + len].to_vec();
        let name = abc.intern_string(&self.key);
        beside.push(OP_PUSHSTRING);
        write_u30(&mut beside, name);
        beside.extend(encode(self.value, false, &mut abc.doubles));
        let mut made = vec![OP_NEWOBJECT];
        write_u30(&mut made, self.pairs + 1);
        (beside, made)
    }
}

/// a stat the package does not state, put into the object its stats are stated in: the stat's
/// name and number pushed after one of its stats stated as a plain number, and the object made with
/// one more pair. which object that is, is asked of the reader: each one made after that stat is
/// tried until the new stat reads as `v` and nothing else moved (one made inside the stats, asked for
/// a pair more, takes a pair of theirs).
#[allow(clippy::too_many_arguments)]
fn added(block: &crate::abc_codec::Abc, fighter: &str, path: &str, v: f64, now: &BTreeMap<String, f64>, tags: &BTreeMap<String, f64>, origins: &[Origin], taken: &[(usize, usize)]) -> Option<Added> {
    const TRIES: usize = 8;
    let key = path.strip_prefix("stats.")?;
    let beside = now.keys().filter(|p| p.starts_with("stats.")).find_map(|p| {
        let (o, negated) = origin_of(*tags.get(p)?, origins)?;
        (!negated && !o.boolean && !taken.contains(&(o.body, o.at))).then_some(o)
    })?;
    let code = &block.bodies.get(beside.body)?.code;
    let was = abc_parser::bundle_keys(&abc_parser::parse(&crate::abc_codec::write(block)).ok()?, fighter);
    for (at, _) in instructions(code).into_iter().filter(|(a, _)| *a > beside.at && code[*a] == OP_NEWOBJECT).take(TRIES) {
        if taken.contains(&(beside.body, at)) { continue; }
        let mut p = at + 1;
        let pairs = disasm::u30(code, &mut p);
        let a = Added { body: beside.body, beside: beside.at, made: at, pairs, key: key.to_string(), value: v };
        let mut t = block.clone();
        let (b, m) = a.code(&mut t);
        let body = &mut t.bodies[a.body];
        body.code = rewrite(&body.code, &mut body.exceptions, &BTreeMap::from([(a.beside, b), (a.made, m)]));
        body.max_stack += 2;
        let Ok(lossy) = abc_parser::parse(&crate::abc_codec::write(&t)) else { continue };
        let got = numbers(&read(&lossy, fighter));
        let right = got.get(path).is_some_and(|g| g.to_bits() == v.to_bits())
            && got.len() == now.len() + 1
            && now.iter().all(|(p, x)| got.get(p).is_some_and(|g| g.to_bits() == x.to_bits()))
            && was.iter().zip(abc_parser::bundle_keys(&lossy, fighter)).all(|(a, b)| a.iter().all(|k| b.contains(k)));
        if right { return Some(a); }
    }
    None
}

/// the number the instruction at `o` pushes
fn pushed(abc: &AbcFile, o: &Origin) -> Option<f64> {
    let bc = &abc.method_bodies.get(o.body)?.bytecode;
    let mut p = o.at + 1;
    Some(match *bc.get(o.at)? {
        OP_PUSHBYTE => *bc.get(p)? as i8 as f64,
        OP_PUSHSHORT => disasm::u30(bc, &mut p) as u16 as i16 as f64,
        OP_PUSHINT => *abc.ints.get(disasm::u30(bc, &mut p) as usize)? as f64,
        OP_PUSHUINT => *abc.uints.get(disasm::u30(bc, &mut p) as usize)? as f64,
        OP_PUSHDOUBLE => *abc.doubles.get(disasm::u30(bc, &mut p) as usize)?,
        _ => return None,
    })
}

/// the block with the instructions at `set` pushing other numbers
fn probed(abc: &AbcFile, set: &BTreeMap<usize, f64>, origins: &[Origin]) -> AbcFile {
    let mut t = abc.clone();
    let mut by_body: BTreeMap<usize, BTreeMap<usize, f64>> = BTreeMap::new();
    for (k, v) in set { by_body.entry(origins[*k].body).or_default().insert(origins[*k].at, *v); }
    for (bi, at) in by_body {
        let bc = &abc.method_bodies[bi].bytecode;
        let mut out = Vec::with_capacity(bc.len() + 16);
        for (a, len) in instructions(bc) {
            match at.get(&a) {
                Some(v) => { out.push(OP_PUSHDOUBLE); write_u30(&mut out, t.doubles.len() as u32); t.doubles.push(*v); }
                None => out.extend_from_slice(&bc[a..a + len]),
            }
        }
        t.method_bodies[bi].bytecode = out;
    }
    t
}

/// a number near `v` that is not `v`
fn nudged(v: f64) -> f64 { v * 1.375 + 0.6875 }

/// the one instruction a value the package works out from others can be set through, and the
/// number it has to push for the value to read as `want`: the reader is asked which numbers move
/// the value (halving the set each time), and one that moves it and nothing else is solved for.
/// none when no single number does that, or none reads back as `want`.
fn solve(abc: &AbcFile, fighter: &str, path: &str, want: f64, now: &BTreeMap<String, f64>, origins: &[Origin]) -> Option<(usize, f64)> {
    const MOST: usize = 8;
    let was = *now.get(path)?;
    let base: Vec<Option<f64>> = origins.iter().map(|o| if o.boolean { None } else { pushed(abc, o) }).collect();
    let read_with = |set: &BTreeMap<usize, f64>| numbers(&read(&probed(abc, set, origins), fighter));
    let moves = |ks: &[usize]| {
        let set: BTreeMap<usize, f64> = ks.iter().filter_map(|k| base[*k].map(|b| (*k, nudged(b)))).collect();
        read_with(&set).get(path).is_none_or(|v| v.to_bits() != was.to_bits())
    };
    let all: Vec<usize> = (0..origins.len()).filter(|k| base[*k].is_some()).collect();
    let mut found = vec![];
    let mut work = vec![all];
    while let Some(ks) = work.pop() {
        if found.len() >= MOST || ks.is_empty() || !moves(&ks) { continue; }
        if ks.len() == 1 { found.push(ks[0]); continue; }
        let (a, b) = ks.split_at(ks.len() / 2);
        work.push(b.to_vec());
        work.push(a.to_vec());
    }
    for k in found {
        let x0 = base[k]?;
        let at = |x: f64| read_with(&BTreeMap::from([(k, x)]));
        let x1 = nudged(x0);
        let first = at(x1);
        // (it has to move this value and leave every other one as it was)
        if first.iter().any(|(p, v)| p != path && now.get(p).is_none_or(|n| n.to_bits() != v.to_bits())) { continue; }
        let (mut a, mut fa, mut b) = (x0, was, x1);
        let Some(mut fb) = first.get(path).copied() else { continue };
        for _ in 0..6 {
            if fb == fa || !fb.is_finite() { break; }
            let x = b + (want - fb) * (b - a) / (fb - fa);
            let got = at(x);
            let Some(fx) = got.get(path).copied() else { break };
            if fx.to_bits() == want.to_bits() || (fx - want).abs() <= want.abs() * 1e-12 {
                if got.iter().all(|(p, v)| p == path || now.get(p).is_some_and(|n| n.to_bits() == v.to_bits())) { return Some((k, x)); }
                break;
            }
            (a, fa, b, fb) = (b, fb, x, fx);
        }
    }
    None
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

/// what `want` leaves out of what the package declares (`has`), the widest part that is gone named once, and the texts it
/// states another way: only a number can be put in
fn unwritable(has: &Declared, want: &Declared, now: &BTreeMap<String, f64>, wanted: &BTreeMap<String, f64>) -> Vec<String> {
    let states = |part: &str| wanted.range(format!("{part}.")..).next().is_some_and(|(k, _)| k.starts_with(part) && k[part.len()..].starts_with('.'));
    let gone: std::collections::BTreeSet<&str> = now.keys().filter(|k| !wanted.contains_key(*k)).map(|k| {
        let mut part = k.as_str();
        while let Some((up, _)) = part.rsplit_once('.') { if !up.contains('.') || states(up) { break } part = up; }
        part
    }).collect();
    let mut out: Vec<String> = gone.into_iter().map(|p| format!("{p}: taken out, but the package still states it")).collect();
    let mut texts = |at: String, has: &BTreeMap<String, String>, want: &BTreeMap<String, String>| {
        let names: std::collections::BTreeSet<&String> = has.keys().chain(want.keys()).collect();
        out.extend(names.into_iter().filter(|k| has.get(*k) != want.get(*k)).map(|k| format!("{at}.{k}: a text, and only numbers are written")));
    };
    // (a project may keep none of the fighter's texts: it was laid out before they were)
    if let (Some(h), Some(w)) = (&has.stats, &want.stats) { if !w.names.is_empty() { texts("stats".into(), &h.names, &w.names); } }
    for (name, h) in &has.projectiles { if let Some(w) = want.projectiles.get(name) { texts(format!("projectiles.{name}"), &h.names, &w.names); } }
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
            written.new_attacks = want.attacks.keys().filter(|k| !has.attacks.contains_key(*k)).cloned().collect();
            let fresh = |path: &str| written.new_attacks.iter().any(|a| path.strip_prefix("attacks.").and_then(|p| p.strip_prefix(a.as_str())).is_some_and(|p| p.starts_with('.')));
            let differ: Vec<(&String, f64)> = wanted.iter().filter(|(k, _)| !fresh(k)).filter(|(k, v)| now.get(*k).is_none_or(|n| n.to_bits() != v.to_bits() && !(n.is_nan() && v.is_nan()))).map(|(k, v)| (k, *v)).collect();
            written.not_written.extend(unwritable(&has, want, &now, &wanted));
            if differ.is_empty() { break; }
            let (t, origins) = tagged(&lossy);
            let tags = numbers(&read(&t, fighter));
            let mut edits: BTreeMap<usize, BTreeMap<usize, (f64, bool)>> = BTreeMap::new();
            let mut new_stats: Vec<Added> = vec![];
            let block = blocks.block(bi).clone();
            for (path, v) in differ {
                // (a stat the package does not state: put into its stats beside one it states)
                if !now.contains_key(path) && path.starts_with("stats.") {
                    let taken: Vec<(usize, usize)> = edits.iter().flat_map(|(b, m)| m.keys().map(|a| (*b, *a)))
                        .chain(new_stats.iter().flat_map(|a| [(a.body, a.beside), (a.body, a.made)])).collect();
                    match added(&block, fighter, path, v, &now, &tags, &origins, &taken) {
                        Some(a) => { new_stats.push(a); written.changed.push(path.clone()); }
                        None => written.not_written.push(path.clone()),
                    }
                    continue;
                }
                // (a flag the reader keeps as a flag is a number once tagged)
                let tag = tags.get(path).or_else(|| tags.get(&path.replacen(".flags.", ".stats.", 1)));
                match tag.and_then(|t| origin_of(*t, &origins)) {
                    Some((o, negated)) => { edits.entry(o.body).or_default().insert(o.at, (if negated { -v } else { v }, o.boolean)); written.changed.push(path.clone()); }
                    // (one the package works out from others: set through the number it comes from)
                    None => match solve(&lossy, fighter, path, v, &now, &origins) {
                        Some((k, x)) if !edits.get(&origins[k].body).is_some_and(|e| e.contains_key(&origins[k].at)) => {
                            edits.entry(origins[k].body).or_default().insert(origins[k].at, (x, false));
                            written.changed.push(path.clone());
                        }
                        _ => written.not_written.push(path.clone()),
                    },
                }
            }
            if edits.is_empty() && new_stats.is_empty() { break; }
            let abc = blocks.block_mut(bi);
            let bodies: std::collections::BTreeSet<usize> = edits.keys().copied().chain(new_stats.iter().map(|a| a.body)).collect();
            for body in bodies {
                let mut doubles = std::mem::take(&mut abc.doubles);
                let mut code: BTreeMap<usize, Vec<u8>> = edits.remove(&body).unwrap_or_default().into_iter().map(|(a, (v, b))| (a, encode(v, b, &mut doubles))).collect();
                abc.doubles = doubles;
                let mut more = 0;
                for a in new_stats.iter().filter(|a| a.body == body) {
                    let (beside, made) = a.code(abc);
                    code.insert(a.beside, beside);
                    code.insert(a.made, made);
                    more += 2;
                }
                let b = &mut abc.bodies[body];
                let new = rewrite(&b.code, &mut b.exceptions, &code);
                b.code = new;
                b.max_stack += more;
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

/// the package's SWF with one text its code states given anew: the one push of `was` that `read`
/// (reading the package the way an import does) gets the text from now pushes `now`. which push that
/// is is found as numbers are: every push of `was` is given a tag of its own and the package read
/// again. none when what `read` finds is no one push of the code (worked out, or not there).
pub fn write_text(swf: &[u8], was: &str, now: &str, read: impl Fn(&[u8]) -> Option<String>) -> anyhow::Result<Option<Vec<u8>>> {
    const OP_PUSHSTRING: u8 = 0x2C;
    let mut sites: Vec<(usize, usize, usize)> = Vec::new();
    let pushes = |abc: &crate::abc_codec::Abc, k: u32| -> Vec<(usize, usize)> {
        abc.bodies.iter().enumerate().flat_map(|(b, body)| instructions(&body.code).into_iter().filter(move |(at, _)| {
            let mut p = at + 1;
            body.code[*at] == OP_PUSHSTRING && disasm::u30(&body.code, &mut p) == k
        }).map(move |(at, _)| (b, at))).collect()
    };
    let swap = |abc: &mut crate::abc_codec::Abc, body: usize, at: usize, text: &str| {
        let mut op = vec![OP_PUSHSTRING];
        write_u30(&mut op, abc.intern_string(text));
        let b = &mut abc.bodies[body];
        b.code = rewrite(&b.code, &mut b.exceptions, &BTreeMap::from([(at, op)]));
    };
    let tagged = crate::abc_inject::patch_bytes_with(swf, |blocks| {
        for bi in 0..blocks.len() {
            let Some(k) = blocks.block(bi).strings_raw.iter().position(|s| s == was.as_bytes()) else { continue };
            let found = pushes(blocks.block(bi), k as u32 + 1);
            // (later pushes first, so each address still names its instruction)
            for (body, at) in found.into_iter().rev() {
                swap(blocks.block_mut(bi), body, at, &format!("\u{1}peptide{}", sites.len()));
                sites.push((bi, body, at));
            }
        }
        Ok(())
    })?;
    if sites.is_empty() { return Ok(None) }
    let Some((bi, body, at)) = read(&tagged).and_then(|t| t.strip_prefix("\u{1}peptide")?.parse::<usize>().ok()).and_then(|n| sites.get(n).copied()) else { return Ok(None) };
    let out = crate::abc_inject::patch_bytes_with(swf, |blocks| { swap(blocks.block_mut(bi), body, at, now); Ok(()) })?;
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_whole_numbers_and_bools_keep_their_short_form() {
        let mut d = vec![];
        assert_eq!(encode(15.0, false, &mut d), vec![OP_PUSHBYTE, 15]);
        assert_eq!(encode(-3.0, false, &mut d), vec![OP_PUSHBYTE, 0xFD]);
        assert_eq!(encode(0.0, true, &mut d), vec![OP_PUSHFALSE]);
        assert!(d.is_empty());
    }
}

//! a method's bytecode: every opcode and how its operands are laid out, its instructions listed, and a
//! body changed with its branches and handlers moved to match.

use crate::abc::{Exception, MethodBody};
use std::collections::BTreeMap;

/// how an opcode's operands are laid out after it
#[derive(Clone, Copy)]
pub enum Ops {
    None,
    U8,
    U30,
    Name,
    NameArgs,
    U30U30,
    Str,
    Int,
    Uint,
    Double,
    Branch,
    Switch,
    Debug,
}

pub fn op(code: u8) -> Option<(&'static str, Ops)> {
    use Ops::*;
    Some(match code {
        0x01 => ("bkpt", None), 0x02 => ("nop", None), 0x03 => ("throw", None),
        0x04 => ("getsuper", Name), 0x05 => ("setsuper", Name), 0x06 => ("dxns", Str),
        0x07 => ("dxnslate", None), 0x08 => ("kill", U30), 0x09 => ("label", None),
        0x0C => ("ifnlt", Branch), 0x0D => ("ifnle", Branch), 0x0E => ("ifngt", Branch),
        0x0F => ("ifnge", Branch), 0x10 => ("jump", Branch), 0x11 => ("iftrue", Branch),
        0x12 => ("iffalse", Branch), 0x13 => ("ifeq", Branch), 0x14 => ("ifne", Branch),
        0x15 => ("iflt", Branch), 0x16 => ("ifle", Branch), 0x17 => ("ifgt", Branch),
        0x18 => ("ifge", Branch), 0x19 => ("ifstricteq", Branch), 0x1A => ("ifstrictne", Branch),
        0x1B => ("lookupswitch", Switch), 0x1C => ("pushwith", None), 0x1D => ("popscope", None),
        0x1E => ("nextname", None), 0x1F => ("hasnext", None), 0x20 => ("pushnull", None),
        0x21 => ("pushundefined", None), 0x23 => ("nextvalue", None), 0x24 => ("pushbyte", U8),
        0x25 => ("pushshort", U30), 0x26 => ("pushtrue", None), 0x27 => ("pushfalse", None),
        0x28 => ("pushnan", None), 0x29 => ("pop", None), 0x2A => ("dup", None),
        0x2B => ("swap", None), 0x2C => ("pushstring", Str), 0x2D => ("pushint", Int),
        0x2E => ("pushuint", Uint), 0x2F => ("pushdouble", Double), 0x30 => ("pushscope", None),
        0x31 => ("pushnamespace", U30), 0x32 => ("hasnext2", U30U30),
        0x35 => ("li8", None), 0x36 => ("li16", None), 0x37 => ("li32", None),
        0x38 => ("lf32", None), 0x39 => ("lf64", None), 0x3A => ("si8", None),
        0x3B => ("si16", None), 0x3C => ("si32", None), 0x3D => ("sf32", None),
        0x3E => ("sf64", None),
        0x40 => ("newfunction", U30), 0x41 => ("call", U30), 0x42 => ("construct", U30),
        0x43 => ("callmethod", U30U30), 0x44 => ("callstatic", U30U30),
        0x45 => ("callsuper", NameArgs), 0x46 => ("callproperty", NameArgs),
        0x47 => ("returnvoid", None), 0x48 => ("returnvalue", None),
        0x49 => ("constructsuper", U30), 0x4A => ("constructprop", NameArgs),
        0x4C => ("callproplex", NameArgs), 0x4E => ("callsupervoid", NameArgs),
        0x4F => ("callpropvoid", NameArgs),
        0x50 => ("sxi1", None), 0x51 => ("sxi8", None), 0x52 => ("sxi16", None),
        0x53 => ("applytype", U30), 0x55 => ("newobject", U30), 0x56 => ("newarray", U30),
        0x57 => ("newactivation", None), 0x58 => ("newclass", U30),
        0x59 => ("getdescendants", Name), 0x5A => ("newcatch", U30),
        0x5D => ("findpropstrict", Name), 0x5E => ("findproperty", Name),
        0x5F => ("finddef", Name), 0x60 => ("getlex", Name), 0x61 => ("setproperty", Name),
        0x62 => ("getlocal", U30), 0x63 => ("setlocal", U30), 0x64 => ("getglobalscope", None),
        0x65 => ("getscopeobject", U8), 0x66 => ("getproperty", Name),
        0x67 => ("getouterscope", U30),
        0x68 => ("initproperty", Name), 0x6A => ("deleteproperty", Name),
        0x6C => ("getslot", U30), 0x6D => ("setslot", U30), 0x6E => ("getglobalslot", U30),
        0x6F => ("setglobalslot", U30),
        0x70 => ("convert_s", None), 0x71 => ("esc_xelem", None), 0x72 => ("esc_xattr", None),
        0x73 => ("convert_i", None), 0x74 => ("convert_u", None), 0x75 => ("convert_d", None),
        0x76 => ("convert_b", None), 0x77 => ("convert_o", None), 0x78 => ("checkfilter", None),
        0x80 => ("coerce", Name), 0x81 => ("coerce_b", None), 0x82 => ("coerce_a", None),
        0x83 => ("coerce_i", None), 0x84 => ("coerce_d", None), 0x85 => ("coerce_s", None),
        0x86 => ("astype", Name), 0x87 => ("astypelate", None), 0x88 => ("coerce_u", None),
        0x89 => ("coerce_o", None),
        0x90 => ("negate", None), 0x91 => ("increment", None), 0x92 => ("inclocal", U30),
        0x93 => ("decrement", None), 0x94 => ("declocal", U30), 0x95 => ("typeof", None),
        0x96 => ("not", None), 0x97 => ("bitnot", None),
        0xA0 => ("add", None), 0xA1 => ("subtract", None), 0xA2 => ("multiply", None),
        0xA3 => ("divide", None), 0xA4 => ("modulo", None), 0xA5 => ("lshift", None),
        0xA6 => ("rshift", None), 0xA7 => ("urshift", None), 0xA8 => ("bitand", None),
        0xA9 => ("bitor", None), 0xAA => ("bitxor", None), 0xAB => ("equals", None),
        0xAC => ("strictequals", None), 0xAD => ("lessthan", None), 0xAE => ("lessequals", None),
        0xAF => ("greaterthan", None), 0xB0 => ("greaterequals", None),
        0xB1 => ("instanceof", None), 0xB2 => ("istype", Name), 0xB3 => ("istypelate", None),
        0xB4 => ("in", None),
        0xC0 => ("increment_i", None), 0xC1 => ("decrement_i", None), 0xC2 => ("inclocal_i", U30),
        0xC3 => ("declocal_i", U30), 0xC4 => ("negate_i", None), 0xC5 => ("add_i", None),
        0xC6 => ("subtract_i", None), 0xC7 => ("multiply_i", None),
        0xD0 => ("getlocal0", None), 0xD1 => ("getlocal1", None), 0xD2 => ("getlocal2", None),
        0xD3 => ("getlocal3", None), 0xD4 => ("setlocal0", None), 0xD5 => ("setlocal1", None),
        0xD6 => ("setlocal2", None), 0xD7 => ("setlocal3", None),
        0xEF => ("debug", Debug), 0xF0 => ("debugline", U30), 0xF1 => ("debugfile", Str),
        0xF2 => ("bkptline", U30), 0xF3 => ("timestamp", None),
        _ => return Option::None,
    })
}

pub fn u30(bc: &[u8], at: &mut usize) -> u32 {
    let mut v = 0u32;
    let mut shift = 0;
    while *at < bc.len() {
        let b = bc[*at] as u32;
        *at += 1;
        v |= (b & 0x7F) << shift;
        shift += 7;
        if b & 0x80 == 0 || shift >= 35 { break; }
    }
    v
}

pub fn s24(bc: &[u8], at: &mut usize) -> i32 {
    if *at + 3 > bc.len() { *at = bc.len(); return 0; }
    let v = bc[*at] as i32 | (bc[*at + 1] as i32) << 8 | (bc[*at + 2] as i32) << 16;
    *at += 3;
    if v & 0x80_0000 != 0 { v - 0x100_0000 } else { v }
}

/// each instruction of a body: (address, length)
pub fn instructions(bc: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < bc.len() {
        let start = at;
        let code = bc[at];
        at += 1;
        match op(code).map(|o| o.1) {
            None | Some(Ops::None) => {}
            Some(Ops::U8) => at += 1,
            Some(Ops::U30 | Ops::Name | Ops::Str | Ops::Int | Ops::Uint | Ops::Double) => { u30(bc, &mut at); }
            Some(Ops::NameArgs | Ops::U30U30) => { u30(bc, &mut at); u30(bc, &mut at); }
            Some(Ops::Branch) => at += 3,
            Some(Ops::Switch) => {
                at += 3;
                let n = u30(bc, &mut at);
                at += 3 * (n as usize + 1);
            }
            Some(Ops::Debug) => { at += 1; u30(bc, &mut at); at += 1; u30(bc, &mut at); }
        }
        out.push((start, at.min(bc.len()) - start));
    }
    out
}

/// a number in the variable-length form the block writes them in
pub fn write_u30(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 { out.push(b); break; }
        out.push(b | 0x80);
    }
}

/// a body's code with some instructions replaced, its branches and handlers moved to match
pub fn rewrite(code: &[u8], exceptions: &mut [Exception], edits: &BTreeMap<usize, Vec<u8>>) -> Vec<u8> {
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
    let put = |out: &mut Vec<u8>, v: i64| { let v = v as i32; out.extend_from_slice(&[(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]); };
    let mut out = Vec::with_capacity(code.len() + 32);
    for (at, len) in &list {
        if let Some(new) = edits.get(at) { out.extend_from_slice(new); continue; }
        let code_op = code[*at];
        match op(code_op).map(|o| o.1) {
            Some(Ops::Branch) => {
                let mut p = at + 1;
                let off = s24(code, &mut p) as i64;
                let target = (at + len) as i64 + off;
                out.push(code_op);
                put(&mut out, moved(target as usize) - moved(at + len));
            }
            Some(Ops::Switch) => {
                let mut p = at + 1;
                let base = moved(*at);
                out.push(code_op);
                let default = s24(code, &mut p) as i64;
                put(&mut out, moved((*at as i64 + default) as usize) - base);
                let n_at = p;
                let n = u30(code, &mut p);
                out.extend_from_slice(&code[n_at..p]);
                for _ in 0..=n {
                    let c = s24(code, &mut p) as i64;
                    put(&mut out, moved((*at as i64 + c) as usize) - base);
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

const OP_JUMP: u8 = 0x10;
const OP_PUSHWITH: u8 = 0x1C;
const OP_POPSCOPE: u8 = 0x1D;
const OP_PUSHSCOPE: u8 = 0x30;
const OP_GETLOCAL0: u8 = 0xD0;
const OP_RETURNVOID: u8 = 0x47;
const OP_RETURNVALUE: u8 = 0x48;
const OP_THROW: u8 = 0x03;

/// how many scopes `body` has pushed of its own at each instruction it reaches, by address
fn scope_depths(code: &[u8], exceptions: &[Exception]) -> Option<BTreeMap<usize, u32>> {
    let list: BTreeMap<usize, usize> = instructions(code).into_iter().collect();
    let mut depth: BTreeMap<usize, u32> = BTreeMap::new();
    let mut work: Vec<(usize, u32)> = vec![(0, 0)];
    // (a handler starts with none of the body's own)
    work.extend(exceptions.iter().map(|e| (e.target as usize, 0)));
    while let Some((at, d)) = work.pop() {
        let Some(&len) = list.get(&at) else { continue };
        match depth.get(&at) {
            Some(&had) if had == d => continue,
            Some(_) => return None,
            None => { depth.insert(at, d); }
        }
        let code_op = code[at];
        let after = match code_op {
            OP_PUSHSCOPE | OP_PUSHWITH => d + 1,
            OP_POPSCOPE => d.checked_sub(1)?,
            _ => d,
        };
        let next = at + len;
        match op(code_op).map(|o| o.1) {
            Some(Ops::Branch) => {
                let mut p = at + 1;
                let off = s24(code, &mut p) as i64;
                work.push(((next as i64 + off) as usize, after));
                if code_op != OP_JUMP { work.push((next, after)); }
            }
            Some(Ops::Switch) => {
                let mut p = at + 1;
                work.push(((at as i64 + s24(code, &mut p) as i64) as usize, after));
                let n = u30(code, &mut p);
                for _ in 0..=n { work.push(((at as i64 + s24(code, &mut p) as i64) as usize, after)); }
            }
            _ if matches!(code_op, OP_RETURNVOID | OP_RETURNVALUE | OP_THROW) => {}
            _ => work.push((next, after)),
        }
    }
    Some(depth)
}

/// one body that runs `first` and then `then`, both of one method (a class's own initializer and
/// one compiled for it): every return of `first` goes on to `then`, which takes the scope `first`
/// pushed in place of its own. none when `first` does not return the way `then` starts: with its
/// one own scope, the method's receiver.
pub fn run_after(first: &MethodBody, then: &MethodBody) -> Option<MethodBody> {
    let opens = [OP_GETLOCAL0, OP_PUSHSCOPE];
    if !first.code.starts_with(&opens) || !then.code.starts_with(&opens) { return None; }
    let depths = scope_depths(&first.code, &first.exceptions)?;
    let list = instructions(&first.code);
    let returns: Vec<usize> = list.iter().filter(|(at, _)| first.code[*at] == OP_RETURNVOID && depths.contains_key(at)).map(|x| x.0).collect();
    if returns.iter().any(|at| depths[at] != 1) { return None; }
    // a return grows from one byte to a jump's four: where each lands, and where `then` starts
    let grown = 3;
    let end = first.code.len() + grown * returns.len();
    let mut edits: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    for (k, at) in returns.iter().enumerate() {
        let lands = at + grown * k;
        let off = end as i64 - (lands + 4) as i64;
        let v = off as i32;
        edits.insert(*at, vec![OP_JUMP, (v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]);
    }
    let mut exceptions = first.exceptions.clone();
    let mut code = rewrite(&first.code, &mut exceptions, &edits);
    debug_assert_eq!(code.len(), end);
    let tail = &then.code[opens.len()..];
    let base = (end - opens.len()) as u32;
    code.extend_from_slice(tail);
    exceptions.extend(then.exceptions.iter().map(|e| Exception { from: e.from + base, to: e.to + base, target: e.target + base, ..e.clone() }));
    Some(MethodBody {
        method: first.method,
        max_stack: first.max_stack.max(then.max_stack),
        local_count: first.local_count.max(then.local_count),
        init_scope_depth: first.init_scope_depth,
        max_scope_depth: first.max_scope_depth.max(first.init_scope_depth + (then.max_scope_depth - then.init_scope_depth)),
        code,
        exceptions,
        traits: first.traits.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_over_a_grown_instruction_still_lands_where_it_did() {
        // jump +2 over (pushbyte 5), then returnvoid; the push grows to a pushdouble
        let code = vec![0x10, 2, 0, 0, 0x24, 5, 0x47];
        let edits = BTreeMap::from([(4usize, vec![0x2F, 1])]);
        let mut ex = vec![Exception { from: 4, to: 6, target: 6, exc_type: 0, var_name: 0 }];
        let out = rewrite(&code, &mut ex, &edits);
        assert_eq!(out, vec![0x10, 2, 0, 0, 0x2F, 1, 0x47]);
        assert_eq!((ex[0].from, ex[0].to, ex[0].target), (4, 6, 6));
        // a three-byte double index moves what follows
        let edits = BTreeMap::from([(4usize, vec![0x2F, 0xC9, 0x01])]);
        let out = rewrite(&code, &mut ex, &edits);
        assert_eq!(out[..4], [0x10, 3, 0, 0]);
        assert_eq!(*out.last().unwrap(), 0x47);
        assert_eq!(ex[0].target, 7);
    }
}

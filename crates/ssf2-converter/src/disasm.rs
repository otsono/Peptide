//! A method's bytecode as an instruction listing: every opcode, its operands with names and
//! constants resolved from the pool, and each branch's target as an address. What
//! `peptide ssf2 decompile <Class> <method> --asm` prints, for when the decompiler leaves a
//! branch out (`/* ? */`, an empty block) and the code itself has to be read.

use crate::abc_parser::AbcFile;
pub(crate) use as3c::bytecode::{op, s24, u30, Ops};

fn name(abc: &AbcFile, i: u32) -> String {
    match abc.multinames.get(i as usize) {
        Some(m) if !m.name.is_empty() => m.name.to_string(),
        // a name worked out at run time (from the stack), or one the pool leaves blank
        Some(m) => format!("<runtime name, kind {:#x}>", m.kind),
        None => format!("<name {i}>"),
    }
}

/// the pool indices of every name the code refers to (a property, a class, a type it checks),
/// in the order it first does
pub(crate) fn names_used(bc: &[u8]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let mut at = 0usize;
    while at < bc.len() {
        let code = bc[at];
        at += 1;
        let Some((_, ops)) = op(code) else { continue };
        match ops {
            Ops::None => {}
            Ops::U8 => at += 1,
            Ops::U30 | Ops::Str | Ops::Int | Ops::Uint | Ops::Double => { u30(bc, &mut at); }
            Ops::Name => { let n = u30(bc, &mut at); if !out.contains(&n) { out.push(n); } }
            Ops::NameArgs => { let n = u30(bc, &mut at); u30(bc, &mut at); if !out.contains(&n) { out.push(n); } }
            Ops::U30U30 => { u30(bc, &mut at); u30(bc, &mut at); }
            Ops::Branch => { s24(bc, &mut at); }
            Ops::Switch => { s24(bc, &mut at); let n = u30(bc, &mut at); for _ in 0..=n { s24(bc, &mut at); } }
            Ops::Debug => { at += 1; u30(bc, &mut at); at += 1; u30(bc, &mut at); }
        }
    }
    out
}

/// The method body's code, one instruction a line: its address, mnemonic and operands.
pub fn listing(bc: &[u8], abc: &AbcFile) -> String {
    let mut out = String::new();
    let mut at = 0usize;
    while at < bc.len() {
        let start = at;
        let code = bc[at];
        at += 1;
        let Some((mnem, ops)) = op(code) else {
            out.push_str(&format!("{start:05}  .byte {code:#04x}\n"));
            continue;
        };
        let args = match ops {
            Ops::None => String::new(),
            Ops::U8 => {
                let v = bc.get(at).copied().unwrap_or(0);
                at += 1;
                if code == 0x24 { (v as i8).to_string() } else { v.to_string() }
            }
            Ops::U30 => {
                let v = u30(bc, &mut at);
                if code == 0x25 { (v as i16).to_string() } else { v.to_string() }
            }
            Ops::Name => name(abc, u30(bc, &mut at)),
            Ops::NameArgs => {
                let n = u30(bc, &mut at);
                let argc = u30(bc, &mut at);
                format!("{} ({argc} args)", name(abc, n))
            }
            Ops::U30U30 => {
                let a = u30(bc, &mut at);
                let b = u30(bc, &mut at);
                format!("{a}, {b}")
            }
            Ops::Str => {
                let i = u30(bc, &mut at);
                format!("{:?}", abc.strings.get(i as usize).map(|s| s.to_string()).unwrap_or_default())
            }
            Ops::Int => abc.ints.get(u30(bc, &mut at) as usize).copied().unwrap_or(0).to_string(),
            Ops::Uint => abc.uints.get(u30(bc, &mut at) as usize).copied().unwrap_or(0).to_string(),
            Ops::Double => abc.doubles.get(u30(bc, &mut at) as usize).copied().unwrap_or(f64::NAN).to_string(),
            Ops::Branch => {
                let off = s24(bc, &mut at);
                format!("-> {:05}", at as i64 + off as i64)
            }
            Ops::Switch => {
                // offsets count from the switch's own address
                let default = s24(bc, &mut at);
                let n = u30(bc, &mut at);
                let mut cases = Vec::new();
                for _ in 0..=n { cases.push(format!("{:05}", start as i64 + s24(bc, &mut at) as i64)); }
                format!("default -> {:05}, cases -> [{}]", start as i64 + default as i64, cases.join(", "))
            }
            Ops::Debug => {
                let kind = bc.get(at).copied().unwrap_or(0);
                at += 1;
                let reg_name = u30(bc, &mut at);
                let reg = bc.get(at).copied().unwrap_or(0);
                at += 1;
                let extra = u30(bc, &mut at);
                let shown = abc.strings.get(reg_name as usize).map(|s| s.to_string()).unwrap_or_default();
                format!("{kind}, {shown:?}, r{reg}, {extra}")
            }
        };
        if args.is_empty() {
            out.push_str(&format!("{start:05}  {mnem}\n"));
        } else {
            out.push_str(&format!("{start:05}  {mnem} {args}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_abc() -> AbcFile {
        AbcFile { strings: vec!["hi".into()], ints: vec![], uints: vec![], doubles: vec![], multinames: vec![],
            methods: vec![], classes: vec![], scripts: vec![], method_bodies: vec![] }
    }

    #[test]
    fn lists_operands_and_branch_targets() {
        // getlocal0; pushbyte -2; iffalse +2 (to 00009); pushstring "hi"; returnvalue; returnvoid
        let bc = [0xD0, 0x24, 0xFE, 0x12, 0x02, 0x00, 0x00, 0x2C, 0x00, 0x48, 0x47];
        let text = listing(&bc, &empty_abc());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "00000  getlocal0");
        assert_eq!(lines[1], "00001  pushbyte -2");
        assert_eq!(lines[2], "00003  iffalse -> 00009");
        assert_eq!(lines[3], "00007  pushstring \"hi\"");
        assert_eq!(lines[4], "00009  returnvalue");
    }
}

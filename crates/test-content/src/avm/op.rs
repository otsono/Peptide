//! the instructions: each one's number, name and operands.
//!
//! operands by letter: `m` a name, `n` a count, `l` a register, `o` a branch, `s` `i` `u` `d` an entry of
//! that pool, `f` a method, `c` a class, `e` a handler, `x` a slot, `b` a signed byte, `y` an unsigned one,
//! `h` a short, `g` a number, `S` a switch's branches, `D` debug's four.

macro_rules! ops {
    ($($code:literal $name:ident $form:literal)*) => {
        #[allow(dead_code)]
        pub mod op { $(pub const $name: u8 = $code;)* }
        pub fn form(code: u8) -> Option<(&'static str, &'static str)> { match code { $($code => Some((stringify!($name), $form)),)* _ => None } }
    };
}

ops! {
    0x01 BKPT "" 0x02 NOP "" 0x03 THROW "" 0x04 GETSUPER "m" 0x05 SETSUPER "m" 0x08 KILL "l" 0x09 LABEL ""
    0x0C IFNLT "o" 0x0D IFNLE "o" 0x0E IFNGT "o" 0x0F IFNGE "o" 0x10 JUMP "o" 0x11 IFTRUE "o" 0x12 IFFALSE "o" 0x13 IFEQ "o" 0x14 IFNE "o"
    0x15 IFLT "o" 0x16 IFLE "o" 0x17 IFGT "o" 0x18 IFGE "o" 0x19 IFSTRICTEQ "o" 0x1A IFSTRICTNE "o" 0x1B LOOKUPSWITCH "S"
    0x1C PUSHWITH "" 0x1D POPSCOPE "" 0x1E NEXTNAME "" 0x1F HASNEXT "" 0x20 PUSHNULL "" 0x21 PUSHUNDEFINED "" 0x23 NEXTVALUE ""
    0x24 PUSHBYTE "b" 0x25 PUSHSHORT "h" 0x26 PUSHTRUE "" 0x27 PUSHFALSE "" 0x28 PUSHNAN "" 0x29 POP "" 0x2A DUP "" 0x2B SWAP ""
    0x2C PUSHSTRING "s" 0x2D PUSHINT "i" 0x2E PUSHUINT "u" 0x2F PUSHDOUBLE "d" 0x30 PUSHSCOPE "" 0x32 HASNEXT2 "ll"
    0x40 NEWFUNCTION "f" 0x41 CALL "n" 0x42 CONSTRUCT "n" 0x45 CALLSUPER "mn" 0x46 CALLPROPERTY "mn" 0x47 RETURNVOID "" 0x48 RETURNVALUE ""
    0x49 CONSTRUCTSUPER "n" 0x4A CONSTRUCTPROP "mn" 0x4C CALLPROPLEX "mn" 0x4E CALLSUPERVOID "mn" 0x4F CALLPROPVOID "mn" 0x53 APPLYTYPE "n"
    0x55 NEWOBJECT "n" 0x56 NEWARRAY "n" 0x57 NEWACTIVATION "" 0x58 NEWCLASS "c" 0x5A NEWCATCH "e" 0x5D FINDPROPSTRICT "m" 0x5E FINDPROPERTY "m"
    0x60 GETLEX "m" 0x61 SETPROPERTY "m" 0x62 GETLOCAL "l" 0x63 SETLOCAL "l" 0x64 GETGLOBALSCOPE "" 0x65 GETSCOPEOBJECT "y" 0x66 GETPROPERTY "m"
    0x67 GETOUTERSCOPE "g" 0x68 INITPROPERTY "m" 0x6A DELETEPROPERTY "m" 0x6C GETSLOT "x" 0x6D SETSLOT "x" 0x6E GETGLOBALSLOT "x" 0x6F SETGLOBALSLOT "x"
    0x70 CONVERT_S "" 0x73 CONVERT_I "" 0x74 CONVERT_U "" 0x75 CONVERT_D "" 0x76 CONVERT_B "" 0x77 CONVERT_O ""
    0x80 COERCE "m" 0x81 COERCE_B "" 0x82 COERCE_A "" 0x83 COERCE_I "" 0x84 COERCE_D "" 0x85 COERCE_S "" 0x86 ASTYPE "m" 0x87 ASTYPELATE ""
    0x88 COERCE_U "" 0x89 COERCE_O "" 0x90 NEGATE "" 0x91 INCREMENT "" 0x92 INCLOCAL "l" 0x93 DECREMENT "" 0x94 DECLOCAL "l" 0x95 TYPEOF ""
    0x96 NOT "" 0x97 BITNOT "" 0xA0 ADD "" 0xA1 SUBTRACT "" 0xA2 MULTIPLY "" 0xA3 DIVIDE "" 0xA4 MODULO "" 0xA5 LSHIFT "" 0xA6 RSHIFT ""
    0xA7 URSHIFT "" 0xA8 BITAND "" 0xA9 BITOR "" 0xAA BITXOR "" 0xAB EQUALS "" 0xAC STRICTEQUALS "" 0xAD LESSTHAN "" 0xAE LESSEQUALS ""
    0xAF GREATERTHAN "" 0xB0 GREATEREQUALS "" 0xB1 INSTANCEOF "" 0xB2 ISTYPE "m" 0xB3 ISTYPELATE "" 0xB4 IN ""
    0xC0 INCREMENT_I "" 0xC1 DECREMENT_I "" 0xC2 INCLOCAL_I "l" 0xC3 DECLOCAL_I "l" 0xC4 NEGATE_I "" 0xC5 ADD_I "" 0xC6 SUBTRACT_I "" 0xC7 MULTIPLY_I ""
    0xD0 GETLOCAL0 "" 0xD1 GETLOCAL1 "" 0xD2 GETLOCAL2 "" 0xD3 GETLOCAL3 "" 0xD4 SETLOCAL0 "" 0xD5 SETLOCAL1 "" 0xD6 SETLOCAL2 "" 0xD7 SETLOCAL3 ""
    0xEF DEBUG "D" 0xF0 DEBUGLINE "g" 0xF1 DEBUGFILE "s"
}

/// code written out, an instruction to a line: its name, then its operands: a name by itself (public, or
/// whatever `name` makes of it), a number, a string, or for a branch the mark it goes to. `mark:` is a place
pub fn assemble(text: &str, abc: &mut ssf2_converter::abc_codec::Abc, mut name: impl FnMut(&mut ssf2_converter::abc_codec::Abc, &str) -> u32) -> Vec<u8> {
    fn u30(out: &mut Vec<u8>, mut v: u32) { loop { let b = (v & 0x7f) as u8; v >>= 7; if v == 0 { out.push(b); return; } out.push(b | 0x80); } }
    let (mut out, mut marks, mut goes) = (vec![], std::collections::HashMap::new(), vec![]);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(m) = line.strip_suffix(':') { marks.insert(m, out.len()); continue; }
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (code, kinds) = (0..=255).find_map(|c| form(c).filter(|f| f.0.eq_ignore_ascii_case(word)).map(|f| (c, f.1))).unwrap_or_else(|| panic!("no instruction {word}"));
        let start = out.len();
        out.push(code);
        if kinds == "s" { let i = abc.intern_string(rest); u30(&mut out, i); continue; }
        let mut words = rest.split_whitespace();
        for k in kinds.chars() {
            let mut w = || words.next().unwrap_or_else(|| panic!("{line}: an operand is missing"));
            match k {
                'm' => { let i = name(abc, w()); u30(&mut out, i); }
                'o' => { goes.push((out.len(), out.len() + 3, w())); out.extend([0; 3]); }
                'i' => { abc.ints.push(w().parse().unwrap()); u30(&mut out, abc.ints.len() as u32); }
                'd' => { abc.doubles.push(w().parse().unwrap()); u30(&mut out, abc.doubles.len() as u32); }
                'b' => out.push(w().parse::<i8>().unwrap() as u8),
                'y' => out.push(w().parse().unwrap()),
                'S' => {
                    let all: Vec<&str> = words.by_ref().collect();
                    goes.push((out.len(), start, all[0]));
                    out.extend([0; 3]);
                    u30(&mut out, all.len() as u32 - 2);
                    for m in &all[1..] { goes.push((out.len(), start, m)); out.extend([0; 3]); }
                }
                _ => u30(&mut out, w().parse::<i32>().unwrap() as u32),
            }
        }
    }
    for (at, from, mark) in goes {
        let to = *marks.get(mark).unwrap_or_else(|| panic!("no mark {mark}")) as i32 - from as i32;
        out[at..at + 3].copy_from_slice(&to.to_le_bytes()[..3]);
    }
    out
}

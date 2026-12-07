//! one method's bytecode as it is written: the instructions, the labels branches go to, and the
//! stack and scope depths the method body has to declare.

/// a place in the code a branch goes to. made before or after the code it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(usize);

struct Mark {
    at: Option<usize>,
    /// the stack depth there, from the first branch or fall-through that reaches it
    stack: Option<i32>,
}

pub struct Code {
    pub bytes: Vec<u8>,
    stack: i32,
    max_stack: i32,
    scope: i32,
    max_scope: i32,
    marks: Vec<Mark>,
    /// (where the 3-byte offset is, the label, where the offset counts from)
    fixups: Vec<(usize, Label, usize)>,
    /// after a jump, throw or return: nothing falls through to the next instruction
    dead: bool,
}

// the instructions this compiler writes (the table is kept whole, a few are not written yet)
#[allow(dead_code)]
pub mod op {
    pub const THROW: u8 = 0x03;
    pub const GETSUPER: u8 = 0x04;
    pub const SETSUPER: u8 = 0x05;
    pub const KILL: u8 = 0x08;
    pub const LABEL: u8 = 0x09;
    pub const JUMP: u8 = 0x10;
    pub const IFTRUE: u8 = 0x11;
    pub const IFFALSE: u8 = 0x12;
    pub const IFSTRICTEQ: u8 = 0x19;
    pub const POPSCOPE: u8 = 0x1D;
    pub const NEXTNAME: u8 = 0x1E;
    pub const PUSHNULL: u8 = 0x20;
    pub const PUSHUNDEFINED: u8 = 0x21;
    pub const NEXTVALUE: u8 = 0x23;
    pub const PUSHBYTE: u8 = 0x24;
    pub const PUSHSHORT: u8 = 0x25;
    pub const PUSHTRUE: u8 = 0x26;
    pub const PUSHFALSE: u8 = 0x27;
    pub const PUSHNAN: u8 = 0x28;
    pub const POP: u8 = 0x29;
    pub const DUP: u8 = 0x2A;
    pub const SWAP: u8 = 0x2B;
    pub const PUSHSTRING: u8 = 0x2C;
    pub const PUSHINT: u8 = 0x2D;
    pub const PUSHUINT: u8 = 0x2E;
    pub const PUSHDOUBLE: u8 = 0x2F;
    pub const PUSHSCOPE: u8 = 0x30;
    pub const HASNEXT2: u8 = 0x32;
    pub const NEWFUNCTION: u8 = 0x40;
    pub const CALL: u8 = 0x41;
    pub const CONSTRUCT: u8 = 0x42;
    pub const CALLSUPER: u8 = 0x45;
    pub const CALLPROPERTY: u8 = 0x46;
    pub const RETURNVOID: u8 = 0x47;
    pub const RETURNVALUE: u8 = 0x48;
    pub const CONSTRUCTSUPER: u8 = 0x49;
    pub const CONSTRUCTPROP: u8 = 0x4A;
    pub const CALLPROPVOID: u8 = 0x4F;
    pub const APPLYTYPE: u8 = 0x53;
    pub const NEWOBJECT: u8 = 0x55;
    pub const NEWARRAY: u8 = 0x56;
    pub const NEWACTIVATION: u8 = 0x57;
    pub const NEWCLASS: u8 = 0x58;
    pub const FINDPROPSTRICT: u8 = 0x5D;
    pub const FINDPROPERTY: u8 = 0x5E;
    pub const GETLEX: u8 = 0x60;
    pub const SETPROPERTY: u8 = 0x61;
    pub const GETLOCAL: u8 = 0x62;
    pub const SETLOCAL: u8 = 0x63;
    pub const GETGLOBALSCOPE: u8 = 0x64;
    pub const GETSCOPEOBJECT: u8 = 0x65;
    pub const GETPROPERTY: u8 = 0x66;
    pub const INITPROPERTY: u8 = 0x68;
    pub const DELETEPROPERTY: u8 = 0x6A;
    pub const GETSLOT: u8 = 0x6C;
    pub const SETSLOT: u8 = 0x6D;
    pub const CONVERT_S: u8 = 0x70;
    pub const CONVERT_I: u8 = 0x73;
    pub const CONVERT_U: u8 = 0x74;
    pub const CONVERT_D: u8 = 0x75;
    pub const CONVERT_B: u8 = 0x76;
    pub const COERCE: u8 = 0x80;
    pub const COERCE_A: u8 = 0x82;
    pub const COERCE_S: u8 = 0x85;
    pub const ASTYPELATE: u8 = 0x87;
    pub const NEGATE: u8 = 0x90;
    pub const INCREMENT: u8 = 0x91;
    pub const DECREMENT: u8 = 0x93;
    pub const TYPEOF: u8 = 0x95;
    pub const NOT: u8 = 0x96;
    pub const BITNOT: u8 = 0x97;
    pub const ADD: u8 = 0xA0;
    pub const SUBTRACT: u8 = 0xA1;
    pub const MULTIPLY: u8 = 0xA2;
    pub const DIVIDE: u8 = 0xA3;
    pub const MODULO: u8 = 0xA4;
    pub const LSHIFT: u8 = 0xA5;
    pub const RSHIFT: u8 = 0xA6;
    pub const URSHIFT: u8 = 0xA7;
    pub const BITAND: u8 = 0xA8;
    pub const BITOR: u8 = 0xA9;
    pub const BITXOR: u8 = 0xAA;
    pub const EQUALS: u8 = 0xAB;
    pub const STRICTEQUALS: u8 = 0xAC;
    pub const LESSTHAN: u8 = 0xAD;
    pub const LESSEQUALS: u8 = 0xAE;
    pub const GREATERTHAN: u8 = 0xAF;
    pub const GREATEREQUALS: u8 = 0xB0;
    pub const INSTANCEOF: u8 = 0xB1;
    pub const ISTYPELATE: u8 = 0xB3;
    pub const IN: u8 = 0xB4;
    pub const DEBUGLINE: u8 = 0xF0;
}

impl Default for Code {
    fn default() -> Self { Self::new() }
}

impl Code {
    pub fn new() -> Self {
        Code { bytes: Vec::new(), stack: 0, max_stack: 0, scope: 0, max_scope: 0, marks: Vec::new(), fixups: Vec::new(), dead: false }
    }

    pub fn max_stack(&self) -> u32 { self.max_stack.max(0) as u32 }
    /// how many scopes this method pushes beyond the ones it starts with
    pub fn max_scope(&self) -> u32 { self.max_scope.max(0) as u32 }
    pub fn scope_depth(&self) -> u32 { self.scope.max(0) as u32 }
    pub fn stack_depth(&self) -> i32 { self.stack }
    pub fn is_dead(&self) -> bool { self.dead }

    fn effect(&mut self, pop: i32, push: i32) {
        self.stack -= pop;
        if self.stack < 0 { self.stack = 0; }
        self.stack += push;
        self.max_stack = self.max_stack.max(self.stack);
    }

    fn u30(&mut self, v: u32) {
        let mut v = v;
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 { self.bytes.push(b); break; }
            self.bytes.push(b | 0x80);
        }
    }

    /// an instruction with no operands, popping `pop` values and pushing `push`
    pub fn op(&mut self, code: u8, pop: i32, push: i32) {
        self.dead = false;
        self.bytes.push(code);
        self.effect(pop, push);
        if matches!(code, op::THROW | op::RETURNVOID | op::RETURNVALUE) { self.dead = true; }
    }

    /// an instruction with u30 operands
    pub fn op_u30(&mut self, code: u8, args: &[u32], pop: i32, push: i32) {
        self.dead = false;
        self.bytes.push(code);
        for a in args { self.u30(*a); }
        self.effect(pop, push);
    }

    pub fn push_byte(&mut self, v: i8) { self.dead = false; self.bytes.push(op::PUSHBYTE); self.bytes.push(v as u8); self.effect(0, 1); }
    pub fn push_short(&mut self, v: i16) { self.dead = false; self.bytes.push(op::PUSHSHORT); self.u30(v as i32 as u32); self.effect(0, 1); }

    pub fn getscopeobject(&mut self, index: u8) { self.dead = false; self.bytes.push(op::GETSCOPEOBJECT); self.bytes.push(index); self.effect(0, 1); }

    pub fn pushscope(&mut self) {
        self.op(op::PUSHSCOPE, 1, 0);
        self.scope += 1;
        self.max_scope = self.max_scope.max(self.scope);
    }
    pub fn popscope(&mut self) { self.op(op::POPSCOPE, 0, 0); self.scope -= 1; }

    pub fn getlocal(&mut self, r: u32) {
        self.dead = false;
        if r <= 3 { self.bytes.push(0xD0 + r as u8); } else { self.bytes.push(op::GETLOCAL); self.u30(r); }
        self.effect(0, 1);
    }
    pub fn setlocal(&mut self, r: u32) {
        self.dead = false;
        if r <= 3 { self.bytes.push(0xD4 + r as u8); } else { self.bytes.push(op::SETLOCAL); self.u30(r); }
        self.effect(1, 0);
    }
    pub fn kill(&mut self, r: u32) { self.op_u30(op::KILL, &[r], 0, 0); }

    pub fn new_label(&mut self) -> Label {
        self.marks.push(Mark { at: None, stack: None });
        Label(self.marks.len() - 1)
    }

    /// the label is here. a branch from below back up to it needs an OP_label under it, which
    /// `bind_loop` writes
    pub fn bind(&mut self, l: Label) {
        let fall = if self.dead { None } else { Some(self.stack) };
        let m = &mut self.marks[l.0];
        m.at = Some(self.bytes.len());
        if let Some(s) = m.stack.or(fall) { self.stack = s; }
        if m.stack.is_none() { m.stack = Some(self.stack); }
        self.dead = false;
    }

    /// a label a later branch jumps back to: the instruction the runtime's verifier wants there
    pub fn bind_loop(&mut self, l: Label) {
        self.bind(l);
        self.bytes.push(op::LABEL);
    }

    /// a branch: `jump` or a conditional, which pops what it tests
    pub fn branch(&mut self, code: u8, to: Label) {
        let pop = match code {
            op::JUMP => 0,
            op::IFTRUE | op::IFFALSE => 1,
            _ => 2,
        };
        self.dead = false;
        self.bytes.push(code);
        let at = self.bytes.len();
        self.bytes.extend_from_slice(&[0, 0, 0]);
        self.effect(pop, 0);
        self.fixups.push((at, to, at + 3));
        let m = &mut self.marks[to.0];
        if m.stack.is_none() { m.stack = Some(self.stack); }
        if code == op::JUMP { self.dead = true; }
    }

    /// where a label ended up, once the code is written
    pub fn position(&self, l: Label) -> Option<usize> { self.marks[l.0].at }

    /// the stack as a catch handler starts it: the thrown value alone
    pub fn enter_handler(&mut self, scope_at_entry: i32) {
        self.stack = 1;
        self.max_stack = self.max_stack.max(1);
        self.scope = scope_at_entry;
        self.dead = false;
    }


    /// every branch's offset filled in
    pub fn finish(mut self) -> Result<Code, String> {
        for (at, l, from) in std::mem::take(&mut self.fixups) {
            let to = self.marks[l.0].at.ok_or("a branch goes to a label that was never placed")?;
            let off = to as i64 - from as i64;
            let b = (off as i32).to_le_bytes();
            self.bytes[at..at + 3].copy_from_slice(&b[..3]);
        }
        Ok(self)
    }
}

//! code and movies laid down piece by piece, for what the compiler and the package writer never
//! make: every kind of name, member, number and default a block can hold, every instruction, and a
//! movie with every kind of tag a package has. all written by the `swf` crate's writers, so what
//! reads them is not checked against itself.

use swf::avm2::types::*;
use swf::avm2::write::Writer;

/// source compiled as a block of its own, beside the classes named that another block has
pub fn block(beside: &[&str], sources: &[crate::Source]) -> Vec<u8> {
    let beside: Vec<String> = beside.iter().map(|s| s.to_string()).collect();
    as3c::compile_beside(&beside, sources).unwrap_or_else(|e| panic!("the test block does not compile: {}", e.join("\n")))
}

fn written(file: AbcFile) -> Vec<u8> {
    let mut out = Vec::new();
    Writer::new(&mut out).write(file).expect("the block is written");
    out
}

/// instructions as code
pub fn code(ops: &[Op]) -> Vec<u8> {
    let mut out = Vec::new();
    for op in ops { Writer::new(&mut out).write_op(op).expect("the instruction is written"); }
    out
}

/// a pool being filled: each entry is there once, and its index is what the pool counts from 1
#[derive(Default)]
struct Pool { strings: Vec<Vec<u8>>, namespaces: Vec<Namespace>, sets: Vec<NamespaceSet>, names: Vec<Multiname> }

fn once<T: PartialEq>(list: &mut Vec<T>, v: T) -> u32 {
    if let Some(i) = list.iter().position(|x| *x == v) { return i as u32 + 1; }
    list.push(v);
    list.len() as u32
}

impl Pool {
    fn bytes(&mut self, s: &[u8]) -> Index<String> { Index::new(once(&mut self.strings, s.to_vec())) }
    fn string(&mut self, s: &str) -> Index<String> { self.bytes(s.as_bytes()) }
    fn package(&mut self, s: &str) -> Index<Namespace> { let s = self.string(s); Index::new(once(&mut self.namespaces, Namespace::Package(s))) }
    fn name(&mut self, m: Multiname) -> Index<Multiname> { Index::new(once(&mut self.names, m)) }
    fn qname(&mut self, package: &str, name: &str) -> Index<Multiname> {
        let (namespace, name) = (self.package(package), self.string(name));
        self.name(Multiname::QName { namespace, name })
    }
    fn file(self, ints: &[i32], uints: &[u32], doubles: &[f64]) -> AbcFile {
        AbcFile {
            major_version: 46, minor_version: 16,
            constant_pool: ConstantPool { ints: ints.to_vec(), uints: uints.to_vec(), doubles: doubles.to_vec(), strings: self.strings, namespaces: self.namespaces, namespace_sets: self.sets, multinames: self.names },
            methods: vec![], metadata: vec![], instances: vec![], classes: vec![], scripts: vec![], method_bodies: vec![],
        }
    }
}

fn method(name: Index<String>, return_type: Index<Multiname>, params: Vec<MethodParam>, flags: MethodFlags) -> Method {
    let mut flags = flags;
    flags.set(MethodFlags::HAS_OPTIONAL, params.iter().any(|p| p.default_value.is_some()));
    flags.set(MethodFlags::HAS_PARAM_NAMES, params.iter().any(|p| p.name.is_some()));
    Method { name, params, return_type, flags, body: None }
}
fn body(method: u32, num_locals: u32, ops: &[Op]) -> MethodBody {
    MethodBody { method: Index::new(method), max_stack: 4, num_locals, init_scope_depth: 1, max_scope_depth: 5, code: code(ops), exceptions: vec![], traits: vec![] }
}
fn member(name: Index<Multiname>, kind: TraitKind) -> Trait { Trait { name, kind, metadata: vec![], is_final: false, is_override: false } }

/// the whole numbers `every_kind` holds, at the ends of what each kind keeps and where a reader's sign can slip
pub const INTS: [i32; 7] = [i32::MIN, i32::MAX, 1 << 28, -(1 << 28), 0x0FFF_FFFF, -1, 64];
pub const UINTS: [u32; 4] = [0xFF11_2233, 1 << 30, u32::MAX, 7];
/// its fractions (the third is not a number)
pub const DOUBLES: [f64; 6] = [0.65, -0.0, f64::NAN, f64::INFINITY, 3.0, 1e300];

/// a block with each kind of name (11), namespace (7), member (7) and default there is, numbers over
/// their whole range, a string that is not utf-8, metadata, an interface, parameters with names and
/// defaults, handlers, and a body with members of its own. three classes: `kit.Widget`, which has
/// nearly all of it, `kit_fla.Widget_7` (a clip's class) and the interface `kit.Counts`
pub fn every_kind() -> Vec<u8> {
    let mut p = Pool::default();
    let any = Index::new(0);
    // (names of types come first, so that a type's index is some other string's too)
    let int = p.qname("", "int");
    let vector = p.qname("__AS3__.vec", "Vector");
    let ints = p.name(Multiname::TypeName { base_type: vector, parameters: vec![int] });
    let (uint, number, string, boolean) = (p.qname("", "uint"), p.qname("", "Number"), p.qname("", "String"), p.qname("", "Boolean"));
    let (widget, clip, counts, base) = (p.qname("kit", "Widget"), p.qname("kit_fla", "Widget_7"), p.qname("kit", "Counts"), p.qname("kit", "Base"));
    let widgets = p.name(Multiname::TypeName { base_type: vector, parameters: vec![widget] });
    let owner = p.string("kit:Widget");
    let spaces: Vec<Index<Namespace>> = [Namespace::Private(owner), Namespace::Protected(owner), Namespace::StaticProtected(owner)].into_iter()
        .map(|n| Index::new(once(&mut p.namespaces, n))).collect();
    let (inside, made, uri) = (p.string("kit"), p.string("made"), p.string("http://kit.example/ns"));
    for n in [Namespace::PackageInternal(inside), Namespace::Explicit(made), Namespace::Namespace(uri)] { once(&mut p.namespaces, n); }
    let (open, all) = (p.package(""), Index::new(p.namespaces.len() as u32));
    let set = Index::new(once(&mut p.sets, vec![open, spaces[0], all]));
    let one = Index::new(once(&mut p.sets, vec![open]));
    let names: Vec<Index<String>> = ["plainAttr", "loose", "looseAttr", "seen", "seenAttr"].iter().map(|n| p.string(n)).collect();
    for m in [
        Multiname::QNameA { namespace: open, name: names[0] }, Multiname::RTQName { name: names[1] }, Multiname::RTQNameA { name: names[2] },
        Multiname::RTQNameL, Multiname::RTQNameLA, Multiname::Multiname { namespace_set: set, name: names[3] },
        Multiname::MultinameA { namespace_set: set, name: names[4] }, Multiname::MultinameL { namespace_set: one }, Multiname::MultinameLA { namespace_set: one },
    ] { p.name(m); }
    let (cafe, broken, quoted) = (p.string("café"), p.bytes(b"caf\xe9"), p.string("a \"b\" \\ c"));
    let (none, tag, key, value) = (p.string(""), p.string("Tag"), p.string("key"), p.string("value"));
    let own = |p: &mut Pool, ns: usize, n: &str| { let name = p.string(n); p.name(Multiname::QName { namespace: spaces[ns], name }) };
    let field = |p: &mut Pool, n: &str, slot_id: u32, type_name: Index<Multiname>, value: Option<DefaultValue>| { let n = p.qname("", n); member(n, TraitKind::Slot { slot_id, type_name, value }) };
    let constant = |p: &mut Pool, n: &str, slot_id: u32, type_name: Index<Multiname>, value: Option<DefaultValue>| { let n = p.qname("", n); member(n, TraitKind::Const { slot_id, type_name, value }) };
    let mut fields = vec![
        field(&mut p, "items", 1, ints, None),
        field(&mut p, "others", 2, widgets, Some(DefaultValue::Null)),
        field(&mut p, "least", 3, int, Some(DefaultValue::Int(Index::new(1)))),
        field(&mut p, "color", 4, uint, Some(DefaultValue::Uint(Index::new(1)))),
        constant(&mut p, "RATE", 5, number, Some(DefaultValue::Double(Index::new(1)))),
        field(&mut p, "title", 6, string, Some(DefaultValue::String(cafe))),
        field(&mut p, "worn", 7, string, Some(DefaultValue::String(broken))),
        field(&mut p, "on", 8, boolean, Some(DefaultValue::True)),
        field(&mut p, "off", 9, boolean, Some(DefaultValue::False)),
        field(&mut p, "space", 10, any, Some(DefaultValue::Package(open))),
        field(&mut p, "nothing", 0, any, Some(DefaultValue::Undefined)),
    ];
    let (run, width, hidden) = (p.qname("", "run"), p.qname("", "width"), own(&mut p, 0, "hidden"));
    fields.push(Trait { is_final: true, metadata: vec![Index::new(0), Index::new(1)], ..member(run, TraitKind::Method { disp_id: 1, method: Index::new(3) }) });
    fields.push(Trait { is_override: true, ..member(width, TraitKind::Getter { disp_id: 2, method: Index::new(4) }) });
    fields.push(Trait { is_final: true, is_override: true, ..member(width, TraitKind::Setter { disp_id: 3, method: Index::new(5) }) });
    fields.push(member(hidden, TraitKind::Method { disp_id: 0, method: Index::new(6) }));
    let most = own(&mut p, 2, "MOST");
    let make = p.qname("", "make");
    let statics = vec![
        member(most, TraitKind::Const { slot_id: 1, type_name: int, value: Some(DefaultValue::Int(Index::new(2))) }),
        Trait { metadata: vec![Index::new(1)], ..member(make, TraitKind::Method { disp_id: 0, method: Index::new(7) }) },
    ];
    let helper = p.qname("", "helper");
    let names: Vec<Index<String>> = ["x", "y", "on", "who", "extra"].iter().map(|n| p.string(n)).collect();
    let param = |kind: Index<Multiname>, name: Option<Index<String>>, default_value: Option<DefaultValue>| MethodParam { name, kind, default_value };
    let given = vec![
        param(int, Some(names[0]), None),
        param(number, Some(names[1]), Some(DefaultValue::Double(Index::new(1)))),
        param(boolean, Some(names[2]), Some(DefaultValue::True)),
        param(string, Some(names[3]), Some(DefaultValue::String(quoted))),
        param(any, Some(names[4]), Some(DefaultValue::Null)),
    ];
    let numbers = vec![
        param(int, None, Some(DefaultValue::Int(Index::new(0)))),
        param(int, None, Some(DefaultValue::Int(Index::new(1)))),
        param(uint, None, Some(DefaultValue::Uint(Index::new(3)))),
        param(number, None, Some(DefaultValue::Double(Index::new(5)))),
        param(boolean, None, Some(DefaultValue::False)),
        param(any, None, Some(DefaultValue::Undefined)),
    ];
    let (count, error, caught) = (p.qname("", "count"), p.qname("", "Error"), p.qname("", "e"));
    let run_name = p.string("Widget/run");
    let mut file = p.file(&INTS, &UINTS, &DOUBLES);
    let flags = MethodFlags::empty();
    file.methods = vec![
        method(none, any, vec![], flags), method(none, any, vec![], flags), method(none, any, given, flags),
        method(run_name, int, vec![param(int, None, None)], MethodFlags::NEED_ACTIVATION | MethodFlags::NEED_REST),
        method(none, number, vec![], flags), method(none, any, vec![param(number, None, None)], flags), method(none, any, vec![], MethodFlags::NEED_ARGUMENTS),
        method(none, widget, numbers, flags), method(none, any, vec![], flags), method(none, any, vec![], flags),
    ];
    file.metadata = vec![
        Metadata { name: tag, items: vec![MetadataItem { key, value }, MetadataItem { key: Index::new(0), value }] },
        Metadata { name: made, items: vec![] },
    ];
    let class = |name, super_name, init: u32, traits| Instance { name, super_name, is_sealed: false, is_final: false, is_interface: false, protected_namespace: None, interfaces: vec![], init_method: Index::new(init), traits };
    file.instances = vec![
        Instance { is_sealed: true, is_final: true, protected_namespace: Some(spaces[1]), interfaces: vec![counts], ..class(widget, base, 2, fields) },
        class(clip, widget, 8, vec![]),
        Instance { is_interface: true, is_sealed: true, ..class(counts, any, 9, vec![]) },
    ];
    file.classes = vec![Class { init_method: Index::new(1), traits: statics }, Class { init_method: Index::new(1), traits: vec![] }, Class { init_method: Index::new(9), traits: vec![] }];
    file.scripts = vec![
        Script { init_method: Index::new(0), traits: vec![member(widget, TraitKind::Class { slot_id: 1, class: Index::new(0) }), member(helper, TraitKind::Function { slot_id: 2, function: Index::new(6) })] },
        Script { init_method: Index::new(9), traits: vec![member(clip, TraitKind::Class { slot_id: 1, class: Index::new(1) }), member(counts, TraitKind::Class { slot_id: 2, class: Index::new(2) })] },
    ];
    let ret = [Op::GetLocal { index: 0 }, Op::PushScope, Op::ReturnVoid];
    let handled = [Op::GetLocal { index: 0 }, Op::PushScope, Op::PushByte { value: 200 }, Op::ReturnValue, Op::Pop, Op::PushInt { value: Index::new(1) }, Op::ReturnValue];
    file.method_bodies = (0..9).map(|m| match m {
        3 => MethodBody {
            exceptions: vec![
                Exception { from_offset: 2, to_offset: 5, target_offset: 5, variable_name: caught, type_name: error },
                Exception { from_offset: 0, to_offset: 5, target_offset: 5, variable_name: any, type_name: any },
            ],
            traits: vec![member(count, TraitKind::Slot { slot_id: 1, type_name: int, value: None })],
            ..body(3, 2, &handled)
        },
        m => body(m, 1 + m, &ret),
    }).collect();
    written(file)
}

/// a block with nothing in it: every pool and table empty
pub fn nothing() -> Vec<u8> { written(Pool::default().file(&[], &[], &[])) }

/// every instruction once, in the order the format's names go, each operand past what one byte holds
/// where it may be. it runs nothing: it is for whoever has to know where one ends and the next begins
pub fn every_op() -> Vec<Op> {
    use Op::*;
    // (an operand that takes two bytes, whose second is an instruction of its own to one who loses count)
    const N: u32 = 0x1480;
    fn i<T>() -> Index<T> { Index::new(N) }
    let (index, num_args, offset) = (N, 3, 0x0010_2030);
    vec![
        Add, AddI, ApplyType { num_types: 1 }, AsType { type_name: i() }, AsTypeLate, BitAnd, BitNot, BitOr, BitXor, Bkpt, BkptLine { line_num: N },
        Call { num_args }, CallMethod { index, num_args }, CallProperty { index: i(), num_args }, CallPropLex { index: i(), num_args }, CallPropVoid { index: i(), num_args },
        CallStatic { index: i(), num_args }, CallSuper { index: i(), num_args }, CallSuperVoid { index: i(), num_args }, CheckFilter, Coerce { index: i() },
        CoerceA, CoerceB, CoerceD, CoerceI, CoerceO, CoerceS, CoerceU, Construct { num_args }, ConstructProp { index: i(), num_args }, ConstructSuper { num_args },
        ConvertB, ConvertD, ConvertI, ConvertO, ConvertS, ConvertU, Debug { is_local_register: true, register_name: i(), register: 0x2C }, DebugFile { file_name: i() },
        DebugLine { line_num: N }, DecLocal { index }, DecLocalI { index }, Decrement, DecrementI, DeleteProperty { index: i() }, Divide, Dup, Dxns { index: i() }, DxnsLate,
        Equals, EscXAttr, EscXElem, FindDef { index: i() }, FindProperty { index: i() }, FindPropStrict { index: i() }, GetDescendants { index: i() }, GetGlobalScope,
        GetGlobalSlot { index }, GetLex { index: i() }, GetLocal { index: 0 }, GetLocal { index: 1 }, GetLocal { index: 2 }, GetLocal { index: 3 }, GetLocal { index },
        GetOuterScope { index }, GetProperty { index: i() }, GetScopeObject { index: 0x2C }, GetSlot { index }, GetSuper { index: i() }, GreaterEquals, GreaterThan, HasNext,
        HasNext2 { object_register: N, index_register: N }, IfEq { offset }, IfFalse { offset }, IfGe { offset }, IfGt { offset }, IfLe { offset }, IfLt { offset: -offset }, IfNe { offset },
        IfNge { offset }, IfNgt { offset }, IfNle { offset }, IfNlt { offset }, IfStrictEq { offset }, IfStrictNe { offset }, IfTrue { offset }, In, IncLocal { index }, IncLocalI { index },
        Increment, IncrementI, InitProperty { index: i() }, InstanceOf, IsType { index: i() }, IsTypeLate, Jump { offset }, Kill { index }, Label, LessEquals, LessThan,
        Lf32, Lf64, Li16, Li32, Li8, LookupSwitch(Box::new(swf::avm2::types::LookupSwitch { default_offset: offset, case_offsets: vec![offset, -offset, 0x2C].into() })), LShift, Modulo, Multiply,
        MultiplyI, Negate, NegateI, NewActivation, NewArray { num_args: N }, NewCatch { index: i() }, NewClass { index: i() }, NewFunction { index: i() }, NewObject { num_args: N }, NextName, NextValue,
        Nop, Not, Pop, PopScope, PushByte { value: 0xFF }, PushDouble { value: i() }, PushFalse, PushInt { value: i() }, PushNamespace { value: i() }, PushNaN, PushNull, PushScope,
        PushShort { value: -2 }, PushString { value: i() }, PushTrue, PushUint { value: i() }, PushUndefined, PushWith, ReturnValue, ReturnVoid, RShift, SetGlobalSlot { index },
        SetLocal { index: 0 }, SetLocal { index: 1 }, SetLocal { index: 2 }, SetLocal { index: 3 }, SetLocal { index }, SetProperty { index: i() }, SetSlot { index }, SetSuper { index: i() },
        Sf32, Sf64, Si16, Si32, Si8, StrictEquals, Subtract, SubtractI, Swap, Sxi1, Sxi16, Sxi8, Throw, TypeOf, Timestamp, URShift,
    ]
}

/// a class, `kit.Rare`, whose methods are the code other compilers write and as3c does not: `if` by
/// each comparison (named by its instruction: 1 where it falls through, 2 where it jumps), a table
/// of jumps, a handler with a scope of its own, `&&` and `||` on a kept copy, counting in whole
/// numbers, and a parent's method called for nothing
pub fn rare() -> Vec<u8> {
    use Op::*;
    let mut p = Pool::default();
    let any = Index::new(0);
    let (class, parent, none) = (p.qname("kit", "Rare"), p.qname("kit", "Base"), p.string(""));
    let (error, caught, reset, run) = (p.qname("", "Error"), p.qname("", "e"), p.qname("", "reset"), p.qname("", "run"));
    let (get, scope) = (|index| GetLocal { index }, [GetLocal { index: 0 }, PushScope]);
    let byte = |value| PushByte { value };
    let len = |ops: &[Op]| code(ops).len() as i32;
    let mut all: Vec<(&str, u32, Vec<Op>, Vec<Exception>)> = Vec::new();
    // (an instruction jumps past the first answer)
    for (name, by) in [("ifnlt", (|offset| IfNlt { offset }) as fn(i32) -> Op), ("ifnle", |offset| IfNle { offset }), ("ifngt", |offset| IfNgt { offset }), ("ifnge", |offset| IfNge { offset }), ("iflt", |offset| IfLt { offset }),
        ("ifle", |offset| IfLe { offset }), ("ifgt", |offset| IfGt { offset }), ("ifge", |offset| IfGe { offset }), ("ifeq", |offset| IfEq { offset }), ("ifne", |offset| IfNe { offset }),
        ("ifstricteq", |offset| IfStrictEq { offset }), ("ifstrictne", |offset| IfStrictNe { offset })] {
        let first = [byte(1), ReturnValue];
        all.push((name, 2, [&scope[..], &[get(1), get(2), by(len(&first))], &first, &[byte(2), ReturnValue]].concat(), vec![]));
    }
    // switch (n) { case 0: return 10; case 1: return 11; default: return 12 }: jumped over, then the
    // table, whose offsets count from its own start
    let cases = [Label, byte(10), ReturnValue, Label, byte(11), ReturnValue, Label, byte(12), ReturnValue];
    let each = len(&cases[..3]);
    let first = -(3 * each + len(&[get(1)]));
    let table = LookupSwitch(Box::new(swf::avm2::types::LookupSwitch { default_offset: first + 2 * each, case_offsets: vec![first, first + each, first + 2 * each].into() }));
    all.push(("choose", 1, [&scope[..], &[Jump { offset: 3 * each }], &cases, &[get(1), table, ReturnVoid]].concat(), vec![]));
    // try { run(); return 1 } catch (e) { return 2 }
    let tried = [&scope[..], &[FindPropStrict { index: run }, CallPropVoid { index: run, num_args: 0 }, byte(1), ReturnValue]].concat();
    let handler = [GetLocal { index: 0 }, PushScope, NewCatch { index: Index::new(0) }, Dup, SetLocal { index: 2 }, Dup, PushScope, Swap, SetSlot { index: 1 }, PopScope, Kill { index: 2 }, byte(2), ReturnValue];
    let (from, to) = (len(&scope) as u32, len(&tried) as u32);
    all.push(("handled", 0, [&tried[..], &handler].concat(), vec![Exception { from_offset: from, to_offset: to, target_offset: to, variable_name: caught, type_name: error }]));
    for (name, by) in [("both", (|offset| IfFalse { offset }) as fn(i32) -> Op), ("either", |offset| IfTrue { offset })] {
        let rest = [Pop, get(2)];
        all.push((name, 2, [&scope[..], &[get(1), Dup, by(len(&rest))], &rest, &[ReturnValue]].concat(), vec![]));
    }
    all.push(("counts", 1, [&scope[..], &[IncLocalI { index: 1 }, get(1), IncrementI, IncrementI, DecrementI, ReturnValue]].concat(), vec![]));
    all.push(("reset", 0, [&scope[..], &[get(0), CallSuperVoid { index: reset, num_args: 0 }, ReturnVoid]].concat(), vec![]));
    let names: Vec<Index<Multiname>> = all.iter().map(|m| p.qname("", m.0)).collect();
    let mut file = p.file(&[], &[], &[]);
    let plain = |n: u32| method(none, any, (0..n).map(|_| MethodParam { name: None, kind: any, default_value: None }).collect(), MethodFlags::empty());
    file.methods = std::iter::once(plain(0)).chain(all.iter().map(|m| plain(m.1))).collect();
    file.method_bodies = std::iter::once(body(0, 1, &[GetLocal { index: 0 }, PushScope, GetLocal { index: 0 }, ConstructSuper { num_args: 0 }, ReturnVoid]))
        .chain(all.iter().enumerate().map(|(i, m)| MethodBody { exceptions: m.3.clone(), ..body(i as u32 + 1, 4, &m.2) })).collect();
    let traits = names.iter().enumerate().map(|(i, n)| member(*n, TraitKind::Method { disp_id: 0, method: Index::new(i as u32 + 1) })).collect();
    file.instances = vec![Instance { name: class, super_name: parent, is_sealed: true, is_final: false, is_interface: false, protected_namespace: None, interfaces: vec![], init_method: Index::new(0), traits }];
    file.classes = vec![Class { init_method: Index::new(0), traits: vec![] }];
    file.scripts = vec![Script { init_method: Index::new(0), traits: vec![member(class, TraitKind::Class { slot_id: 0, class: Index::new(0) })] }];
    written(file)
}

/// a movie with each kind of tag packages have, and in each the parts such tags come with: shapes of
/// all four versions (lines, curves, gradients, pictures as fills, styles changed on the way), both
/// morphs, pictures of every format, sounds, fonts and text, a button, and a clip placing its
/// children with every property a placement has. version 10, 24.5 frames a second, `blocks` last
pub fn every_tag(blocks: &[Vec<u8>]) -> Vec<u8> {
    use swf::*;
    let at = |x: f64, y: f64| Point::new(Twips::from_pixels(x), Twips::from_pixels(y));
    let by = |x: f64, y: f64| PointDelta::new(Twips::from_pixels(x), Twips::from_pixels(y));
    let bounds = |l: f64, t: f64, r: f64, b: f64| Rectangle { x_min: Twips::from_pixels(l), x_max: Twips::from_pixels(r), y_min: Twips::from_pixels(t), y_max: Twips::from_pixels(b) };
    let color = |r, g, b, a| Color { r, g, b, a };
    let text = SwfStr::from_utf8_str;
    let turned = Matrix { a: Fixed16::from_f32(0.75), b: Fixed16::from_f32(-0.25), c: Fixed16::from_f32(0.25), d: Fixed16::from_f32(-1.5), tx: Twips::new(-333), ty: Twips::new(4001) };
    let grown = Matrix { a: Fixed16::from_f32(2.0), d: Fixed16::from_f32(0.5), ..Matrix::IDENTITY };
    let gradient = |alpha: u8, spread, interpolation| Gradient { matrix: turned, spread, interpolation, records: vec![
        GradientRecord { ratio: 0, color: color(200, 10, 20, 255) }, GradientRecord { ratio: 90, color: color(1, 2, 3, alpha) }, GradientRecord { ratio: 255, color: color(20, 200, 10, 255) }] };
    let line = |width: f64, c: Color| LineStyle::new().with_width(Twips::from_pixels(width)).with_color(c);
    let change = |move_to, fill_style_0, fill_style_1, line_style, new_styles| ShapeRecord::StyleChange(Box::new(StyleChangeData { move_to, fill_style_0, fill_style_1, line_style, new_styles }));
    let straight = |x, y| ShapeRecord::StraightEdge { delta: by(x, y) };
    let curved = |x, y, u, v| ShapeRecord::CurvedEdge { control_delta: by(x, y), anchor_delta: by(u, v) };
    // (an edge along each axis, one across both, one longer than one record can say in few bits, and a curve)
    let edges = [straight(40.0, 0.0), straight(0.0, 30.5), straight(-20.0, -10.25), curved(-10.0, 0.0, -10.0, -20.25), straight(900.0, -700.0)];
    let glyph = || vec![change(Some(at(0.0, 0.0)), Some(1), None, None, None), straight(5.0, 0.0), straight(0.0, 5.0), straight(-5.0, -5.0)];
    let shape = |version: u8, id: u16, fill_styles: Vec<FillStyle>, line_styles: Vec<LineStyle>| {
        let mut records = vec![change(Some(at(-3.5, 7.0)), None, Some(1), Some(1), None)];
        records.extend(edges.clone());
        for n in 2..=fill_styles.len() as u32 {
            records.push(change(Some(at(n as f64 * 10.0, 0.0)), Some(n), Some(0), Some(if n as usize <= line_styles.len() { n } else { 0 }), None));
            records.extend(edges.clone());
        }
        if version > 1 {
            records.push(change(None, None, Some(1), Some(1), Some(ShapeStyles { fill_styles: vec![FillStyle::Color(color(9, 8, 7, 255))], line_styles: vec![line(2.0, color(4, 5, 6, 255))] })));
            records.extend(edges.clone());
        }
        let flags = if version == 4 { ShapeFlag::HAS_SCALING_STROKES | ShapeFlag::HAS_NON_SCALING_STROKES | ShapeFlag::NON_ZERO_WINDING_RULE } else { ShapeFlag::HAS_SCALING_STROKES };
        let shape_bounds = bounds(-13.5, -650.0, 950.0, 60.0);
        Tag::DefineShape(Box::new(Shape { version, id, shape_bounds, edge_bounds: if version == 4 { bounds(-12.5, -649.0, 949.0, 59.0) } else { shape_bounds }, flags, styles: ShapeStyles { fill_styles, line_styles }, shape: records }))
    };
    let bitmap = |id, is_smoothed, is_repeating| FillStyle::Bitmap { id, matrix: turned, is_smoothed, is_repeating };
    let (rgb, linear) = (GradientInterpolation::Rgb, GradientInterpolation::LinearRgb);
    let capped = line(3.5, color(60, 70, 80, 90)).with_start_cap(LineCapStyle::Square).with_end_cap(LineCapStyle::None).with_join_style(LineJoinStyle::Miter(Fixed8::from_f32(2.5)))
        .with_allow_scale_x(false).with_allow_scale_y(false).with_is_pixel_hinted(true).with_allow_close(false);
    let filled = line(6.0, color(0, 0, 0, 0)).with_fill_style(FillStyle::LinearGradient(gradient(100, GradientSpread::Pad, rgb))).with_join_style(LineJoinStyle::Bevel);
    let morph = |version: u8, id: u16| {
        let side = |shape_bounds: Rectangle<Twips>, c: Color, width: f64, end: bool| {
            let mut shape = vec![change(Some(at(1.0, 2.0)), (!end).then_some(1), None, (!end).then_some(1), None)];
            // (an edge is straight at one end and bends to the other)
            shape.extend(if end { vec![straight(20.0, 5.0), curved(5.0, 0.0, 0.0, 9.0), straight(-25.0, -14.0)] } else { vec![straight(10.0, 0.0), straight(0.0, 10.0), straight(-10.0, -10.0)] });
            MorphShape { shape_bounds, edge_bounds: shape_bounds, fill_styles: vec![FillStyle::Color(c), FillStyle::RadialGradient(gradient(c.a, GradientSpread::Pad, rgb))], line_styles: vec![line(width, c)], shape }
        };
        let flags = if version == 2 { DefineMorphShapeFlag::HAS_SCALING_STROKES } else { DefineMorphShapeFlag::empty() };
        Tag::DefineMorphShape(Box::new(DefineMorphShape { version, id, flags, start: side(bounds(1.0, 2.0, 11.0, 12.0), color(10, 20, 30, 40), 1.0, false), end: side(bounds(1.0, 2.0, 26.0, 16.0), color(50, 60, 70, 80), 4.0, true) }))
    };
    // (no reader of tags looks inside a picture's bytes: these are only told apart)
    let (indexed, short, full, alpha): (&[u8], &[u8], &[u8], &[u8]) = (&[1; 14], &[2; 8], &[3; 16], &[4; 4]);
    let picture = |version, id, format, width, data| Tag::DefineBitsLossless(DefineBitsLossless { version, id, format, width, height: 2, data });
    let (tables, jpeg): (&[u8], &[u8]) = (&[0xFF, 0xD8, 0xFF, 0xDB, 0, 3, 1, 0xFF, 0xD9], &[0xFF, 0xD8, 0xFF, 0xC0, 0, 2, 0xFF, 0xD9]);
    let format = |compression, sample_rate, is_stereo, is_16_bit| SoundFormat { compression, sample_rate, is_stereo, is_16_bit };
    let mp3 = format(AudioCompression::Mp3, 44100, true, true);
    let place = |version, action, depth| PlaceObject { version, action, depth, matrix: None, color_transform: None, ratio: None, name: None, clip_depth: None, class_name: None, filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None };
    let tinted = ColorTransform { r_multiply: Fixed8::from_f32(0.5), g_multiply: Fixed8::from_f32(-1.0), b_multiply: Fixed8::from_f32(1.0), a_multiply: Fixed8::from_f32(0.25), r_add: 255, g_add: -255, b_add: 0, a_add: 12 };
    let (soft, wide, strong) = (Fixed16::from_f32(4.5), Fixed16::from_f32(12.0), Fixed8::from_f32(1.5));
    let filters = vec![
        Filter::DropShadowFilter(Box::new(DropShadowFilter { color: color(1, 2, 3, 4), blur_x: soft, blur_y: wide, angle: Fixed16::from_f32(0.785), distance: soft, strength: strong, flags: DropShadowFilterFlags::COMPOSITE_SOURCE | DropShadowFilterFlags::from_passes(2) })),
        Filter::BlurFilter(Box::new(BlurFilter { blur_x: soft, blur_y: wide, flags: BlurFilterFlags::from_passes(3) })),
        Filter::GlowFilter(Box::new(GlowFilter { color: color(5, 6, 7, 8), blur_x: soft, blur_y: wide, strength: strong, flags: GlowFilterFlags::INNER_GLOW | GlowFilterFlags::COMPOSITE_SOURCE | GlowFilterFlags::from_passes(1) })),
        Filter::BevelFilter(Box::new(BevelFilter { shadow_color: color(1, 1, 1, 255), highlight_color: color(2, 2, 2, 128), blur_x: soft, blur_y: wide, angle: soft, distance: wide, strength: strong, flags: BevelFilterFlags::COMPOSITE_SOURCE | BevelFilterFlags::ON_TOP | BevelFilterFlags::from_passes(1) })),
        Filter::GradientGlowFilter(Box::new(GradientFilter { colors: gradient(50, GradientSpread::Pad, rgb).records, blur_x: soft, blur_y: wide, angle: soft, distance: wide, strength: strong, flags: GradientFilterFlags::COMPOSITE_SOURCE | GradientFilterFlags::from_passes(1) })),
        Filter::ColorMatrixFilter(Box::new(ColorMatrixFilter { matrix: std::array::from_fn(|i| i as f32 * 0.25 - 1.0) })),
    ];
    let info = |event, num_loops, envelope| Box::new(SoundInfo { event, in_sample: None, out_sample: None, num_loops, envelope });
    let clip = Tag::DefineSprite(Sprite { id: 40, num_frames: 4, tags: vec![
        Tag::SoundStreamHead2(SoundStreamHead { stream_format: mp3.clone(), playback_format: mp3.clone(), num_samples_per_block: 1152, latency_seek: 0 }),
        Tag::FrameLabel(FrameLabel { label: text("wait"), is_anchor: false }),
        Tag::PlaceObject(Box::new(PlaceObject { matrix: Some(turned), name: Some(text("body")), ..place(2, PlaceObjectAction::Place(1), 1) })),
        Tag::PlaceObject(Box::new(PlaceObject { matrix: Some(grown), clip_depth: Some(9), ..place(2, PlaceObjectAction::Place(4), 2) })),
        Tag::PlaceObject(Box::new(PlaceObject { matrix: Some(Matrix::IDENTITY), color_transform: Some(tinted), name: Some(text("glow")), filters: Some(filters), blend_mode: Some(BlendMode::Add), is_bitmap_cached: Some(true), is_visible: Some(false), ..place(3, PlaceObjectAction::Place(5), 3) })),
        Tag::PlaceObject(Box::new(PlaceObject { ratio: Some(0), matrix: Some(turned), ..place(2, PlaceObjectAction::Place(6), 4) })),
        Tag::StartSound(StartSound { id: 30, sound_info: info(SoundEvent::Event, 1, None) }),
        Tag::ShowFrame,
        Tag::FrameLabel(FrameLabel { label: text("hit"), is_anchor: true }),
        Tag::PlaceObject(Box::new(PlaceObject { matrix: Some(grown), ..place(2, PlaceObjectAction::Modify, 1) })),
        Tag::PlaceObject(Box::new(PlaceObject { matrix: Some(turned), has_image: true, ..place(3, PlaceObjectAction::Replace(21), 3) })),
        Tag::PlaceObject(Box::new(PlaceObject { ratio: Some(0x8000), ..place(2, PlaceObjectAction::Modify, 4) })),
        Tag::StartSound(StartSound { id: 30, sound_info: Box::new(SoundInfo { in_sample: Some(100), out_sample: Some(90000), ..*info(SoundEvent::Start, 3, Some(vec![SoundEnvelopePoint { sample: 0, left_volume: 1.0, right_volume: 0.0 }, SoundEnvelopePoint { sample: 44100, left_volume: 0.5, right_volume: 1.0 }])) }) }),
        Tag::ShowFrame,
        Tag::RemoveObject(RemoveObject { depth: 4, character_id: None }),
        Tag::StartSound(StartSound { id: 30, sound_info: info(SoundEvent::Stop, 0, None) }),
        Tag::ShowFrame,
        Tag::ShowFrame,
    ] });
    let fonts = |id| Tag::DefineFont2(Box::new(Font {
        version: 3, id, name: text("Kit Sans"), language: Language::Latin, flags: FontFlag::HAS_WIDE_CODES | FontFlag::HAS_LAYOUT | FontFlag::IS_BOLD,
        layout: Some(FontLayout { ascent: 900, descent: 200, leading: -20, kerning: vec![] }),
        glyphs: vec![Glyph { shape_records: glyph(), code: 65, advance: 500, bounds: Some(Rectangle::default()) }, Glyph { shape_records: glyph(), code: 0x263A, advance: 700, bounds: Some(Rectangle::default()) }],
    }));
    let words = Text { id: 33, bounds: bounds(0.0, 0.0, 50.0, 12.0), matrix: turned, records: vec![
        TextRecord { font_id: Some(32), color: Some(color(11, 22, 33, 255)), x_offset: None, y_offset: Some(Twips::from_pixels(9.0)), height: Some(Twips::from_pixels(12.0)), glyphs: vec![GlyphEntry { index: 0, advance: 100 }, GlyphEntry { index: 1, advance: -40 }] },
        TextRecord { font_id: None, color: None, x_offset: Some(Twips::from_pixels(-4.0)), y_offset: None, height: None, glyphs: vec![GlyphEntry { index: 1, advance: 0 }] }] };
    let field = EditText::new().with_id(34).with_bounds(bounds(-2.0, -2.0, 102.0, 22.0)).with_font_id(32, Twips::from_pixels(14.0)).with_color(Some(color(1, 2, 3, 200))).with_max_length(Some(12))
        .with_layout(Some(TextLayout { align: TextAlign::Center, left_margin: Twips::new(10), right_margin: Twips::new(20), indent: Twips::new(5), leading: Twips::new(-30) }))
        .with_initial_text(Some(text("<b>caf\u{e9}</b>"))).with_is_html(true).with_is_multiline(true).with_is_word_wrap(true).with_is_read_only(true).with_use_outlines(true);
    let button = Button { id: 36, is_track_as_menu: false, actions: vec![], records: vec![
        ButtonRecord { states: ButtonState::UP | ButtonState::OVER, id: 1, depth: 1, matrix: turned, color_transform: tinted, filters: vec![], blend_mode: BlendMode::Normal },
        ButtonRecord { states: ButtonState::HIT_TEST, id: 4, depth: 2, matrix: Matrix::IDENTITY, color_transform: ColorTransform::default(), filters: vec![], blend_mode: BlendMode::Normal }] };
    let wave: Vec<u8> = (0..64).collect();
    let mut tags = vec![
        Tag::FileAttributes(FileAttributes::IS_ACTION_SCRIPT_3 | FileAttributes::HAS_METADATA),
        Tag::Metadata(text("<rdf:RDF/>")),
        Tag::SetBackgroundColor(color(12, 34, 56, 255)),
        Tag::DefineSceneAndFrameLabelData(DefineSceneAndFrameLabelData { scenes: vec![FrameLabelData { frame_num: 0, label: text("Scene 1") }], frame_labels: vec![FrameLabelData { frame_num: 1, label: text("later") }] }),
        shape(1, 1, vec![FillStyle::Color(color(1, 2, 3, 255)), bitmap(20, true, false)], vec![line(0.05, color(7, 8, 9, 255))]),
        shape(2, 2, vec![FillStyle::LinearGradient(gradient(255, GradientSpread::Pad, rgb)), FillStyle::Color(color(3, 2, 1, 255))], vec![]),
        shape(3, 4, vec![FillStyle::RadialGradient(gradient(60, GradientSpread::Pad, rgb)), bitmap(21, false, true), bitmap(0xFFFF, false, false)], vec![line(1.0, color(1, 1, 1, 128))]),
        shape(4, 5, vec![FillStyle::FocalGradient { gradient: gradient(70, GradientSpread::Reflect, linear), focal_point: Fixed8::from_f32(-0.5) }, FillStyle::LinearGradient(gradient(9, GradientSpread::Repeat, rgb))], vec![capped, filled]),
        morph(1, 6), morph(2, 7),
        picture(1, 20, BitmapFormat::ColorMap8 { num_colors: 1 }, 3, indexed), picture(1, 23, BitmapFormat::Rgb15, 1, short), picture(2, 21, BitmapFormat::Rgb32, 2, full),
        Tag::JpegTables(tables), Tag::DefineBits { id: 24, jpeg_data: jpeg }, Tag::DefineBitsJpeg2 { id: 25, jpeg_data: jpeg },
        Tag::DefineBitsJpeg3(DefineBitsJpeg3 { id: 26, version: 3, deblocking: Fixed8::ZERO, data: jpeg, alpha_data: alpha }),
        Tag::DefineSound(Sound { id: 30, format: mp3, num_samples: 1152, data: &wave }),
        Tag::DefineSound(Sound { id: 31, format: format(AudioCompression::Uncompressed, 11025, false, false), num_samples: 64, data: &wave }),
        fonts(32), Tag::DefineFontAlignZones { id: 32, thickness: FontThickness::Medium, zones: vec![FontAlignZone { left: 1, width: 2, bottom: -3, height: 4 }, FontAlignZone { left: 5, width: 6, bottom: 7, height: 8 }] },
        Tag::DefineFontName { id: 32, name: text("Kit Sans"), copyright_info: text("ours") },
        Tag::DefineText(Box::new(words.clone())), Tag::DefineText2(Box::new(Text { id: 35, ..words })),
        Tag::CsmTextSettings(CsmTextSettings { id: 33, use_advanced_rendering: true, grid_fit: TextGridFit::SubPixel, thickness: 0.5, sharpness: -0.25 }),
        Tag::DefineEditText(Box::new(field)), Tag::DefineButton2(Box::new(button)), clip,
        Tag::DefineScalingGrid { id: 40, splitter_rect: bounds(1.0, 1.0, 5.0, 5.0) },
        Tag::DefineBinaryData(DefineBinaryData { id: 41, data: &wave[..9] }),
    ];
    for (i, block) in blocks.iter().enumerate() {
        tags.push(if i == 0 { Tag::DoAbc(block) } else { Tag::DoAbc2(DoAbc2 { flags: if i % 2 == 1 { DoAbc2Flag::LAZY_INITIALIZE } else { DoAbc2Flag::empty() }, name: text("kit"), data: block }) });
    }
    tags.extend([
        Tag::SymbolClass(vec![SymbolClassLink { id: 40, class_name: text("kit_fla.Widget_7") }, SymbolClassLink { id: 41, class_name: text("kit.Data") }]),
        Tag::PlaceObject(Box::new(PlaceObject { matrix: Some(Matrix::IDENTITY), name: Some(text("stage")), ..place(2, PlaceObjectAction::Place(40), 1) })),
        Tag::ShowFrame, Tag::ShowFrame,
    ]);
    let header = Header { compression: Compression::None, version: 10, stage_size: bounds(0.0, 0.0, 640.0, 360.0), frame_rate: Fixed8::from_f32(24.5), num_frames: 2 };
    let mut out = Vec::new();
    write_swf(&header, &tags, &mut out).expect("the movie is written");
    out
}

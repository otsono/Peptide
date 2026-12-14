//! The patcher's reads of a Fraymakers build, found by name (functions, types, fields, natives),
//! its read-only inspection and `doctor`, and the small helpers the patch is written with.

use super::*;

/// A type written out by what it is (its kind, its name, what it wraps or holds), so two builds
/// can be compared by meaning where their type numbers differ.
pub(crate) fn describe_type(code: &Bytecode, t: &hlbc::types::Type) -> String {
    use hlbc::types::Type as T;
    let short = |r: &hlbc::types::RefType| match code.types.get(r.0) {
        Some(T::Obj(o)) | Some(T::Struct(o)) => s(code, o.name).to_string(),
        Some(T::Enum { name, .. }) | Some(T::Abstract { name }) => s(code, *name).to_string(),
        Some(T::Virtual { fields }) => format!("virtual({})", fields.len()),
        Some(T::Fun(f)) | Some(T::Method(f)) => format!("fun({})", f.args.len()),
        Some(T::Ref(r)) => format!("ref(t{})", r.0),
        Some(T::Null(r)) => format!("null(t{})", r.0),
        Some(other) => format!("{other:?}").to_lowercase(),
        None => "?".into(),
    };
    match t {
        T::Obj(o) | T::Struct(o) => format!("obj {}", s(code, o.name)),
        T::Enum { name, .. } => format!("enum {}", s(code, *name)),
        T::Abstract { name } => format!("abstract {}", s(code, *name)),
        T::Virtual { fields } => format!("virtual {{ {} }}",
            fields.iter().map(|f| format!("{}: {}", s(code, f.name), short(&f.t))).collect::<Vec<_>>().join(", ")),
        T::Fun(f) | T::Method(f) => format!("fun({}) -> {}",
            f.args.iter().map(&short).collect::<Vec<_>>().join(", "), short(&f.ret)),
        T::Ref(r) => format!("ref<{}>", short(r)),
        T::Null(r) => format!("null<{}>", short(r)),
        T::Packed(r) => format!("packed<{}>", short(r)),
        other => format!("{other:?}").to_lowercase(),
    }
}

/// The types every patch needs, by what they are. a build numbers its types in the order its own
/// code first uses them, so the same type sits at a different number from one build to the next
/// (and between the two boot files one install ships); a number written down here would name
/// whatever happens to sit there. each is found in the bytecode being patched, once, before any
/// op is written.
pub(crate) mod ty {
    use super::{find_type, Bytecode};
    use hlbc::types::Type as T;
    use std::sync::OnceLock;

    pub struct Known {
        void: usize, int: usize, float: usize, boolean: usize, type_: usize, dynamic: usize,
        array: usize, string: usize, array_obj: usize, dynobj: usize, interp: usize,
    }
    static KNOWN: OnceLock<Known> = OnceLock::new();

    /// Find them all in `code`. Called at the top of a patch; an engine that lacks one fails
    /// here, by name, instead of running with a register of the wrong type.
    pub fn resolve(code: &Bytecode) -> anyhow::Result<()> {
        let kind = |what: &str, is: fn(&T) -> bool| code.types.iter().position(is)
            .ok_or_else(|| anyhow::anyhow!("this build has no {what} type"));
        let class = |name: &str| find_type(code, name)
            .ok_or_else(|| anyhow::anyhow!("type not found: {name}"));
        let known = Known {
            void: kind("void", |t| matches!(t, T::Void))?,
            int: kind("i32", |t| matches!(t, T::I32))?,
            float: kind("f64", |t| matches!(t, T::F64))?,
            boolean: kind("bool", |t| matches!(t, T::Bool))?,
            type_: kind("type", |t| matches!(t, T::Type))?,
            dynamic: kind("dynamic", |t| matches!(t, T::Dyn))?,
            array: kind("array", |t| matches!(t, T::Array))?,
            dynobj: kind("dynamic object", |t| matches!(t, T::DynObj))?,
            string: class("String")?,
            array_obj: class("hl.types.ArrayObj")?,
            interp: class("hscript.Interp")?,
        };
        let _ = KNOWN.set(known);
        Ok(())
    }

    fn known() -> &'static Known {
        KNOWN.get().expect("ty::resolve runs before any patch")
    }
    pub fn void() -> usize { known().void }
    pub fn int() -> usize { known().int }
    pub fn float() -> usize { known().float }
    pub fn boolean() -> usize { known().boolean }
    pub fn type_() -> usize { known().type_ }
    pub fn dynamic() -> usize { known().dynamic }
    pub fn array() -> usize { known().array }
    pub fn string() -> usize { known().string }
    pub fn array_obj() -> usize { known().array_obj }
    pub fn dynobj() -> usize { known().dynobj }
    pub fn interp() -> usize { known().interp }
}

/// The type index of a function's `n`th argument (a method's `this` is argument 0).
pub(crate) fn fn_arg_type(code: &Bytecode, findex: usize, n: usize) -> anyhow::Result<usize> {
    fn_sig(code, findex)?.args.get(n).map(|t| t.0)
        .ok_or_else(|| anyhow::anyhow!("{} takes no argument {n}", fn_label(code, findex)))
}

/// The type index a function returns.
pub(crate) fn fn_ret_type(code: &Bytecode, findex: usize) -> anyhow::Result<usize> {
    Ok(fn_sig(code, findex)?.ret.0)
}

pub(crate) fn fn_sig(code: &Bytecode, findex: usize) -> anyhow::Result<&hlbc::types::TypeFun> {
    let t = code.functions.iter().find(|f| f.findex.0 == findex).map(|f| f.t)
        .or_else(|| code.natives.iter().find(|n| n.findex.0 == findex).map(|n| n.t))
        .ok_or_else(|| anyhow::anyhow!("no function {findex}"))?;
    match code.types.get(t.0) {
        Some(hlbc::types::Type::Fun(sig) | hlbc::types::Type::Method(sig)) => Ok(sig),
        _ => anyhow::bail!("function {findex} has no signature"),
    }
}

/// The type of a named field of a structural (field-list) type.
pub(crate) fn virtual_field_type(code: &Bytecode, t: usize, field: &str) -> anyhow::Result<usize> {
    match code.types.get(t) {
        Some(hlbc::types::Type::Virtual { fields }) => fields.iter().find(|f| s(code, f.name) == field).map(|f| f.t.0)
            .ok_or_else(|| anyhow::anyhow!("t{t} has no field {field}")),
        _ => anyhow::bail!("t{t} is not a field-list type (looking for {field})"),
    }
}

/// Ops whose registers can't hold what the op reads or writes: an object made in a register that
/// isn't an object's, a field read off something with no such field, a call handed the wrong
/// number of arguments or a value of another size. the engine checks none of this as it loads; it
/// stops (or reads past a value) on the first one it compiles. run over a patched file, it turns
/// a patch that doesn't fit the build into a message that says where.
pub(crate) fn check_ops(code: &Bytecode) -> Vec<String> {
    use hlbc::types::{RefFun, RefType, Type as T};
    // how a value of a type is held: its width, and whether it is a float
    let held = |t: RefType| match code.types.get(t.0) {
        Some(T::Void) => 0u8,
        Some(T::UI8 | T::Bool) => 1,
        Some(T::UI16) => 2,
        Some(T::I32) => 3,
        Some(T::I64) => 4,
        Some(T::F32) => 5,
        Some(T::F64) => 6,
        Some(_) => 7, // a pointer
        None => 255,
    };
    let sig_of: std::collections::HashMap<usize, &hlbc::types::TypeFun> = code.functions.iter().map(|f| (f.findex.0, f.t))
        .chain(code.natives.iter().map(|n| (n.findex.0, n.t)))
        .filter_map(|(i, t)| match code.types.get(t.0) { Some(T::Fun(s) | T::Method(s)) => Some((i, s)), _ => None })
        .collect();
    let mut out = Vec::new();
    for f in &code.functions {
        let reg = |r: &Reg| f.regs.get(r.0 as usize).copied();
        let mut flag = |i: usize, why: String| {
            let pn = f.parent.and_then(|rt| type_name_of(code, rt)).unwrap_or("");
            out.push(format!("fn {} {pn}::{} op{i}: {why}", f.findex.0, s(code, f.name)));
        };
        let name = |t: RefType| code.types.get(t.0).map(|x| describe_type(code, x)).unwrap_or_else(|| format!("t{} (no such type)", t.0));
        for (i, op) in f.ops.iter().enumerate() {
            let call = |fun: &RefFun, dst: &Reg, args: &[&Reg]| -> Option<String> {
                let sig = sig_of.get(&fun.0)?;
                // fewer than it takes leaves the rest unset, which the engine runs (a trailing
                // optional argument); more than it takes has nowhere to go
                if args.len() > sig.args.len() {
                    return Some(format!("call of f{} with {} argument(s), it takes {}", fun.0, args.len(), sig.args.len()));
                }
                for (k, (a, want)) in args.iter().zip(&sig.args).enumerate() {
                    let Some(have) = reg(a) else { return Some(format!("argument {k} is r{}, past the function's registers", a.0)) };
                    if held(have) != held(*want) {
                        return Some(format!("call of f{} argument {k}: r{} is {}, it takes {}", fun.0, a.0, name(have), name(*want)));
                    }
                }
                // a result kept in a void register is a result thrown away
                let have = reg(dst)?;
                (held(sig.ret) != 0 && held(have) != 0 && held(have) != held(sig.ret))
                    .then(|| format!("call of f{} gives {}, kept in r{} which is {}", fun.0, name(sig.ret), dst.0, name(have)))
            };
            let why = match op {
                Opcode::New { dst } => match reg(dst) {
                    None => Some(format!("new into r{}, past the function's registers", dst.0)),
                    Some(t) => (!matches!(code.types.get(t.0), Some(T::Obj(_) | T::Struct(_) | T::DynObj | T::Virtual { .. })))
                        .then(|| format!("new into r{}, which is {}", dst.0, name(t))),
                },
                Opcode::Field { dst, obj, field } | Opcode::SetField { obj, field, src: dst } => match (reg(obj), reg(dst)) {
                    (Some(ot), Some(vt)) => {
                        let ft = match code.types.get(ot.0) {
                            Some(T::Obj(o) | T::Struct(o)) => o.fields.get(field.0).map(|x| x.t),
                            Some(T::Virtual { fields }) => fields.get(field.0).map(|x| x.t),
                            _ => None,
                        };
                        match ft {
                            None => Some(format!("field {} of r{}, which is {}", field.0, obj.0, name(ot))),
                            Some(ft) => (held(ft) != held(vt))
                                .then(|| format!("field {} of r{} is {}, moved through r{} which is {}", field.0, obj.0, name(ft), dst.0, name(vt))),
                        }
                    }
                    _ => Some("a field op on a register past the function's own".to_string()),
                },
                Opcode::GetGlobal { dst, global } | Opcode::SetGlobal { global, src: dst } => match (code.globals.get(global.0), reg(dst)) {
                    (Some(gt), Some(vt)) => (held(*gt) != held(vt))
                        .then(|| format!("global {} is {}, moved through r{} which is {}", global.0, name(*gt), dst.0, name(vt))),
                    _ => Some(format!("global {} or r{} does not exist", global.0, dst.0)),
                },
                Opcode::Call0 { dst, fun } => call(fun, dst, &[]),
                Opcode::Call1 { dst, fun, arg0 } => call(fun, dst, &[arg0]),
                Opcode::Call2 { dst, fun, arg0, arg1 } => call(fun, dst, &[arg0, arg1]),
                Opcode::Call3 { dst, fun, arg0, arg1, arg2 } => call(fun, dst, &[arg0, arg1, arg2]),
                Opcode::Call4 { dst, fun, arg0, arg1, arg2, arg3 } => call(fun, dst, &[arg0, arg1, arg2, arg3]),
                Opcode::CallN { dst, fun, args } => call(fun, dst, &args.iter().collect::<Vec<_>>()),
                _ => None,
            };
            if let Some(why) = why { flag(i, why); }
        }
    }
    out
}

/// Find the index into `code.functions` of the function whose findex == target.
pub(crate) fn function_index_by_findex(code: &Bytecode, findex: usize) -> Option<usize> {
    code.functions.iter().position(|f| f.findex.0 == findex)
}

// ---- name-based symbol resolver (robust across engine versions) -------------

pub(crate) fn s(code: &Bytecode, r: hlbc::types::RefString) -> &str {
    code.strings[r.0].as_str()
}

/// Type index of an Obj/Struct class by its fully-qualified name.
pub(crate) fn find_type(code: &Bytecode, name: &str) -> Option<usize> {
    (0..code.types.len()).find(|&i| {
        code.types[i]
            .get_type_obj()
            .map(|o| s(code, o.name) == name)
            .unwrap_or(false)
    })
}

/// Absolute field index (hierarchy-inclusive) of `field` within Obj type `tidx`.
pub(crate) fn find_field(code: &Bytecode, tidx: usize, field: &str) -> Option<usize> {
    code.types[tidx]
        .get_type_obj()
        .and_then(|o| o.fields.iter().position(|f| s(code, f.name) == field))
}

/// findex of a native function by name (natives live in a separate pool).
pub(crate) fn find_native(code: &Bytecode, name: &str) -> Option<usize> {
    code.natives
        .iter()
        .find(|n| s(code, n.name) == name)
        .map(|n| n.findex.0)
}

pub(crate) fn type_name_of(code: &Bytecode, rt: hlbc::types::RefType) -> Option<&str> {
    code.types
        .get(rt.0)
        .and_then(|t| t.get_type_obj())
        .map(|o| s(code, o.name))
}

/// Global-table index of a class's statics object, by the class's (`$`-prefixed)
/// statics type name. Engine recompiles renumber the global table, so a statics
/// object that used to sit at a pinned index must be found by its type instead.
pub(crate) fn find_statics_global(code: &Bytecode, statics_type_name: &str) -> Option<usize> {
    let t = find_type(code, statics_type_name)?;
    code.globals.iter().position(|g| g.0 == t)
}

/// findex of a function by short name, optionally constrained to a parent type.
pub(crate) fn find_fn(code: &Bytecode, name: &str, parent: Option<&str>) -> Option<usize> {
    code.functions
        .iter()
        .find(|f| {
            s(code, f.name) == name
                && match parent {
                    None => true,
                    Some(p) => f.parent.and_then(|rt| type_name_of(code, rt)) == Some(p),
                }
        })
        .map(|f| f.findex.0)
}

/// List a class's methods (proto names + findexes) — handy for discovery.
pub(crate) fn list_methods(code: &Bytecode, type_name: &str) {
    if let Some(ti) = find_type(code, type_name) {
        if let Some(o) = code.types[ti].get_type_obj() {
            eprintln!("  methods of {type_name} (type {ti}):");
            for p in &o.protos {
                eprintln!("    {} -> findex {}", s(code, p.name), p.findex.0);
            }
        }
    } else {
        eprintln!("  TYPE NOT FOUND: {type_name}");
    }
}

/// Human label for a findex: "Parent::name@findex" (or native).
pub(crate) fn fn_label(code: &Bytecode, findex: usize) -> String {
    if let Some(fi) = function_index_by_findex(code, findex) {
        let f = &code.functions[fi];
        let pn = f.parent.and_then(|rt| type_name_of(code, rt)).unwrap_or("?");
        return format!("{pn}::{}@{findex}", s(code, f.name));
    }
    if let Some(n) = code.natives.iter().find(|n| n.findex.0 == findex) {
        return format!("native {}.{}@{findex}", s(code, n.lib), s(code, n.name));
    }
    format!("?@{findex}")
}

/// Disassemble a function by findex, annotating call targets, fields, strings,
/// globals and the function's own register types / arg signature.
pub(crate) fn disasm(code: &Bytecode, findex: usize) {
    let Some(fi) = function_index_by_findex(code, findex) else {
        eprintln!("no function with findex {findex}");
        return;
    };
    let f = &code.functions[fi];
    let pn = f.parent.and_then(|rt| type_name_of(code, rt)).unwrap_or("?");
    eprintln!("== {pn}::{}@{findex} (fn #{fi}) ==", s(code, f.name));
    // register types
    for (i, r) in f.regs.iter().enumerate() {
        let tn = type_name_of(code, *r)
            .map(|x| x.to_string())
            .unwrap_or_else(|| format!("t{}", r.0));
        eprintln!("   reg{i}: {tn}");
    }
    let field_name = |rt: hlbc::types::RefType, idx: usize| -> String {
        // walk obj fields (flattened) — best-effort name lookup
        code.types
            .get(rt.0)
            .and_then(|t| t.get_type_obj())
            .and_then(|o| o.fields.get(idx).map(|fl| s(code, fl.name).to_string()))
            .unwrap_or_else(|| format!("#{idx}"))
    };
    for (i, op) in f.ops.iter().enumerate() {
        let mut note = String::new();
        match op {
            Opcode::Call0 { fun, .. }
            | Opcode::Call1 { fun, .. }
            | Opcode::Call2 { fun, .. }
            | Opcode::Call3 { fun, .. }
            | Opcode::Call4 { fun, .. }
            | Opcode::CallN { fun, .. } => note = format!("  ; {}", fn_label(code, fun.0)),
            Opcode::CallMethod { field, .. } | Opcode::CallThis { field, .. } => {
                note = format!("  ; method proto #{}", field.0)
            }
            Opcode::Field { obj, field, .. } | Opcode::SetField { obj, field, .. } => {
                let rt = f.regs.get(obj.0 as usize).copied();
                if let Some(rt) = rt {
                    note = format!("  ; .{} (of {})", field_name(rt, field.0),
                        type_name_of(code, rt).unwrap_or("?"));
                }
            }
            Opcode::String { ptr, .. } => {
                note = format!("  ; {:?}", code.strings[ptr.0].as_str())
            }
            Opcode::Int { ptr, .. } => note = format!("  ; ={}", code.ints[ptr.0]),
            Opcode::GetGlobal { global, .. } | Opcode::SetGlobal { global, .. } => {
                // is it a const string global?
                if let Some(consts) = &code.constants {
                    if let Some(c) = consts.iter().find(|c| c.global.0 == global.0) {
                        if let Some(&sidx) = c.fields.first() {
                            note = format!("  ; const str {:?}", code.strings[sidx].as_str());
                        }
                    }
                }
            }
            Opcode::Type { ty, .. } => {
                note = format!("  ; type {}", type_name_of(code, *ty)
                    .map(|x| x.to_string()).unwrap_or_else(|| format!("t{}", ty.0)))
            }
            Opcode::DynGet { field, .. } | Opcode::DynSet { field, .. } => {
                note = format!("  ; dynfield str {:?}", code.strings[field.0].as_str())
            }
            _ => {}
        }
        let lineinfo = f.debug_info.as_ref()
            .and_then(|d| d.get(i))
            .map(|(file, line)| {
                let fname = code.debug_files.as_ref()
                    .and_then(|files| files.get(*file))
                    .map(|s| s.as_str())
                    .unwrap_or("?");
                format!("  @{fname}:{line}")
            })
            .unwrap_or_default();
        eprintln!("  {i:4}:{lineinfo} {op:?}{note}");
    }
}

/// Print resolutions for everything the injection needs (validates the resolver).
pub(crate) fn inspect(code: &Bytecode) {
    let t = |n: &str| match find_type(code, n) {
        Some(i) => format!("type {i}"),
        None => "MISSING".into(),
    };
    let f = |n: &str, p: Option<&str>| match find_fn(code, n, p) {
        Some(i) => format!("findex {i}"),
        None => "MISSING".into(),
    };
    let fld = |tn: &str, fnm: &str| match find_type(code, tn).and_then(|ti| find_field(code, ti, fnm)) {
        Some(i) => format!("field {i}"),
        None => "MISSING".into(),
    };

    eprintln!("== TYPES ==");
    for n in [
        "sys.net.Socket",
        "sys.net.Host",
        "sys.net._Socket.SocketOutput",
        "sys.net._Socket.SocketInput",
        "String",
        "haxe.io.Bytes",
        "fraymakers.core.FraymakersMatchSettings",
        "pxf.core.MatchSettings",
    ] {
        eprintln!("  {n:50} {}", t(n));
    }

    eprintln!("== FUNCTIONS ==");
    for (n, p) in [
        ("__constructor__", Some("sys.net.Socket")),
        ("connect", Some("sys.net.Socket")),
        ("setBlocking", Some("sys.net.Socket")),
        ("__constructor__", Some("sys.net.Host")),
        ("ofString", Some("haxe.io.Bytes")),
        ("startMatch", None),
        ("createMatchSettings", None),
        ("createMatchSettingsConfig", None),
        ("onLoaded", Some("fraymakers.Main")),
        ("update", Some("fraymakers.Main")),
    ] {
        eprintln!("  {n:22} parent={p:?} -> {}", f(n, p));
    }

    eprintln!("== FIELDS ==");
    for (tn, fnm) in [
        ("sys.net.Socket", "output"),
        ("sys.net.Socket", "input"),
        ("pxf.core.MatchSettings", "matchConfig"),
        ("pxf.core.MatchSettings", "playerConfigs"),
    ] {
        eprintln!("  {tn}.{fnm:16} {}", fld(tn, fnm));
    }

    eprintln!("== METHODS (string-write candidates) ==");
    list_methods(code, "sys.net._Socket.SocketOutput");
    list_methods(code, "haxe.io.Output");
}

// ---- edit helpers -----------------------------------------------------------

pub(crate) fn add_string(code: &mut Bytecode, val: &str) -> usize {
    let i = code.strings.len();
    code.strings.push(hlbc::Str::from(val));
    i
}

/// Create a real `String` *object* constant and return its GLOBAL index.
/// HL's `String` opcode only yields raw bytes — actual String objects come from
/// constant-initialized globals: ConstantDef{global, fields:[strPoolIdx, intPoolIdxOfLen]}.
/// GetGlobal on the returned index yields a usable String (valid .bytes/.length).
pub(crate) fn add_string_const(code: &mut Bytecode, val: &str) -> usize {
    let str_idx = add_string(code, val);
    let len_idx = add_int(code, val.chars().count() as i32);
    let g_idx = code.globals.len();
    code.globals.push(hlbc::types::RefType(ty::string())); // String
    code.constants
        .get_or_insert_with(Vec::new)
        .push(hlbc::types::ConstantDef {
            global: hlbc::types::RefGlobal(g_idx),
            fields: vec![str_idx, len_idx],
        });
    g_idx
}

// Fraymakers multiplayer: extra players (parts[4..]) join the live match one per frame,
// once the match exists. each player's config comes from the engine's own factory, so it
// is built the way the game builds one (see docs/ENGINE_INTERNALS.local.md).
pub(crate) const FM_MULTIPLAYER: bool = true;

pub(crate) fn add_int(code: &mut Bytecode, val: i32) -> usize {
    // Reuse if already present (ints pool is small-ish); else append.
    if let Some(i) = code.ints.iter().position(|&x| x == val) {
        return i;
    }
    let i = code.ints.len();
    code.ints.push(val);
    i
}


// ---- headless match settings (data-file driven) -----------------------------

/// Resolve the Fraymakers-side match settings from the SHARED source of truth
/// (`crate::interpreter::load_match_settings`, parsing the same
/// `match_settings.conf` SSF2 reads), so both engines spawn the same match.
/// All config *logic/values* live in interpreter.rs; the `s` bytecode merely
/// bakes these constants into the match settings it starts the match with.
/// Returns the full struct; the builder maps each field onto the engine's own
/// settings (lives, time, item frequency, damage ratio, start damage, size ratio,
/// team attack). Stamina has no FM equivalent and is a no-op here (mirror
/// of assists being a no-op on SSF2).
pub(crate) fn load_match_settings() -> crate::interpreter::MatchSettings {
    crate::interpreter::load_match_settings()
}

pub(crate) fn require_type(code: &Bytecode, name: &str) -> anyhow::Result<usize> {
    find_type(code, name).ok_or_else(|| anyhow::anyhow!("type not found: {name}"))
}
pub(crate) fn require_fn(code: &Bytecode, name: &str, parent: Option<&str>) -> anyhow::Result<usize> {
    find_fn(code, name, parent).ok_or_else(|| anyhow::anyhow!("fn not found: {name} parent={parent:?}"))
}
pub(crate) fn require_field(code: &Bytecode, tname: &str, fname: &str) -> anyhow::Result<usize> {
    let ti = require_type(code, tname)?;
    find_field(code, ti, fname).ok_or_else(|| anyhow::anyhow!("field not found: {tname}.{fname}"))
}
/// a field's index and the type it holds, so a register can be made to receive it
pub(crate) fn require_field_typed(code: &Bytecode, tname: &str, fname: &str) -> anyhow::Result<(usize, usize)> {
    let ti = require_type(code, tname)?;
    let fi = find_field(code, ti, fname).ok_or_else(|| anyhow::anyhow!("field not found: {tname}.{fname}"))?;
    let ty = code.types[ti].get_type_obj().map(|o| o.fields[fi].t.0)
        .ok_or_else(|| anyhow::anyhow!("no object type: {tname}"))?;
    Ok((fi, ty))
}

/// Resolve every entry in `manifest::MANIFEST` against a loaded bytecode, using the
/// SAME read-only resolvers the real patch uses (so the doctor can never disagree
/// with `connect_edit` about whether a symbol exists). Renders a live progress bar
/// when stderr is a TTY. Returns one `SymStatus` per symbol.
pub(crate) fn doctor(code: &Bytecode) -> Vec<manifest::SymStatus> {
    use manifest::{Kind, MANIFEST};
    let total = MANIFEST.len();
    let tty = manifest::is_tty();
    let mut out = Vec::with_capacity(total);
    for (i, sym) in MANIFEST.iter().enumerate() {
        let label = sym.label();
        // TTY -> in-place live bar; non-TTY (e.g. spawned by the GUI/TUI boot) ->
        // machine-parseable lines the parent captures to drive its own progress bar.
        if tty {
            manifest::render_live(i, total, &label);
        } else {
            manifest::emit_machine_progress(i, total, &label);
        }
        let resolved = match sym.kind {
            Kind::Fn => find_fn(code, sym.name, sym.parent),
            Kind::Native => find_native(code, sym.name),
            Kind::Type => find_type(code, sym.name),
            Kind::Field => sym
                .parent
                .and_then(|p| find_type(code, p))
                .and_then(|ti| find_field(code, ti, sym.name)),
        };
        out.push(manifest::SymStatus {
            group: sym.group,
            label,
            why: sym.why,
            critical: sym.critical,
            resolved,
        });
    }
    if tty {
        manifest::render_live(total, total, "done");
        manifest::clear_live();
    } else {
        manifest::emit_machine_progress(total, total, "done");
    }
    out
}

/// Run the manifest preflight, print the checklist, and ABORT if any critical
/// engine symbol is missing — so a layout change in a new Fraymakers build fails
/// loudly here, BEFORE any opcode is mutated, instead of silently corrupting the
/// patched binary. Called at the top of `connect_edit` and by the `doctor` mode.
/// Custom content that will take the ENGINE down, not just itself. The engine reads every mod in
/// `custom/` while it preloads a match, so one folder that announces itself with a `meta.json` and
/// then has no `.fra` beside it is a resource with nothing in it: the preload walks into it and the
/// whole boot dies, on every stage and every character, including ones with no connection to it.
/// Cheap to check and miserable to diagnose from the crash, which names only the engine's own
/// resource code.
pub(crate) fn check_installed_content() {
    // a real name, then step back up: joining an empty one leaves a trailing separator, and
    // `parent()` on that walks past custom/ entirely
    let Some(custom) = crate::platform::fraymakers_custom_dir("_peptide_probe")
        .and_then(|p| p.parent().map(|q| q.to_path_buf())) else { return };
    let Ok(rd) = std::fs::read_dir(&custom) else { return };
    let mut bad = Vec::new();
    for e in rd.flatten() {
        let d = e.path();
        if !d.is_dir() { continue; }
        let Some(name) = d.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if !d.join("meta.json").exists() { continue; }
        // the build lands either inside the folder or as its sibling, and either is fine
        let inside = std::fs::read_dir(&d).map(|r| r.flatten()
            .any(|f| f.path().extension().is_some_and(|x| x == "fra"))).unwrap_or(false);
        if inside || custom.join(format!("{name}.fra")).exists() { continue; }
        bad.push(name);
    }
    if bad.is_empty() {
        eprintln!("doctor: installed custom content looks loadable");
        return;
    }
    eprintln!("doctor: {} custom mod(s) declare themselves with no build to load, which crashes \
        EVERY match this engine starts (the crash names the engine's resource code, not the mod):",
        bad.len());
    for b in &bad { eprintln!("    {}  ({})", b, custom.join(b).display()); }
    eprintln!("  move them out of custom/ (or publish a .fra into them) and the engine boots again");
}

pub(crate) fn run_preflight(code: &Bytecode) -> anyhow::Result<()> {
    let statuses = doctor(code);
    manifest::render_report(
        &statuses,
        &format!("Peptide preflight — Fraymakers bytecode v{}", code.version),
    );
    let (ok, miss_crit, warn) = manifest::summarize(&statuses);
    if !manifest::is_tty() {
        manifest::emit_machine_result(ok, miss_crit, warn);
    }
    if miss_crit > 0 {
        anyhow::bail!(
            "preflight: {miss_crit} critical engine symbol(s) missing — this Fraymakers \
             build is not compatible with the current patcher (see the checklist above \
             and DEVELOPMENT.md 'Surviving Fraymakers updates')"
        );
    }
    Ok(())
}

/// Insert `ops` at the front of function `fidx`, keeping debug_info length in
/// sync and clearing the (now stale) assigns table. Front insertion is safe for
/// HL's relative jumps (source and target shift together).
pub(crate) fn insert_ops_front(f: &mut hlbc::types::Function, ops: Vec<Opcode>) {
    let n = ops.len();
    for (i, op) in ops.into_iter().enumerate() {
        f.ops.insert(i, op);
    }
    if let Some(dbg) = f.debug_info.as_mut() {
        let first = dbg.first().copied().unwrap_or((0, 0));
        for _ in 0..n {
            dbg.insert(0, first);
        }
    }
    // IMPORTANT: the `assigns` (debug var-name -> op-index) table must stay
    // `Some` — HL always reads its count when debug info is present, so setting
    // it to None desyncs the stream ("Negative index" on load). Just shift the
    // op-indices to account for the prepended ops.
    if let Some(assigns) = f.assigns.as_mut() {
        for (_name, pos) in assigns.iter_mut() {
            *pos += n;
        }
    }
}

/// Append registers of the given type indices; returns the index of the first.

/// A field's index together with the TYPE it holds, so a register can be allocated for it.
///
/// HL registers are typed. Reading a field into an arbitrary spare register does not fail -- it
/// yields whatever that register was declared to hold, so the value identifies as the wrong class
/// and dies on first touch, which reads like a dispatch or engine problem rather than a register
/// mistake. That cost four separate debugging passes in one sitting.
///
/// Field resolution and register allocation cannot happen in one call here: taking the function to
/// add a register borrows the bytecode mutably. So this returns the field's type index, and the
/// allocation site uses it instead of picking a register and hoping.
pub(crate) fn field_and_type(code: &Bytecode, type_name: &str, field: &str) -> anyhow::Result<(usize, usize)> {
    let ti = require_type(code, type_name)?;
    let idx = find_field(code, ti, field)
        .ok_or_else(|| anyhow::anyhow!("field not found: {type_name}.{field}"))?;
    let ft = code.types[ti].get_type_obj()
        .and_then(|o| o.fields.get(idx))
        .map(|fl| fl.t.0)
        .ok_or_else(|| anyhow::anyhow!("field type missing: {type_name}.{field}"))?;
    Ok((idx, ft))
}

/// One hop of a guarded field walk: which field to read, and the typed register to read it into.
pub(crate) struct Hop {
    pub(crate) field: usize,
    pub(crate) reg: Reg,
}

/// Emit `out = <root>.f1.f2…` as a Dynamic, or null if ANY hop is null, and patch every guard to
/// land on the same join point.
///
/// This walk appears more than twenty times in the injector, and each copy hand-computes its own
/// jump offsets. One wrong offset is a wrong branch target in live engine code, which is the worst
/// failure mode in this file, so the arithmetic lives here once.
pub(crate) fn emit_guarded_chain(
    ops: &mut Vec<Opcode>,
    root: Reg,
    out_dyn: Reg,
    hops: &[Hop],
) {
    ops.push(Opcode::Null { dst: out_dyn });
    let mut guards: Vec<usize> = Vec::with_capacity(hops.len() + 1);
    guards.push(ops.len());
    ops.push(Opcode::JNull { reg: root, offset: 0 });
    let mut obj = root;
    for (i, hop) in hops.iter().enumerate() {
        ops.push(Opcode::Field { dst: hop.reg, obj, field: hlbc::types::RefField(hop.field) });
        // the LAST hop's null-check doubles as the guard on the value itself
        guards.push(ops.len());
        ops.push(Opcode::JNull { reg: hop.reg, offset: 0 });
        obj = hop.reg;
        let _ = i;
    }
    ops.push(Opcode::ToDyn { dst: out_dyn, src: obj });
    let join = ops.len();
    for g in guards {
        if let Opcode::JNull { offset, .. } = &mut ops[g] { *offset = join as i32 - g as i32 - 1; }
    }
}

pub(crate) fn add_regs(f: &mut hlbc::types::Function, types: &[usize]) -> u32 {
    let base = f.regs.len() as u32;
    for &t in types {
        f.regs.push(hlbc::types::RefType(t));
    }
    base
}

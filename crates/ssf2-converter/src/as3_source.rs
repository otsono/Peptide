//! a package's classes written out as ActionScript, each the way its own file would read: its
//! package and imports, what it extends and implements, its fields with their types and values,
//! and every method with its signature and its code as the decompiler reads it. what an imported
//! mod shows of its own code.

use crate::abc_codec::{self as codec, Abc, Multiname, Trait, TraitKindData};
use crate::abc_codec::{NS_INTERNAL, NS_PACKAGE, NS_PRIVATE, NS_PROTECTED, NS_STATIC_PROTECTED};
use crate::abc_parser::AbcFile;
use crate::decompiler::{self as dec, Expr, Stmt};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

/// what stands in a class's source where the package's code did not read
pub const UNREAD: [&str; 3] = ["/* ? */", "/* method */", "/* class */"];

/// one class of a package as source
pub struct ClassSource {
    /// its full name (`pkg.Name`)
    pub name: String,
    pub text: String,
}

/// every class a code block defines, as source
pub fn classes(block: &[u8]) -> anyhow::Result<Vec<ClassSource>> {
    let full = codec::parse(block)?;
    let mut abc = crate::abc_parser::parse(block)?;
    // (code names a member as it is written where the class declares it)
    let odd: HashMap<String, String> = full.instances.iter().flat_map(|x| &x.traits).chain(full.classes.iter().flat_map(|x| &x.traits))
        .filter_map(|t| full.multiname_local(t.name)).filter_map(|n| { let w = ident(&n).0; (w != n).then_some((n, w)) }).collect();
    for m in &mut abc.multinames { if let Some(w) = odd.get(&*m.name) { m.name = w.as_str().into(); } }
    Ok((0..full.instances.len())
        .map(|i| ClassSource { name: full.multiname_qualified(full.instances[i].name).unwrap_or_default(), text: class(&full, &abc, i) })
        .collect())
}

/// a name as ActionScript can write it: a symbol's name may hold what an identifier can't
/// (`PKMN+Wobbufett_F_0`), and is written with `_` in its place. the second value is a note
/// saying what the package calls it, where that differs.
fn ident(name: &str) -> (String, String) {
    let mut out: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '$' { c } else { '_' }).collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) { out.insert(0, '_'); }
    let note = if out == name { String::new() } else { format!(" // \"{name}\" in the package") };
    (out, note)
}

fn string(abc: &Abc, i: u32) -> String {
    if i == 0 { return String::new(); }
    abc.strings.get(i as usize - 1).cloned().unwrap_or_default()
}

/// a name as the source writes it where a type goes: `*` for none, `Vector.<T>` for a vector
fn type_name(abc: &Abc, i: u32) -> String {
    if i == 0 { return "*".into(); }
    match abc.multinames.get(i as usize - 1) {
        Some(Multiname::TypeName { name, params }) => {
            let ps: Vec<String> = params.iter().map(|p| type_name(abc, *p)).collect();
            format!("{}.<{}>", type_name(abc, *name), ps.join(", "))
        }
        _ => abc.multiname_local(i).unwrap_or_else(|| "*".into()),
    }
}

/// the package a name lives in, when it is a public name of one
fn package_of(abc: &Abc, i: u32) -> Option<(String, String)> {
    let Some(Multiname::QName { ns, name } | Multiname::QNameA { ns, name }) = abc.multinames.get(i.checked_sub(1)? as usize) else { return None };
    let ns = abc.namespaces.get(ns.checked_sub(1)? as usize)?;
    if ns.kind != NS_PACKAGE { return None; }
    let pkg = string(abc, ns.name);
    (!pkg.is_empty()).then(|| (pkg, string(abc, *name)))
}

/// what a member's name says about who may reach it
fn access(abc: &Abc, name: u32) -> &'static str {
    let kind = match abc.multinames.get(name.wrapping_sub(1) as usize) {
        Some(Multiname::QName { ns, .. } | Multiname::QNameA { ns, .. }) => abc.namespaces.get(ns.wrapping_sub(1) as usize).map(|n| n.kind),
        _ => None,
    };
    match kind {
        Some(NS_PRIVATE) => "private",
        Some(NS_INTERNAL) => "internal",
        Some(NS_PROTECTED) | Some(NS_STATIC_PROTECTED) => "protected",
        _ => "public",
    }
}

/// a stated value, as a literal
fn value(abc: &Abc, kind: u8, i: u32) -> Option<String> {
    let at = (i as usize).checked_sub(1);
    Some(match kind {
        0x03 => abc.ints.get(at?)?.to_string(),
        0x04 => abc.uints.get(at?)?.to_string(),
        0x06 => {
            let v = *abc.doubles.get(at?)?;
            if v.is_nan() { "NaN".into() }
            else if v.is_infinite() { if v > 0.0 { "Infinity".into() } else { "-Infinity".into() } }
            else if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) }
            else { format!("{v}") }
        }
        0x01 => format!("\"{}\"", string(abc, i).replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r")),
        0x0B => "true".into(),
        0x0A => "false".into(),
        0x0C => "null".into(),
        0x00 => return None,
        _ => return None,
    })
}

/// what a method's parameters are called: after their type where it is a class (`event:Event`),
/// `argN` where the type says little (`int`, untyped)
fn param_names(abc: &Abc, m: &codec::MethodInfo) -> Vec<String> {
    const PLAIN: &[&str] = &["*", "int", "uint", "Number", "String", "Boolean", "Object", "Function", "Class", "Array"];
    let mut names: Vec<String> = Vec::new();
    for (i, t) in m.param_types.iter().enumerate() {
        let ty = type_name(abc, *t);
        let mut name = if PLAIN.contains(&ty.as_str()) || !ty.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            format!("arg{i}")
        } else {
            let mut c = ty.chars();
            c.next().map(|f| f.to_ascii_lowercase().to_string() + c.as_str()).unwrap_or_default()
        };
        if dec::as3_word(&name) || names.contains(&name) { name = format!("arg{i}"); }
        names.push(name);
    }
    names
}

fn signature(abc: &Abc, m: &codec::MethodInfo, names: &[String]) -> String {
    let first_optional = m.param_types.len().saturating_sub(m.options.len());
    let mut ps: Vec<String> = m.param_types.iter().zip(names).enumerate().map(|(i, (t, n))| {
        let mut p = format!("{n}:{}", type_name(abc, *t));
        if i >= first_optional {
            let (v, k) = m.options[i - first_optional];
            p += &format!(" = {}", value(abc, k, v).unwrap_or_else(|| if k == 0 { "undefined".into() } else { "null".into() }));
        }
        p
    }).collect();
    if m.flags & 0x04 != 0 { ps.push("...rest".into()); }
    ps.join(", ")
}

fn class(full: &Abc, abc: &AbcFile, i: usize) -> String {
    let inst = &full.instances[i];
    let statics = &full.classes[i];
    let dotted = full.multiname_qualified(inst.name).unwrap_or_default();
    let (pkg, name) = match dotted.rsplit_once('.') { Some((p, n)) => (p.to_string(), n.to_string()), None => (String::new(), dotted.clone()) };
    let (class_ident, class_note) = ident(&name);
    let interface = inst.flags & 0x04 != 0;
    let body_of = |m: u32| abc.method_bodies.iter().find(|b| b.method_idx == m);

    // what it imports: every public name of another package it states or its code reaches
    let mut used: Vec<u32> = vec![inst.super_name];
    used.extend(&inst.interfaces);
    let mut methods = vec![inst.iinit, statics.cinit];
    for t in inst.traits.iter().chain(&statics.traits) {
        match &t.data {
            TraitKindData::Slot { type_name, .. } | TraitKindData::Const { type_name, .. } => used.push(*type_name),
            TraitKindData::Method { method, .. } | TraitKindData::Getter { method, .. } | TraitKindData::Setter { method, .. } => methods.push(*method),
            _ => {}
        }
    }
    for m in &methods {
        if let Some(info) = full.methods.get(*m as usize) {
            used.extend(&info.param_types);
            used.push(info.return_type);
        }
        if let Some(b) = body_of(*m) { used.extend(crate::disasm::names_used(&b.bytecode)); }
    }
    let mut imports = BTreeSet::new();
    let add = |i: u32, imports: &mut BTreeSet<String>| {
        // (the language's own vector is never imported by name)
        if let Some((p, n)) = package_of(full, i) { if p != pkg && p != "__AS3__.vec" { imports.insert(format!("{p}.{n}")); } }
    };
    for u in used {
        match full.multinames.get(u.wrapping_sub(1) as usize) {
            Some(Multiname::TypeName { name, params }) => { add(*name, &mut imports); for p in params { add(*p, &mut imports); } }
            _ => add(u, &mut imports),
        }
    }

    let mut out = String::new();
    let pkg_written: Vec<String> = pkg.split('.').map(|p| ident(p).0).collect();
    let _ = writeln!(out, "package{} {{", if pkg.is_empty() { String::new() } else { format!(" {}", pkg_written.join(".")) });
    for imp in &imports { let _ = writeln!(out, "\timport {imp};"); }
    if !imports.is_empty() { out.push('\n'); }
    let mut head = String::from("\tpublic ");
    if inst.flags & 0x01 == 0 && !interface { head += "dynamic "; }
    if inst.flags & 0x02 != 0 && !interface { head += "final "; }
    head += if interface { "interface " } else { "class " };
    head += &class_ident;
    let supers: Vec<String> = inst.interfaces.iter().map(|i| type_name(full, *i)).collect();
    if !interface && inst.super_name != 0 && type_name(full, inst.super_name) != "Object" {
        head += &format!(" extends {}", type_name(full, inst.super_name));
    }
    if !supers.is_empty() { head += &format!(" {} {}", if interface { "extends" } else { "implements" }, supers.join(", ")); }
    let _ = writeln!(out, "{head} {{{class_note}");

    // the values its fields start with are written into its constructor (and its static ones
    // into its static setup) ahead of anything else: they go back onto the fields they set
    let slots = |traits: &[Trait]| -> Vec<String> { traits.iter()
        .filter(|t| matches!(t.data, TraitKindData::Slot { .. } | TraitKindData::Const { .. }))
        .filter_map(|t| full.multiname_local(t.name)).map(|n| ident(&n).0).collect() };
    let ctor = full.methods.get(inst.iinit as usize);
    let ctor_names = ctor.map(|m| param_names(full, m)).unwrap_or_default();
    let mut ctor_code = body_of(inst.iinit).map(|b| dec::statements(b, abc, &name, &ctor_names)).unwrap_or_default();
    let mut inits = take_inits(&mut ctor_code, &slots(&inst.traits), &ctor_names);
    // (a constructor that only calls its parent's with nothing is what one left out does)
    if let [Stmt::Expr(Expr::Call(o, m, a))] = ctor_code.as_slice() {
        if m.is_empty() && a.is_empty() && matches!(&**o, Expr::GetLex(s) if s == "super") { ctor_code.clear(); }
    }
    let mut setup = body_of(statics.cinit).map(|b| dec::statements(b, abc, &name, &[])).unwrap_or_default();
    let mut static_inits = dec::in_static(&name, || take_inits(&mut setup, &slots(&statics.traits), &[]));

    // what its code may name without `this.`: its members and its parents' in this block (a
    // parent from elsewhere has members this block can't list)
    let mut members = std::collections::HashSet::new();
    let mut at = Some(i);
    let mut steps = 0;
    while let Some(c) = at {
        for t in full.instances[c].traits.iter().chain(&full.classes[c].traits) {
            if let Some(n) = full.multiname_local(t.name) { members.insert(ident(&n).0); }
        }
        let parent = full.multiname_qualified(full.instances[c].super_name);
        at = parent.and_then(|p| full.instances.iter().position(|x| full.multiname_qualified(x.name).as_deref() == Some(p.as_str())));
        steps += 1;
        if steps > 64 { break; }
    }

    let mut blocks: Vec<String> = Vec::new();
    // fields
    let mut fields = String::new();
    for (is_static, t) in statics.traits.iter().map(|t| (true, t)).chain(inst.traits.iter().map(|t| (false, t))) {
        let (word, ty, vi, vk) = match &t.data {
            TraitKindData::Slot { type_name, vindex, vkind, .. } => ("var", *type_name, *vindex, *vkind),
            TraitKindData::Const { type_name, vindex, vkind, .. } => ("const", *type_name, *vindex, *vkind),
            _ => continue,
        };
        let field = full.multiname_local(t.name).unwrap_or_default();
        let (field_ident, note) = ident(&field);
        let set = if is_static { static_inits.remove(&field_ident) } else { inits.remove(&field_ident) };
        let shown = set.or_else(|| if vi == 0 { None } else { value(full, vk, vi) });
        let _ = writeln!(fields, "\t\t{} {}{word} {field_ident}:{}{};{note}", access(full, t.name), if is_static { "static " } else { "" },
            type_name(full, ty), shown.map(|v| format!(" = {v}")).unwrap_or_default());
    }
    if !fields.is_empty() { blocks.push(fields); }

    // the constructor
    if let Some(m) = ctor.filter(|m| !interface && !(m.param_types.is_empty() && ctor_code.is_empty())) {
        let code = dec::with_members(members.clone(), || dec::render_body(&ctor_code, &ctor_names, 3));
        blocks.push(format!("\t\tpublic function {class_ident}({}) {{\n{code}\t\t}}\n", signature(full, m, &ctor_names)));
    }
    // methods
    for (is_static, t) in statics.traits.iter().map(|t| (true, t)).chain(inst.traits.iter().map(|t| (false, t))) {
        if let Some(b) = dec::with_members(members.clone(), || method(full, abc, t, is_static, interface)) { blocks.push(b); }
    }
    // what the class does once, when it is first used
    if !setup.is_empty() {
        blocks.push(dec::in_static(&name, || dec::render_body(&setup, &[], 2)));
    }
    out += &blocks.join("\n");
    out += "\t}\n}\n";
    out
}

/// the leading writes of a value to one of `fields` that reads no register, taken out of `code`
/// as each field's starting value
fn take_inits(code: &mut Vec<Stmt>, fields: &[String], params: &[String]) -> HashMap<String, String> {
    let mut inits = HashMap::new();
    while let Some(Stmt::SetProp(Expr::This, f, v)) = code.first() {
        if !fields.contains(f) || inits.contains_key(f) || dec::reads_register(v, params) { break; }
        inits.insert(f.clone(), dec::render_value(v));
        code.remove(0);
    }
    inits
}

fn method(full: &Abc, abc: &AbcFile, t: &Trait, is_static: bool, interface: bool) -> Option<String> {
    let (m, accessor) = match &t.data {
        TraitKindData::Method { method, .. } => (*method, ""),
        TraitKindData::Getter { method, .. } => (*method, "get "),
        TraitKindData::Setter { method, .. } => (*method, "set "),
        _ => return None,
    };
    let info = full.methods.get(m as usize)?;
    let member = full.multiname_local(t.name).unwrap_or_default();
    let names = param_names(full, info);
    let attrs = t.kind_byte >> 4;
    let mut head = String::from("\t\t");
    if attrs & 0x02 != 0 { head += "override "; }
    if !interface { head += access(full, t.name); head += " "; }
    if attrs & 0x01 != 0 { head += "final "; }
    if is_static { head += "static "; }
    let ret = if info.return_type == 0 { "*".to_string() } else { type_name(full, info.return_type) };
    let (member_ident, note) = ident(&member);
    head += &format!("function {accessor}{member_ident}({}):{ret}", signature(full, info, &names));
    let Some(body) = abc.method_bodies.iter().find(|b| b.method_idx == m) else {
        return Some(if interface { format!("{head};{note}\n") } else { format!("{}native {};{note}\n", &head[..2], &head[2..]) });
    };
    // (what is left of the arguments has a register of its own, behind the named ones)
    let given: Vec<String> = names.iter().cloned().chain((info.flags & 0x04 != 0).then(|| "rest".into())).chain((info.flags & 0x05 == 0x01).then(|| "arguments".into())).collect();
    let code = dec::render_body(&dec::statements(body, abc, &member, &given), &given, 3);
    Some(format!("{head} {{{note}\n{code}\t\t}}\n"))
}

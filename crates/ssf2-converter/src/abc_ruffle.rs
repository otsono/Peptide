//! Reading ABC with Ruffle's parser (`swf::avm2::read`), into the shape this crate speaks.
//!
//! This module does the mapping and nothing else: every extractor and the decompiler use
//! `abc_parser`'s types.
//!
//! ## The indexing, which is the whole risk
//!
//! ABC pools are 1-based: index 0 is a reserved "none" that the file does not store. Ruffle keeps
//! only what the file has, so ABC index `i` is `pool[i - 1]`. The rest of the crate indexes with
//! the file's own numbers, so EVERY pool here gets a filler at 0: `pool[i]` is ABC index `i`. A
//! pool without its filler shifts every lookup by one and renames every symbol in the file
//! without failing anything; `tests/suite/abc_reader.rs` pins each of them.

use crate::abc_parser::{AbcFile, Class, Method, MethodBody, Multiname, Script, Trait};
use anyhow::{anyhow, Result};
use std::sync::Arc;
use swf::avm2::types as rt;

/// ABC trait kinds, as the format numbers them. Ruffle gives us an enum; the rest of this crate
/// reads the raw nibble, so it is put back.
mod trait_kind {
    pub const SLOT: u8 = 0;
    pub const METHOD: u8 = 1;
    pub const GETTER: u8 = 2;
    pub const SETTER: u8 = 3;
    pub const CLASS: u8 = 4;
    pub const FUNCTION: u8 = 5;
    pub const CONST: u8 = 6;
}

/// What a pool holds at the file's own 1-based index: nothing at 0, nor past its end.
fn at<T>(pool: &[T], idx: u32) -> Option<&T> { pool.get((idx as usize).checked_sub(1)?) }

/// The string a pool index names.
fn string_at(pool: &[Vec<u8>], idx: u32) -> Arc<str> {
    at(pool, idx)
        .map(|b| Arc::from(String::from_utf8_lossy(b).into_owned().as_str()))
        .unwrap_or_else(|| Arc::from(""))
}

/// Which string a namespace is over.
fn namespace_name(pool: &rt::ConstantPool, ns: &rt::Namespace) -> Arc<str> {
    let idx = match ns {
        rt::Namespace::Namespace(i) | rt::Namespace::Package(i) | rt::Namespace::PackageInternal(i)
        | rt::Namespace::Protected(i) | rt::Namespace::Explicit(i)
        | rt::Namespace::StaticProtected(i) | rt::Namespace::Private(i) => i.0,
    };
    string_at(&pool.strings, idx)
}

/// The `(kind, name_idx, ns_idx)` triple `abc_parser` records for a multiname.
///
/// The kind numbers are the format's own. Only the name and namespace are carried: that is what
/// the crate resolves against, and a runtime-qualified name has neither until it runs. A type with
/// parameters goes by its base's name (`Vector.<int>` is `Vector`).
fn multiname_parts(pool: &rt::ConstantPool, mn: &rt::Multiname) -> (u8, u32, u32) {
    match mn {
        rt::Multiname::QName { namespace, name } => (0x07, name.0, namespace.0),
        rt::Multiname::QNameA { namespace, name } => (0x0D, name.0, namespace.0),
        rt::Multiname::RTQName { name } => (0x0F, name.0, 0),
        rt::Multiname::RTQNameA { name } => (0x10, name.0, 0),
        rt::Multiname::RTQNameL => (0x11, 0, 0),
        rt::Multiname::RTQNameLA => (0x12, 0, 0),
        rt::Multiname::Multiname { namespace_set: _, name } => (0x09, name.0, 0),
        rt::Multiname::MultinameA { namespace_set: _, name } => (0x0E, name.0, 0),
        rt::Multiname::MultinameL { namespace_set: _ } => (0x1B, 0, 0),
        rt::Multiname::MultinameLA { namespace_set: _ } => (0x1C, 0, 0),
        rt::Multiname::TypeName { base_type, .. } => {
            let base = at(&pool.multinames, base_type.0).filter(|b| !matches!(b, rt::Multiname::TypeName { .. }));
            (0x1D, base.map_or(0, |b| multiname_parts(pool, b).1), 0)
        }
    }
}

/// A numeric default, resolved against whichever pool the value kind names. The reserved index 0
/// is 0 for whole numbers and not-a-number for the rest, as the format has it.
fn default_value(pool: &rt::ConstantPool, v: &rt::DefaultValue) -> Option<f64> {
    match v {
        rt::DefaultValue::Int(rt::Index(0, _)) | rt::DefaultValue::Uint(rt::Index(0, _)) => Some(0.0),
        rt::DefaultValue::Double(rt::Index(0, _)) => Some(f64::NAN),
        rt::DefaultValue::Int(i) => at(&pool.ints, i.0).map(|v| *v as f64),
        rt::DefaultValue::Uint(i) => at(&pool.uints, i.0).map(|v| *v as f64),
        rt::DefaultValue::Double(i) => at(&pool.doubles, i.0).copied(),
        rt::DefaultValue::True => Some(1.0),
        rt::DefaultValue::False | rt::DefaultValue::Null | rt::DefaultValue::Undefined => Some(0.0),
        _ => None,
    }
}

/// The value as the literal the port writes, every kind the source declares a default in.
fn default_literal(pool: &rt::ConstantPool, v: &rt::DefaultValue) -> Option<String> {
    match v {
        rt::DefaultValue::Int(_) | rt::DefaultValue::Uint(_) => default_value(pool, v).map(|v| format!("{v}")),
        rt::DefaultValue::Double(_) => default_value(pool, v)
            .map(|v| if v.is_nan() { "Math.NaN".into() }
                else if v.is_infinite() { if v > 0.0 { "Math.POSITIVE_INFINITY" } else { "Math.NEGATIVE_INFINITY" }.into() }
                else if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }),
        rt::DefaultValue::String(i) => Some(format!("\"{}\"", string_at(&pool.strings, i.0).replace('\\', "\\\\").replace('"', "\\\""))),
        rt::DefaultValue::True => Some("true".to_string()),
        rt::DefaultValue::False => Some("false".to_string()),
        // a null default changes nothing on the way in
        _ => None,
    }
}

/// The value when it is a STRING -- a constant is as often a name as a number.
fn default_string(pool: &rt::ConstantPool, v: &rt::DefaultValue) -> Option<String> {
    match v {
        rt::DefaultValue::String(i) => Some(string_at(&pool.strings, i.0).to_string()),
        _ => None,
    }
}

fn convert_trait(pool: &rt::ConstantPool, t: &rt::Trait) -> Trait {
    let (_, name_idx, _) = multiname_parts(pool, at(&pool.multinames, t.name.0).unwrap_or(&rt::Multiname::RTQNameL));
    let name = string_at(&pool.strings, name_idx).to_string();
    let default_str = match &t.kind {
        rt::TraitKind::Slot { value, .. } | rt::TraitKind::Const { value, .. } =>
            value.as_ref().and_then(|v| default_string(pool, v)),
        _ => None,
    };
    // a field's `true`/`false`/`null` is that literal, not a number (a parameter's numeric
    // default is another question, answered by `default_value`)
    let default_lit = match &t.kind {
        rt::TraitKind::Slot { value, .. } | rt::TraitKind::Const { value, .. } => match value {
            Some(rt::DefaultValue::True) => Some("true".to_string()),
            Some(rt::DefaultValue::False) => Some("false".to_string()),
            Some(rt::DefaultValue::Null) | Some(rt::DefaultValue::Undefined) => Some("null".to_string()),
            _ => None,
        },
        _ => None,
    };
    let field_value = |v: &rt::DefaultValue| match v {
        rt::DefaultValue::True | rt::DefaultValue::False | rt::DefaultValue::Null | rt::DefaultValue::Undefined => None,
        v => default_value(pool, v),
    };
    let (kind, method_idx, slot_idx, default) = match &t.kind {
        rt::TraitKind::Slot { slot_id, value, .. } =>
            (trait_kind::SLOT, 0, *slot_id, value.as_ref().and_then(field_value)),
        rt::TraitKind::Const { slot_id, value, .. } =>
            (trait_kind::CONST, 0, *slot_id, value.as_ref().and_then(field_value)),
        rt::TraitKind::Method { disp_id: _, method } =>
            (trait_kind::METHOD, method.0, 0, None),
        rt::TraitKind::Getter { disp_id: _, method } =>
            (trait_kind::GETTER, method.0, 0, None),
        rt::TraitKind::Setter { disp_id: _, method } =>
            (trait_kind::SETTER, method.0, 0, None),
        rt::TraitKind::Class { slot_id, class } =>
            (trait_kind::CLASS, class.0, *slot_id, None),
        rt::TraitKind::Function { slot_id, function } =>
            (trait_kind::FUNCTION, function.0, *slot_id, None),
    };
    // the slot's declared type, by the name its multiname carries (0 = untyped)
    let type_name = match &t.kind {
        rt::TraitKind::Slot { type_name, .. } | rt::TraitKind::Const { type_name, .. } =>
            at(&pool.multinames, type_name.0).map(|m| string_at(&pool.strings, multiname_parts(pool, m).1).to_string()),
        _ => None,
    };
    Trait { name, kind, method_idx, slot_idx, default, default_str, default_lit, type_name }
}

/// Read an ABC file with Ruffle's parser and present it as this crate's [`AbcFile`].
pub fn parse(data: &[u8]) -> Result<AbcFile> {
    let mut reader = swf::avm2::read::Reader::new(data);
    let abc = reader.read().map_err(|e| anyhow!("ruffle abc read: {e}"))?;
    let pool = &abc.constant_pool;

    // every pool with the reserved slot 0 put back (see the module note)
    let strings: Vec<Arc<str>> = std::iter::once(Arc::from(""))
        .chain(pool.strings.iter().map(|b| Arc::from(String::from_utf8_lossy(b).into_owned().as_str())))
        .collect();

    let multinames: Vec<Multiname> = std::iter::once(Multiname {
            kind: 0, name_idx: 0, ns_idx: 0, name: Arc::from("") })
        .chain(pool.multinames.iter().map(|mn| {
            let (kind, name_idx, ns_idx) = multiname_parts(pool, mn);
            Multiname { kind, name_idx, ns_idx, name: string_at(&pool.strings, name_idx) }
        }))
        .collect();

    let methods: Vec<Method> = abc.methods.iter().map(|m| Method {
        name_idx: m.name.0,
        name: string_at(&pool.strings, m.name.0),
        param_count: m.params.len() as u32,
        return_type_idx: m.return_type.0,
        optionals: m.params.iter()
            .map(|p| p.default_value.as_ref().and_then(|v| default_value(pool, v)))
            .collect(),
        optional_defaults: m.params.iter()
            .map(|p| p.default_value.as_ref().and_then(|v| default_literal(pool, v)))
            .collect(),
    }).collect();

    // A class is its INSTANCE side (name, supertype, instance traits) plus its static side. The
    // two arrive as separate tables in the same order.
    let classes: Vec<Class> = abc.instances.iter().enumerate().map(|(i, inst)| {
        let qualified = |idx: u32| -> String {
            let Some(mn) = at(&pool.multinames, idx) else { return String::new() };
            let (_, name_idx, ns_idx) = multiname_parts(pool, mn);
            let name = string_at(&pool.strings, name_idx).to_string();
            let ns = at(&pool.namespaces, ns_idx)
                .map(|n| namespace_name(pool, n).to_string()).unwrap_or_default();
            // The crate keeps a timeline class's package qualified (`sandbag_fla.AirDodge_78`)
            // and everything else local. The test is on the JOINED name, not the namespace: the
            // namespace is `sandbag_fla`, which does not contain "_fla." until the dot that joins
            // it to the class is there.
            let joined = format!("{ns}.{name}");
            if joined != name && joined.contains("_fla.") { joined } else { name }
        };
        Class {
            name: qualified(inst.name.0),
            super_name: at(&pool.multinames, inst.super_name.0)
                .map(|m| string_at(&pool.strings, multiname_parts(pool, m).1).to_string()).unwrap_or_default(),
            instance_methods: inst.traits.iter().map(|t| convert_trait(pool, t)).collect(),
            class_methods: abc.classes.get(i)
                .map(|c| c.traits.iter().map(|t| convert_trait(pool, t)).collect())
                .unwrap_or_default(),
            constructor_idx: inst.init_method.0,
            class_init_idx: abc.classes.get(i).map(|c| c.init_method.0).unwrap_or(0),
        }
    }).collect();

    let scripts: Vec<Script> = abc.scripts.iter().map(|s| Script {
        init_method_idx: s.init_method.0,
        traits: s.traits.iter().map(|t| convert_trait(pool, t)).collect(),
    }).collect();

    let method_bodies: Vec<MethodBody> = abc.method_bodies.iter().map(|b| MethodBody {
        method_idx: b.method.0,
        max_stack: b.max_stack,
        local_count: b.num_locals,
        bytecode: b.code.clone(),
        activation_traits: b.traits.iter().map(|t| convert_trait(pool, t)).collect(),
        exceptions: b.exceptions.iter().map(|e| crate::abc_parser::Caught { from: e.from_offset as usize, to: e.to_offset as usize, target: e.target_offset as usize, ty: e.type_name.0, name: e.variable_name.0 }).collect(),
    }).collect();

    Ok(AbcFile {
        strings,
        ints: std::iter::once(0i32).chain(pool.ints.iter().copied()).collect(),
        uints: std::iter::once(0u32).chain(pool.uints.iter().copied()).collect(),
        doubles: std::iter::once(f64::NAN).chain(pool.doubles.iter().copied()).collect(),
        multinames,
        methods,
        classes,
        scripts,
        method_bodies,
    })
}

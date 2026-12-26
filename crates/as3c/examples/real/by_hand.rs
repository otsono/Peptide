//! a second reader of a package's code, written from the format and nothing shared with the shipped one but the
//! shape it fills. two readers wrong in the same way are unlikely, and an index off by one renames every symbol
//! in a file without failing anything else

use anyhow::{anyhow, bail, Result};
use ssf2_converter::abc_parser::{AbcFile, Caught, Class, Method, MethodBody, Multiname, Script, Trait};
use std::sync::Arc;

struct Reader<'a> { data: &'a [u8], pos: usize }

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let got = self.data.get(self.pos..self.pos + n).ok_or_else(|| anyhow!("{n} bytes at {} are past the end", self.pos))?;
        self.pos += n;
        Ok(got)
    }
    fn u8(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }
    fn f64(&mut self) -> Result<f64> { Ok(f64::from_le_bytes(self.take(8)?.try_into()?)) }
    /// seven bits a byte, low ones first
    fn u30(&mut self) -> Result<u32> {
        let mut out = 0u32;
        for shift in (0..35).step_by(7) {
            let b = self.u8()? as u32;
            out |= (b & 0x7f) << shift;
            if b & 0x80 == 0 { break }
        }
        Ok(out)
    }
    fn string(&mut self) -> Result<Arc<str>> {
        let n = self.u30()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into())
    }
    fn many<T>(&mut self, mut one: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> { (0..self.u30()?).map(|_| one(self)).collect() }
    /// a pool: its count is one more than it holds, and 0 is `none`
    fn pool<T>(&mut self, none: T, mut one: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let n = self.u30()?;
        let mut out = vec![none];
        for _ in 1..n { out.push(one(self)?); }
        Ok(out)
    }
}

struct Pools { ints: Vec<i32>, uints: Vec<u32>, doubles: Vec<f64>, strings: Vec<Arc<str>>, multinames: Vec<Multiname> }

fn at<T: Clone + Default>(pool: &[T], i: u32) -> T { pool.get(i as usize).cloned().unwrap_or_default() }

impl Pools {
    fn number(&self, kind: u8, i: u32) -> Option<f64> {
        match kind { 0x03 => self.ints.get(i as usize).map(|v| *v as f64), 0x04 => self.uints.get(i as usize).map(|v| *v as f64), 0x06 => self.doubles.get(i as usize).copied(), _ => None }
    }
    /// a parameter's default: as a number, and as the script writes it
    fn default(&self, kind: u8, i: u32) -> (Option<f64>, Option<String>) {
        match kind {
            0x01 => (None, Some(format!("\"{}\"", at(&self.strings, i).replace('\\', "\\\\").replace('"', "\\\"")))),
            0x0b => (Some(1.0), Some("true".into())),
            0x0a => (Some(0.0), Some("false".into())),
            0x0c | 0x00 => (Some(0.0), None),
            _ => {
                let n = self.number(kind, i);
                (n, n.map(|v| if v.is_nan() { "Math.NaN".into() } else if v.is_infinite() { if v > 0.0 { "Math.POSITIVE_INFINITY" } else { "Math.NEGATIVE_INFINITY" }.into() }
                    else if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }))
            }
        }
    }

    fn traits(&self, r: &mut Reader) -> Result<Vec<Trait>> { r.many(|r| self.one_trait(r)) }

    fn one_trait(&self, r: &mut Reader) -> Result<Trait> {
        let name = self.multinames.get(r.u30()? as usize).map(|m| m.name.to_string()).unwrap_or_default();
        let head = r.u8()?;
        let mut t = Trait { name, kind: head & 0x0f, method_idx: 0, slot_idx: 0, default: None, default_str: None, default_lit: None, type_name: None };
        match t.kind {
            0 | 6 => {
                t.slot_idx = r.u30()?;
                let ty = r.u30()?;
                if ty != 0 { t.type_name = self.multinames.get(ty as usize).map(|m| m.name.to_string()); }
                let i = r.u30()?;
                if i != 0 {
                    let kind = r.u8()?;
                    t.default = self.number(kind, i);
                    if kind == 0x01 { t.default_str = Some(at(&self.strings, i).to_string()); }
                    t.default_lit = match kind { 0x0b => Some("true".into()), 0x0a => Some("false".into()), 0x0c | 0x00 => Some("null".into()), _ => None };
                }
            }
            1..=3 => { r.u30()?; t.method_idx = r.u30()?; }
            4 | 5 => { t.slot_idx = r.u30()?; t.method_idx = r.u30()?; }
            k => bail!("a trait of kind {k}"),
        }
        if head & 0x40 != 0 { r.many(|r| r.u30())?; }
        Ok(t)
    }
}

pub fn parse(data: &[u8]) -> Result<AbcFile> {
    let r = &mut Reader { data, pos: 0 };
    r.take(4)?;
    let ints = r.pool(0, |r| Ok(r.u30()? as i32))?;
    let uints = r.pool(0, |r| r.u30())?;
    let doubles = r.pool(f64::NAN, |r| r.f64())?;
    let strings = r.pool(Arc::from(""), |r| r.string())?;
    let namespaces = r.pool(Arc::from(""), |r| { r.u8()?; Ok(at(&strings, r.u30()?)) })?;
    r.pool(vec![], |r| r.many(|r| r.u30()))?;
    let named = |kind: u8, name_idx: u32, ns_idx: u32| Multiname { kind, name_idx, ns_idx, name: at(&strings, name_idx) };
    let mut multinames = r.pool(named(0, 0, 0), |r| {
        let kind = r.u8()?;
        Ok(match kind {
            0x07 | 0x0d => { let ns = r.u30()?; named(kind, r.u30()?, ns) }
            0x0f | 0x10 => named(kind, r.u30()?, 0),
            0x11 | 0x12 => named(kind, 0, 0),
            0x09 | 0x0e => { let m = named(kind, r.u30()?, 0); r.u30()?; m }
            0x1b | 0x1c => { r.u30()?; named(kind, 0, 0) }
            // (what it is built on, until they are all read)
            0x1d => { let base = r.u30()?; r.many(|r| r.u30())?; Multiname { kind, name_idx: base, ns_idx: 0, name: "".into() } }
            k => bail!("a multiname of kind {k:#x}"),
        })
    })?;
    for i in 0..multinames.len() {
        if multinames[i].kind != 0x1d { continue }
        let base = multinames.get(multinames[i].name_idx as usize).filter(|b| b.kind != 0x1d).map_or(0, |b| b.name_idx);
        multinames[i] = named(0x1d, base, 0);
    }
    let p = Pools { ints, uints, doubles, strings: strings.clone(), multinames };

    let methods = r.many(|r| {
        let param_count = r.u30()?;
        let return_type_idx = r.u30()?;
        for _ in 0..param_count { r.u30()?; }
        let name_idx = r.u30()?;
        let flags = r.u8()?;
        let given = if flags & 0x08 != 0 { r.many(|r| { let i = r.u30()?; Ok(p.default(r.u8()?, i)) })? } else { vec![] };
        if flags & 0x80 != 0 { for _ in 0..param_count { r.u30()?; } }
        // (the last ones are those with a default)
        let without = (param_count as usize).checked_sub(given.len()).ok_or_else(|| anyhow!("more defaults than parameters"))?;
        let (optionals, optional_defaults) = std::iter::repeat_n((None, None), without).chain(given).unzip();
        Ok(Method { name_idx, name: at(&p.strings, name_idx), param_count, return_type_idx, optionals, optional_defaults })
    })?;
    r.many(|r| { r.u30()?; r.many(|r| { r.u30()?; r.u30() }) })?;

    let count = r.u30()?;
    let mut classes = (0..count).map(|_| {
        let (own, above) = (r.u30()?, r.u30()?);
        if r.u8()? & 0x08 != 0 { r.u30()?; }
        r.many(|r| r.u30())?;
        let constructor_idx = r.u30()?;
        let instance_methods = p.traits(r)?;
        let own = p.multinames.get(own as usize).ok_or_else(|| anyhow!("a class with no name"))?;
        // (a timeline's class goes by its package too)
        let whole = format!("{}.{}", at(&namespaces, own.ns_idx), own.name);
        Ok(Class { name: if whole.contains("_fla.") { whole } else { own.name.to_string() }, super_name: p.multinames.get(above as usize).map(|m| m.name.to_string()).unwrap_or_default(),
            instance_methods, class_methods: vec![], constructor_idx, class_init_idx: 0 })
    }).collect::<Result<Vec<_>>>()?;
    for c in &mut classes { c.class_init_idx = r.u30()?; c.class_methods = p.traits(r)?; }
    let scripts = r.many(|r| Ok(Script { init_method_idx: r.u30()?, traits: p.traits(r)? }))?;
    let method_bodies = r.many(|r| {
        let (method_idx, max_stack, local_count) = (r.u30()?, r.u30()?, r.u30()?);
        r.u30()?; r.u30()?;
        let n = r.u30()? as usize;
        let bytecode = r.take(n)?.to_vec();
        let exceptions = r.many(|r| Ok(Caught { from: r.u30()? as usize, to: r.u30()? as usize, target: r.u30()? as usize, ty: r.u30()?, name: r.u30()? }))?;
        Ok(MethodBody { method_idx, max_stack, local_count, bytecode, exceptions, activation_traits: p.traits(r)? })
    })?;
    if r.pos != data.len() { bail!("{} bytes left over", data.len() - r.pos); }
    Ok(AbcFile { strings: p.strings, ints: p.ints, uints: p.uints, doubles: p.doubles, multinames: p.multinames, methods, classes, scripts, method_bodies })
}

//! the constant pool of the block being written: every string, namespace, name and number the
//! code refers to, each kept once.

use crate::abc::{Abc, Multiname, Namespace, NsSet};
use std::collections::HashMap;

pub use crate::abc::{NS_INTERNAL, NS_PACKAGE, NS_PRIVATE, NS_PROTECTED, NS_STATIC_PROTECTED};

#[derive(Default)]
pub struct Pool {
    strings: HashMap<String, u32>,
    namespaces: HashMap<(u8, u32), u32>,
    ns_sets: HashMap<Vec<u32>, u32>,
    qnames: HashMap<(u32, u32), u32>,
    multinames: HashMap<(u32, u32), u32>,
    late: HashMap<u32, u32>,
    ints: HashMap<i32, u32>,
    uints: HashMap<u32, u32>,
    doubles: HashMap<u64, u32>,
}

impl Pool {
    /// a pool that starts from what a block already holds, so code compiled into it refers to the
    /// block's own entries where they are the same. private namespaces are left out: each is its own.
    pub fn of(abc: &Abc) -> Pool {
        let mut p = Pool::default();
        for (i, s) in abc.strings.iter().enumerate() {
            // (a string whose bytes are not text is not one the compiler can ask for)
            if s.as_bytes() == abc.strings_raw[i].as_slice() { p.strings.entry(s.clone()).or_insert(i as u32 + 1); }
        }
        for (i, n) in abc.namespaces.iter().enumerate() {
            if n.kind != NS_PRIVATE { p.namespaces.entry((n.kind, n.name)).or_insert(i as u32 + 1); }
        }
        for (i, s) in abc.ns_sets.iter().enumerate() { p.ns_sets.entry(s.namespaces.clone()).or_insert(i as u32 + 1); }
        for (i, m) in abc.multinames.iter().enumerate() {
            let at = i as u32 + 1;
            match m {
                Multiname::QName { ns, name } => { p.qnames.entry((*ns, *name)).or_insert(at); }
                Multiname::Multiname { name, ns_set } => { p.multinames.entry((*name, *ns_set)).or_insert(at); }
                Multiname::MultinameL { ns_set } => { p.late.entry(*ns_set).or_insert(at); }
                _ => {}
            }
        }
        for (i, v) in abc.ints.iter().enumerate() { p.ints.entry(*v).or_insert(i as u32 + 1); }
        for (i, v) in abc.uints.iter().enumerate() { p.uints.entry(*v).or_insert(i as u32 + 1); }
        for (i, v) in abc.doubles.iter().enumerate() { p.doubles.entry(v.to_bits()).or_insert(i as u32 + 1); }
        p
    }

    pub fn string(&mut self, abc: &mut Abc, s: &str) -> u32 {
        if let Some(i) = self.strings.get(s) { return *i; }
        abc.strings.push(s.to_string());
        abc.strings_raw.push(s.as_bytes().to_vec());
        let i = abc.strings_raw.len() as u32;
        self.strings.insert(s.to_string(), i);
        i
    }

    pub fn namespace(&mut self, abc: &mut Abc, kind: u8, name: &str) -> u32 {
        let n = self.string(abc, name);
        if let Some(i) = self.namespaces.get(&(kind, n)) { return *i; }
        abc.namespaces.push(Namespace { kind, name: n });
        let i = abc.namespaces.len() as u32;
        self.namespaces.insert((kind, n), i);
        i
    }

    /// a private namespace of its own: two with the same name are still different namespaces
    pub fn private_namespace(&mut self, abc: &mut Abc, name: &str) -> u32 {
        let n = self.string(abc, name);
        abc.namespaces.push(Namespace { kind: NS_PRIVATE, name: n });
        abc.namespaces.len() as u32
    }

    pub fn ns_set(&mut self, abc: &mut Abc, set: &[u32]) -> u32 {
        // each namespace once
        let mut unique: Vec<u32> = vec![];
        for n in set { if !unique.contains(n) { unique.push(*n); } }
        let set = &unique[..];
        if let Some(i) = self.ns_sets.get(set) { return *i; }
        abc.ns_sets.push(NsSet { namespaces: set.to_vec() });
        let i = abc.ns_sets.len() as u32;
        self.ns_sets.insert(set.to_vec(), i);
        i
    }

    pub fn qname(&mut self, abc: &mut Abc, ns: u32, name: &str) -> u32 {
        let n = self.string(abc, name);
        if let Some(i) = self.qnames.get(&(ns, n)) { return *i; }
        abc.multinames.push(Multiname::QName { ns, name: n });
        let i = abc.multinames.len() as u32;
        self.qnames.insert((ns, n), i);
        i
    }

    /// a name looked up in every namespace of a set, first match wins
    pub fn multiname(&mut self, abc: &mut Abc, name: &str, ns_set: u32) -> u32 {
        let n = self.string(abc, name);
        if let Some(i) = self.multinames.get(&(n, ns_set)) { return *i; }
        abc.multinames.push(Multiname::Multiname { name: n, ns_set });
        let i = abc.multinames.len() as u32;
        self.multinames.insert((n, ns_set), i);
        i
    }

    /// a name given at run time (`a[key]`), looked up in a set
    pub fn multiname_late(&mut self, abc: &mut Abc, ns_set: u32) -> u32 {
        if let Some(i) = self.late.get(&ns_set) { return *i; }
        abc.multinames.push(Multiname::MultinameL { ns_set });
        let i = abc.multinames.len() as u32;
        self.late.insert(ns_set, i);
        i
    }

    pub fn int(&mut self, abc: &mut Abc, v: i32) -> u32 {
        if let Some(i) = self.ints.get(&v) { return *i; }
        abc.ints.push(v);
        let i = abc.ints.len() as u32;
        self.ints.insert(v, i);
        i
    }

    pub fn uint(&mut self, abc: &mut Abc, v: u32) -> u32 {
        if let Some(i) = self.uints.get(&v) { return *i; }
        abc.uints.push(v);
        let i = abc.uints.len() as u32;
        self.uints.insert(v, i);
        i
    }

    pub fn double(&mut self, abc: &mut Abc, v: f64) -> u32 {
        if let Some(i) = self.doubles.get(&v.to_bits()) { return *i; }
        abc.doubles.push(v);
        let i = abc.doubles.len() as u32;
        self.doubles.insert(v.to_bits(), i);
        i
    }
}

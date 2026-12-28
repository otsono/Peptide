//! source compiled into a block that already has code: a class the block does not have is added as
//! it is; a class it has takes the members the source states in place of its own, and keeps every
//! other member, its constructor (unless the source states one) and its place among the block's
//! classes. the rest of the block is left as it was.

use crate::gen::{self, Merge, Source};
use crate::pool::{NS_PRIVATE, NS_STATIC_PROTECTED};
use anyhow::{anyhow, bail, Result};
use crate::abc::{self, Abc, Multiname, Trait, TraitKindData};

/// what the sources did to the block
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Changed {
    /// `Class.member` the block had, now the source's
    pub replaced: Vec<String>,
    /// `Class.member` the block did not have
    pub added: Vec<String>,
    /// classes the block did not have
    pub classes: Vec<String>,
}

/// `base` with the sources compiled into it. the errors name file, line and column, or the class.
pub fn compile_into(base: Abc, sources: &[Source]) -> Result<(Abc, Changed), Vec<String>> { into_block(base, &[], sources) }

fn into_block(base: Abc, beside: &[String], sources: &[Source]) -> Result<(Abc, Changed), Vec<String>> {
    let had = (base.instances.len(), base.ns_sets.len(), base.multinames.len());
    let cc = gen::compile_into(base, beside, sources)?;
    let (mut abc, merges) = (cc.abc, cc.merges);
    let mut changed = Changed::default();
    for i in had.0..abc.instances.len() {
        changed.classes.push(abc.multiname_qualified(abc.instances[i].name).unwrap_or_default());
    }
    let mut errors = vec![];
    let mut seen = std::collections::HashSet::new();
    for m in &merges { if !seen.insert(m.into) { errors.push(format!("{}: stated in more than one file: put what changes in it in one", m.name)); } }
    if !errors.is_empty() { return Err(errors); }
    for m in merges {
        if let Err(e) = merge(&mut abc, m, had, &mut changed) { errors.push(e.to_string()); }
    }
    if errors.is_empty() { Ok((abc, changed)) } else { Err(errors) }
}

fn ns_of(abc: &Abc, mn: u32) -> Option<u32> {
    match abc.multinames.get(mn.checked_sub(1)? as usize)? {
        Multiname::QName { ns, .. } | Multiname::QNameA { ns, .. } => Some(*ns),
        _ => None,
    }
}

fn kind_of(abc: &Abc, ns: u32) -> Option<u8> { abc.namespaces.get(ns.checked_sub(1)? as usize).map(|n| n.kind) }

/// the namespace of `kind` the class's own members are named in, if it names one by it
fn own_ns(abc: &Abc, traits: &[&Trait], kind: u8) -> Option<u32> {
    traits.iter().filter_map(|t| ns_of(abc, t.name)).find(|n| kind_of(abc, *n) == Some(kind))
}

fn merge(abc: &mut Abc, m: Merge, had: (usize, usize, usize), changed: &mut Changed) -> Result<()> {
    let name = m.name.clone();
    if m.field_code && !m.constructor { bail!("{name}: a field that starts with a computed value needs the constructor in this file (which then runs in place of the class's own)"); }
    // the class's own namespaces: a member the source names privately must be the class's own
    // private member, not one of a namespace the source made for itself
    let mut to = vec![];
    {
        let inst = &abc.instances[m.into];
        let class = &abc.classes[m.into];
        let own: Vec<&Trait> = inst.traits.iter().chain(class.traits.iter()).collect();
        if let Some(p) = own_ns(abc, &own, NS_PRIVATE) { to.push((m.private, p)); }
        if inst.flags & 0x08 != 0 && inst.protected_ns != 0 { to.push((m.protected, inst.protected_ns)); }
        if let Some(p) = own_ns(abc, &own, NS_STATIC_PROTECTED) { to.push((m.static_protected, p)); }
        else if let Some(n) = abc.namespaces.get(inst.protected_ns.saturating_sub(1) as usize).map(|n| n.name) {
            if let Some(i) = abc.namespaces.iter().position(|x| x.kind == NS_STATIC_PROTECTED && x.name == n) { to.push((m.static_protected, i as u32 + 1)); }
        }
    }
    to.retain(|(a, b)| a != b);
    if !to.is_empty() {
        let swap = |n: &mut u32| { if let Some((_, b)) = to.iter().find(|(a, _)| a == n) { *n = *b; } };
        for s in &mut abc.ns_sets[had.1..] { s.namespaces.iter_mut().for_each(swap); }
        for mn in &mut abc.multinames[had.2..] {
            if let Multiname::QName { ns, .. } | Multiname::QNameA { ns, .. } = mn { swap(ns); }
        }
    }
    if m.constructor {
        let old = abc.instances[m.into].iinit;
        same_signature(abc, &format!("{name}.constructor"), old, m.instance.iinit)?;
        abc.instances[m.into].iinit = m.instance.iinit;
        changed.replaced.push(format!("{name}.constructor"));
    }
    let subclasses = subclasses_of(abc, m.into);
    let mut own = std::mem::take(&mut abc.instances[m.into].traits);
    let r = members(abc, &name, Some(m.into), &mut own, m.instance.traits, changed).and_then(|added| {
        // (a class under it that has a member of the name, not marked as overriding one, would be refused by the game)
        for t in &own[added..] {
            let local = abc.multiname_local(t.name).unwrap_or_default();
            let clash = |x: &Trait| abc.multiname_local(x.name).as_deref() == Some(local.as_str()) && x.kind_byte & 0x20 == 0;
            if let Some(sub) = subclasses.iter().find(|&&c| abc.instances[c].traits.iter().any(clash)) {
                bail!("{name}.{local}: {} under it has a {local} of its own already, so it can't be added here", abc.multiname_qualified(abc.instances[*sub].name).unwrap_or_default());
            }
        }
        Ok(())
    });
    abc.instances[m.into].traits = own;
    r?;
    let mut own = std::mem::take(&mut abc.classes[m.into].traits);
    let r = members(abc, &name, None, &mut own, m.class.traits, changed);
    abc.classes[m.into].traits = own;
    r?;
    if m.static_code { static_code(abc, &name, m.into, m.class.cinit, changed)?; }
    Ok(())
}

/// the source's static fields and loose code run as the class is made: after the class's own
/// initializer, so what the source sets is what the class holds, and the statics it leaves out
/// keep what the class gave them
fn static_code(abc: &mut Abc, name: &str, class: usize, source: u32, changed: &mut Changed) -> Result<()> {
    let own = abc.classes[class].cinit;
    let body = |abc: &Abc, m: u32| abc.bodies.iter().position(|b| b.method == m);
    let (Some(a), Some(b)) = (body(abc, own), body(abc, source)) else { bail!("{name}: the class or the source has no initializer body") };
    let Some(joined) = crate::bytecode::run_after(&abc.bodies[a], &abc.bodies[b]) else {
        bail!("{name}: the class's own static initializer does not end in a way the source's static fields or loose code can follow: make them constants, or set them from a method")
    };
    abc.bodies[a] = joined;
    changed.replaced.push(format!("{name}.static"));
    Ok(())
}

/// the source's members into the class's own list: a method in place of the one of its name and
/// kind, a field kept as the class has it (with the source's starting value, if it states a
/// constant one), anything new added
fn members(abc: &mut Abc, class: &str, instance: Option<usize>, own: &mut Vec<Trait>, new: Vec<Trait>, changed: &mut Changed) -> Result<usize> {
    let had = own.len();
    for t in new {
        let local = abc.multiname_local(t.name).ok_or_else(|| anyhow!("{class}: a member with no name"))?;
        let kind = t.kind_byte & 0x0f;
        let same = |o: &Trait| abc.multiname_local(o.name).as_deref() == Some(local.as_str());
        let at = own.iter().position(|o| same(o) && match kind { 0 | 6 => matches!(o.kind_byte & 0x0f, 0 | 6), k => o.kind_byte & 0x0f == k });
        let what = format!("{class}.{local}");
        match (at, &t.data) {
            (Some(i), TraitKindData::Method { method, .. } | TraitKindData::Getter { method, .. } | TraitKindData::Setter { method, .. }) => {
                let old = match &mut own[i].data {
                    TraitKindData::Method { method: m, .. } | TraitKindData::Getter { method: m, .. } | TraitKindData::Setter { method: m, .. } => std::mem::replace(m, *method),
                    _ => unreachable!(),
                };
                same_signature(abc, &what, old, *method)?;
                changed.replaced.push(what);
            }
            (Some(i), TraitKindData::Slot { vindex, vkind, .. } | TraitKindData::Const { vindex, vkind, .. }) => {
                if *vkind != 0 {
                    if let TraitKindData::Slot { vindex: v, vkind: k, .. } | TraitKindData::Const { vindex: v, vkind: k, .. } = &mut own[i].data {
                        if (*v, *k) != (*vindex, *vkind) { *v = *vindex; *k = *vkind; changed.replaced.push(what); }
                    }
                }
            }
            (Some(_), _) => bail!("{what}: the package's class has it as another kind of member"),
            (None, data) => {
                if own.iter().any(same) { bail!("{what}: the package's class has it as another kind of member"); }
                // (one that overrides takes the signature of what it overrides, where the package has that)
                if let (Some(c), true, TraitKindData::Method { method, .. } | TraitKindData::Getter { method, .. } | TraitKindData::Setter { method, .. }) = (instance, t.kind_byte & 0x20 != 0, data) {
                    if let Some(base) = inherited(abc, c, &local, kind) { same_signature(abc, &what, base, *method)?; }
                }
                own.push(t);
                changed.added.push(what);
            }
        }
    }
    Ok(had)
}

/// the method of that name and kind the nearest class above `class` in the block has
fn inherited(abc: &Abc, class: usize, local: &str, kind: u8) -> Option<u32> {
    let mut at = class;
    for _ in 0..abc.instances.len() {
        let sup = abc.multiname_qualified(abc.instances[at].super_name)?;
        at = (0..abc.instances.len()).find(|i| abc.multiname_qualified(abc.instances[*i].name).as_deref() == Some(sup.as_str()))?;
        let found = abc.instances[at].traits.iter().find(|t| t.kind_byte & 0x0f == kind && abc.multiname_local(t.name).as_deref() == Some(local));
        if let Some(t) = found {
            if let TraitKindData::Method { method, .. } | TraitKindData::Getter { method, .. } | TraitKindData::Setter { method, .. } = t.data { return Some(method); }
        }
    }
    None
}

/// the classes of the block under `class`, however far down
fn subclasses_of(abc: &Abc, class: usize) -> Vec<usize> {
    let mut names = vec![abc.multiname_qualified(abc.instances[class].name)];
    let mut out: Vec<usize> = vec![];
    loop {
        let more: Vec<usize> = (0..abc.instances.len()).filter(|i| !out.contains(i) && *i != class
            && names.contains(&abc.multiname_qualified(abc.instances[*i].super_name))).collect();
        if more.is_empty() { return out; }
        names.extend(more.iter().map(|i| abc.multiname_qualified(abc.instances[*i].name)));
        out.extend(more);
    }
}

/// the source's method takes the signature of the one it replaces: what calls it and what overrides
/// it were checked against that one. a type the source states has to be the same; one it leaves out
/// is the package's
fn same_signature(abc: &mut Abc, what: &str, old: u32, new: u32) -> Result<()> {
    let (o, n) = (&abc.methods[old as usize], &abc.methods[new as usize]);
    if o.param_types.len() != n.param_types.len() || (o.flags & 0x04) != (n.flags & 0x04) {
        bail!("{what}: the package's takes {} parameter(s){}, this one {}{}", o.param_types.len(), if o.flags & 0x04 != 0 { " and ...rest" } else { "" },
            n.param_types.len(), if n.flags & 0x04 != 0 { " and ...rest" } else { "" });
    }
    let name = |t: u32| if t == 0 { "*".to_string() } else { abc.multiname_qualified(t).unwrap_or_else(|| "?".into()) };
    let stated = |a: u32, b: u32| b == 0 || name(a) == name(b);
    for (i, (a, b)) in o.param_types.iter().zip(&n.param_types).enumerate() {
        if !stated(*a, *b) { bail!("{what}: parameter {} is {} in the package's, {} in this one", i + 1, name(*a), name(*b)); }
    }
    // (one that gives back nothing can stand in for one that gives back anything)
    if !stated(o.return_type, n.return_type) && !(o.return_type == 0 && name(n.return_type) == "void") { bail!("{what}: gives back {} in the package's, {} in this one", name(o.return_type), name(n.return_type)); }
    let (types, ret) = (o.param_types.clone(), o.return_type);
    let m = &mut abc.methods[new as usize];
    m.param_types = types;
    m.return_type = ret;
    Ok(())
}

/// the package with the sources compiled into it: into the code block that has the classes they
/// change, or as a block of its own when they change none
pub fn into_package(swf_bytes: &[u8], sources: &[Source]) -> Result<(Vec<u8>, Changed)> {
    use crate::tags::tag_ranges;
    let buf = swf::decompress_swf(swf_bytes)?;
    let data = &buf.data;
    let ranges = tag_ranges(data)?;
    let declared = gen::declared(sources).map_err(|e| anyhow!("{}", e.join("\n")))?;
    // the code blocks, and which has the classes the sources declare
    let mut blocks = vec![];
    for (i, &(a, b)) in ranges.iter().enumerate() {
        let head = u16::from_le_bytes([data[a], data[a + 1]]);
        if head >> 6 != 82 { continue; }
        let body_at = if head & 0x3f == 0x3f { a + 6 } else { a + 2 };
        let body = &data[body_at..b];
        let name_end = 4 + body[4..].iter().position(|c| *c == 0).ok_or_else(|| anyhow!("a code block's name runs on"))?;
        let abc = abc::parse(&body[name_end + 1..])?;
        let has = declared.iter().any(|d| abc.instances.iter().any(|x| abc.multiname_qualified(x.name).as_deref() == Some(d.as_str())));
        blocks.push((i, body[..name_end + 1].to_vec(), abc, has));
    }
    let hit: Vec<usize> = blocks.iter().enumerate().filter(|(_, b)| b.3).map(|(i, _)| i).collect();
    if hit.len() > 1 {
        // (a block at a time, the classes the package has not first: the others can name them)
        let mut by_block: std::collections::BTreeMap<Option<usize>, Vec<Source>> = Default::default();
        for s in sources {
            let own = gen::declared(std::slice::from_ref(s)).map_err(|e| anyhow!("{}", e.join("\n")))?;
            let on: Vec<usize> = hit.iter().copied().filter(|b| blocks[*b].2.instances.iter().any(|x| blocks[*b].2.multiname_qualified(x.name).is_some_and(|n| own.contains(&n)))).collect();
            if on.len() > 1 { bail!("{}: the classes it changes are in {} code blocks of the package: change one block's in a file", s.path, on.len()); }
            by_block.entry(on.first().copied()).or_default().push(s.clone());
        }
        let (mut swf, mut all) = (swf_bytes.to_vec(), Changed::default());
        for sources in by_block.values() {
            let (next, changed) = into_package(&swf, sources)?;
            swf = next;
            all.replaced.extend(changed.replaced);
            all.added.extend(changed.added);
            all.classes.extend(changed.classes);
        }
        return Ok((swf, all));
    }
    // (the package's other blocks' classes: a package's api layer can be a block of its own)
    let beside: Vec<String> = blocks.iter().enumerate().filter(|(i, _)| hit.first() != Some(i))
        .flat_map(|(_, b)| b.2.instances.iter().filter_map(|x| b.2.multiname_qualified(x.name))).collect();
    let Some(&at) = hit.first() else {
        // nothing of the package's own changes: the classes are added as a block of their own
        let abc = gen::compile_beside(&beside, sources).map(|abc| abc::write(&abc)).map_err(|e| anyhow!("{}", e.join("\n")))?;
        let out = crate::tags::before_first_frame(swf_bytes, &crate::tags::code_tag("peptide.own", &abc))?;
        return Ok((out, Changed { classes: declared, ..Default::default() }));
    };
    let (tag_at, prefix, abc, _) = blocks.swap_remove(at);
    let (abc, changed) = into_block(abc, &beside, sources).map_err(|e| anyhow!("{}", e.join("\n")))?;
    let mut out = Vec::with_capacity(data.len() + 4096);
    for (i, &(a, b)) in ranges.iter().enumerate() {
        if i != tag_at { out.extend_from_slice(&data[a..b]); continue; }
        let mut body = prefix.clone();
        body.extend(abc::write(&abc));
        out.extend_from_slice(&((82u16 << 6) | 0x3f).to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend(body);
    }
    out.extend_from_slice(&[0, 0]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let mut swf_out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out, &mut swf_out).map_err(|e| anyhow!("writing the package: {e}"))?;
    Ok((swf_out, changed))
}

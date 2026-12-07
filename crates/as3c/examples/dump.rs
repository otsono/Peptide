// prints a SWF's ABC blocks: each method body's sizes and its instructions
use ssf2_converter::abc_codec;
fn main() {
    let path = std::env::args().nth(1).expect("usage: dump <swf>");
    let raw = std::fs::read(&path).unwrap();
    let swf = swf::decompress_swf(&raw[..]).unwrap();
    let parsed = swf::parse_swf(&swf).unwrap();
    for t in &parsed.tags {
        if let swf::Tag::DoAbc2(d) = t {
            let abc = abc_codec::parse(d.data).unwrap();
            let name = |m: u32| -> String { if m == 0 { return "*".into() } match &abc.multinames[m as usize - 1] { abc_codec::Multiname::QName { ns, name } => format!("{}::{}", abc.strings.get((abc.namespaces[*ns as usize -1].name as usize).wrapping_sub(1)).cloned().unwrap_or_default(), abc.strings[*name as usize - 1]), abc_codec::Multiname::Multiname { name, .. } => format!("?{}", abc.strings[*name as usize - 1]), o => format!("{o:?}") } };
            for (i, inst) in abc.instances.iter().enumerate() {
                println!("class {} extends {} flags {:#x} iinit {} cinit {}", name(inst.name), name(inst.super_name), inst.flags, inst.iinit, abc.classes[i].cinit);
            }
            for s in &abc.scripts { println!("script init {} traits {}", s.init, s.traits.len()); }
            for b in abc.bodies.iter().filter(|b| std::env::var("ALL").is_ok() || b.method < 12 || [151u32,152,153,182,183,0].contains(&b.method)) {
                println!("body m{} stack {} locals {} scope {}..{} code {} exc {}", b.method, b.max_stack, b.local_count, b.init_scope_depth, b.max_scope_depth, b.code.len(), b.exceptions.len());
                println!("   {:02x?}", &b.code[..b.code.len().min(48)]);
            }
            if abc.bodies.len() > 12 { println!("... {} bodies", abc.bodies.len()); }
        }
    }
}

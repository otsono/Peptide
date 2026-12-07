//! prints the class names and string pool of a package's code: `cargo run -p as3c --example pool -- x.ssf`
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let raw = std::fs::read(&p).unwrap();
    let swf = if p.ends_with(".ssf") { ssf2_converter::ssf::decompress(&raw).unwrap() } else { raw };
    let buf = swf::decompress_swf(&swf[..]).unwrap();
    let s = swf::parse_swf(&buf).unwrap();
    for t in &s.tags {
        let data = match t { swf::Tag::DoAbc2(a) => a.data, swf::Tag::DoAbc(d) => d, _ => continue };
        let abc = ssf2_converter::abc_codec::parse(data).unwrap();
        for i in &abc.instances {
            let nm = |m: u32| -> String { if m == 0 { return "*".into(); } match &abc.multinames[m as usize - 1] { ssf2_converter::abc_codec::Multiname::QName { name, .. } | ssf2_converter::abc_codec::Multiname::Multiname { name, .. } => abc.strings[*name as usize - 1].clone(), _ => "?".into() } };
            println!("CLASS {} extends {} traits {}", nm(i.name), nm(i.super_name), i.traits.iter().map(|t| nm(t.name)).collect::<Vec<_>>().join(","));
        }
        for st in &abc.strings { println!("S {st}"); }
    }
}

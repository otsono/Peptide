//! a fighter's stats written back when the package works one out from other numbers, or does not
//! state it at all: the package is made that way first, from its own written source.

use ssf2_converter::declared_write::{read_from, write_into};
use test_content::Fighter;

#[test]
fn a_worked_out_stat_and_one_the_package_lacks_are_written_and_read_back() {
    let swf = ssf2_converter::ssf::decompress(&Fighter::hero().edit(|f| f.plain = true).package()).unwrap();
    let parsed = ssf2_converter::swf_parser::parse(&swf).unwrap();
    let main = parsed.abc_blocks.iter().find_map(|b| ssf2_converter::as3_source::classes(b).ok()?.into_iter().find(|c| c.name == "Main")).unwrap();
    assert!(main.text.contains("gravity: 1.3,"), "{}", main.text);
    let text = main.text.replacen("gravity: 1.3,", "gravity: 0.65 * 2,", 1);
    let (made, _) = as3c::into_package(&swf, &[as3c::Source { path: "Main.as".into(), text }]).unwrap();
    let json = |swf: &[u8]| serde_json::to_value(read_from(swf, "hero").unwrap()).unwrap();

    // read the way the code works it out, and as the package it was made from in all else
    assert_eq!(json(&made), json(&swf));
    assert_eq!(json(&made)["stats"]["values"]["gravity"], 1.3);

    let mut want = read_from(&made, "hero").unwrap();
    let values = &mut want.stats.as_mut().unwrap().values;
    assert!(!values.contains_key("unstated"));
    values.insert("gravity".into(), 1.5);
    values.insert("jumpSpeed".into(), 20.0);
    values.insert("unstated".into(), 3.5);
    let (out, w) = write_into(&made, "hero", &want).unwrap();
    assert!(w.not_written.is_empty(), "{w:?}");
    assert_eq!(w.changed.len(), 3, "{w:?}");
    // those three as asked for, and everything else the fighter states as it was
    let mut told = json(&made);
    let values = told["stats"]["values"].as_object_mut().unwrap();
    for (k, v) in [("gravity", 1.5), ("jumpSpeed", 20.0), ("unstated", 3.5)] { values.insert(k.into(), v.into()); }
    assert_eq!(json(&out), told);
}

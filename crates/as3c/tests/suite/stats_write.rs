//! a fighter's stats written back into code that works one out from other numbers and leaves one unsaid: the code
//! written still runs, and gives the new numbers with everything around them as it was. what is read back is held in
//! stats_written.rs

use crate::common::{self, Load};
use as3c::Source;
use ssf2_converter::declared_write::{read_from, write_into};
use test_content::Fighter;

/// what the package's own code answers, asked by a class put beside it
const TELLER: &str = r#"package { public class Teller extends SSF2Character {
    public var said:String;
    public function Teller(arg0:*) { super(arg0); }
    override public function initialize():void {
        var all:* = new Main().gethero();
        var c:* = all.cData;
        said = [c.gravity, c.unstated, c.max_ySpeed, c.max_jump, c.weight1, c.width].join() + ";"
            + all.aData.a.attackBoxes.attackBox.damage + "," + all.aData.a_air.attackBoxes.attackBox.damage + ";" + all.pData.hero_shot.gravity;
    }
} }"#;

#[test]
fn a_written_stat_runs() { check(); }

pub fn check() {
    let swf = ssf2_converter::ssf::decompress(&Fighter::hero().edit(|f| f.plain = true).package()).unwrap();
    let main = ssf2_converter::swf_parser::parse(&swf).unwrap().abc_blocks.iter().find_map(|b| ssf2_converter::as3_source::classes(b).ok()?.into_iter().find(|c| c.name == "Main")).unwrap().text;
    let plain = |t: &str| t.replacen("gravity: 1.3,", "gravity: 0.65 * 2,", 1);
    // the numbers the stat is worked out from stand elsewhere too, and jumps and a handler reach over the stats
    let shared = |t: &str| plain(t).replacen("damage: 3,", "damage: 0.65,", 1).replacen("damage: 10,", "damage: 2,", 1).replacen("gravity: 0,", "gravity: 0.65 * 2,", 1);
    let jumped = |t: &str| {
        let (head, tail) = shared(t).split_once("\t\t\treturn {\n\t\t\t\tcData").map(|(a, b)| (a.to_string(), b.to_string())).expect("the stats");
        let (body, rest) = tail.split_once("\t\t\t};\n").expect("their end");
        format!("{head}var n:int = 0;\nwhile (n < 3) {{ n++; }}\nif (n > 5) {{ return null; }}\ntry {{ n = 7; if (n == 8) {{ throw \"no\"; }} }} catch (e:*) {{ n = 0; }}\nreturn {{\n\t\t\t\tcData{body}\t\t\t}};\n{rest}")
    };
    let mut list = vec![];
    for (what, made) in [("alone", plain(&main)), ("with its numbers used elsewhere", shared(&main)), ("with jumps over it", jumped(&main))] {
        assert_ne!(made, main);
        let (made, _) = as3c::into_package(&swf, &[Source { path: "Main.as".into(), text: made }, Source { path: "Teller.as".into(), text: TELLER.into() }]).unwrap();
        let mut want = read_from(&made, "hero").unwrap();
        let values = &mut want.stats.as_mut().unwrap().values;
        assert_eq!(values["gravity"], 1.3, "{what}");
        values.insert("gravity".into(), 1.5);
        values.insert("unstated".into(), 3.5);
        let (out, w) = write_into(&made, "hero", &want).unwrap();
        assert!(w.not_written.is_empty() && w.changed.len() == 2, "{what}: {w:?}");
        for (when, swf) in [("", made), (", written", out)] { list.push(Load { name: format!("{what}{when}"), swf, class: "Teller".into(), init: true, update: false, fields: true }); }
    }
    assert_eq!(common::load(&list), [
        "OK said=1.3,,9,2,95,24;3,10;0", "OK said=1.5,3.5,9,2,95,24;3,10;0",
        "OK said=1.3,,9,2,95,24;0.65,2;1.3", "OK said=1.5,3.5,9,2,95,24;0.65,2;1.3",
        "OK said=1.3,,9,2,95,24;0.65,2;1.3", "OK said=1.5,3.5,9,2,95,24;0.65,2;1.3",
    ]);
}

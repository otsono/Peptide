//! a file's change put into the class a package's code is built on, for every kind of package there
//! is: made-up ones of our own, fighters and stages, whose classes are laid out in every way the
//! change has to fit. each package, as shipped and as changed, is loaded, its class made, and the
//! changed `initialize` called (and `update`, twice, where the class has one). the change replaces
//! `initialize` where the class has one and adds an override of it where it has not, replaces
//! `update`, adds fields and a private method, and reads a private field of the class's own.
//!
//! then the class as it is, written out as source and compiled back in its place, ends with the
//! same value in every public field as the one shipped, and with the one its code states.

use crate::common::{self, Load};
use as3c::Source;
use ssf2_converter::abc_codec::{self, Abc, Multiname, TraitKindData};
use std::sync::OnceLock;
use test_content::{avm::write_code, source, Fighter, Parts, Stage};

/// a package's class that is built on one of the api's, and what is to be known of it
pub struct Target { pub block: usize, pub class: String, pub base: String, pub has_init: bool, pub has_update: bool, pub private: Option<String> }

fn ident(s: &str) -> bool { s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') }

/// the first class of the package built on `base`
pub fn target_of(swf: &[u8], base: &str) -> Option<Target> {
    blocks(swf).iter().enumerate().find_map(|(block, abc)| {
        let inst = abc.instances.iter().find(|i| abc.multiname_local(i.super_name).as_deref() == Some(base))?;
        let class = abc.multiname_qualified(inst.name)?;
        let has = |m: &str| inst.traits.iter().any(|t| matches!(t.data, TraitKindData::Method { .. }) && abc.multiname_local(t.name).as_deref() == Some(m));
        let private = inst.traits.iter().filter(|t| matches!(t.data, TraitKindData::Slot { .. })).find_map(|t| {
            let Some(Multiname::QName { ns, .. }) = abc.multinames.get(t.name as usize - 1) else { return None };
            let n = abc.multiname_local(t.name)?;
            (abc.namespaces[*ns as usize - 1].kind == abc_codec::NS_PRIVATE && ident(&n)).then_some(n)
        });
        Some(Target { block, class, base: base.into(), has_init: has("initialize"), has_update: has("update"), private })
    })
}

fn blocks(swf: &[u8]) -> Vec<Abc> { ssf2_converter::swf_parser::parse(swf).unwrap().abc_blocks.iter().map(|b| abc_codec::parse(b).unwrap()).collect() }

pub fn edit(f: &Target) -> Source {
    let (pkg, name) = f.class.rsplit_once('.').unwrap_or(("", &f.class));
    let seen = f.private.as_ref().map_or("\"no private field\"".to_string(), |p| format!("String(typeof {p} != \"\")"));
    Source { path: format!("{}.as", f.class), text: format!(r#"package {pkg} {{
    public class {name} extends {base} {{
        public var peptideSaid:String;
        public var peptideTicks:int = 0;
        override public function initialize():void {{ peptideSaid = "ran " + twice(21) + " " + {seen}; }}
        private function twice(n:int):int {{ return n * 2; }}
        {update}
    }}
}}
"#, base = f.base, update = if f.has_update { "override public function update():void { peptideTicks++; }" } else { "" }) }
}

/// what a package is, itself, the class it is built on, and every public field its class ends with once
/// made, initialized and updated twice, worked out by hand from its source
struct Row { what: &'static str, swf: Vec<u8>, base: &'static str, after: &'static str }

const INIT: &str = "override public function initialize():void";
const UPDATE: &str = "override public function update():void";

/// a package of nothing but a `Main` and these
fn small(sources: &[Source]) -> Vec<u8> {
    let mut all = vec![source("Main", "package {\n\tpublic dynamic class Main extends SSF2Asset {\n\t\tpublic function Main() {\n\t\t\tsuper();\n\t\t\tregister(\"id\", \"small\");\n\t\t}\n\t}\n}\n")];
    all.extend_from_slice(sources);
    test_content::swf(Parts::default(), &all)
}

/// a class in a package of its own, its members and its constructor as given
fn class(what: &'static str, base: &'static str, name: &str, members: &str, after: &'static str) -> Row {
    let (pkg, short) = name.rsplit_once('.').unwrap_or(("", name));
    let made = if members.contains(&format!("function {short}(")) { String::new() } else { format!("public function {short}(arg0:*) {{ super(arg0); }}") };
    Row { what, base, after, swf: small(&[source(short, format!("package {pkg} {{\n\tpublic class {short} extends {base} {{\n{members}\n{made}\n\t}}\n}}\n"))]) }
}
fn fighter(what: &'static str, members: &str, after: &'static str) -> Row { class(what, "SSF2Character", "Blockman", members, after) }

/// the one block of the package that defines the class, changed
fn by_hand(row: Row, change: impl FnOnce(&mut Abc)) -> Row {
    let t = target_of(&row.swf, row.base).unwrap();
    let buf = swf::decompress_swf(&row.swf[..]).unwrap();
    let mut parsed = swf::parse_swf(&buf).unwrap();
    let mut abc = blocks(&row.swf).remove(t.block);
    change(&mut abc);
    let abc = abc_codec::write(&abc);
    let tag = parsed.tags.iter_mut().filter_map(|t| match t { swf::Tag::DoAbc2(a) => Some(a), _ => None }).nth(t.block).unwrap();
    tag.data = &abc;
    let mut out = vec![];
    swf::write_swf(parsed.header.swf_header(), &parsed.tags, &mut out).unwrap();
    Row { swf: out, ..row }
}

fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let ssf = |p: Vec<u8>| ssf2_converter::ssf::decompress(&p).unwrap();
        let own = |what, members: &str, body: &str, after| fighter(what, &format!("{members}\n{INIT} {{ {body} }}"), after);
        let plain = |name: &str| format!("package {{ public class {name} extends SSF2Character {{ public var n:int = 4; private var kept:int = 2; public function {name}(arg0:*) {{ super(arg0); }} {INIT} {{ n += kept; }} }} }}");
        vec![
            // whole packages, with their clips, pictures and sounds
            Row { what: "a fighter with some of everything", swf: ssf(Fighter::hero().edit(|f| f.sounds = vec![("hero_swing".into(), test_content::tone(330.0, 0.1))]).package()), base: "SSF2Character", after: "charged=false;fuel=100" },
            Row { what: "a fighter whose class only states things", swf: ssf(Fighter::rival().package()), base: "SSF2Character", after: "" },
            Row { what: "two fighters", swf: ssf(test_content::fighters(&[Fighter::rival(), Fighter::hero()])), base: "SSF2Character", after: "" },
            Row { what: "a stage with objects", swf: ssf(Stage::yard().package()), base: "SSF2Stage", after: "" },
            Row { what: "a stage with no code of its own", swf: ssf(Stage::plain().package()), base: "SSF2Stage", after: "" },
            // the ways a class is laid out
            fighter("both methods and a private field", &format!("private var ticks:int = 0; public var seen:int = 0; {INIT} {{ ticks = 5; }} {UPDATE} {{ ticks++; seen = ticks; }}"), "seen=7"),
            fighter("no update", &format!("private var worn:String = \"hat\"; public var says:String; {INIT} {{ says = worn + \"!\"; }}"), "says=hat!"),
            fighter("no initialize", &format!("public var ticks:int = 0; {UPDATE} {{ ticks += 2; }}"), "ticks=4"),
            fighter("neither, and no private field", "public var size:Number = 1.5;", "size=1.5"),
            fighter("a constructor that takes nothing", &format!("private var n:int; public var at:Number = 0; public function Blockman() {{ super(null); n = 3; setX(n * 2); }} {INIT} {{ at = getX(); }}"), "at=6"),
            fighter("a constructor that takes two", &format!("private var n:int; public var got:String; public function Blockman(arg0:*, arg1:*) {{ super(arg0); n = 3; got = arg0 + \",\" + arg1 + \",\" + n; }} {INIT} {{ got += \"!\"; }}"), "got=null,null,3!"),
            class("a class in a package of its own", "SSF2Character", "kit.fighters.Boxer", &format!("private var n:int = 1; public var m:int = 0; {INIT} {{ m = n + 1; }} {UPDATE} {{ m *= 3; }}"), "m=18"),
            class("a stage's class", "SSF2Stage", "Rooftop", &format!("private var ticks:int = 0; public var lit:Boolean = false; {INIT} {{ ticks = 1; }} {UPDATE} {{ ticks++; lit = ticks > 2; }}"), "lit=true"),
            class("a stage's class in a package, with no initialize", "SSF2Stage", "kit.Cellar", &format!("public var depth:int = 0; {UPDATE} {{ depth -= 1; }}"), "depth=-2"),
            by_hand(fighter("a private field with no name to write", &format!("private var odd:int = 6; public var n:int = 0; {INIT} {{ n = odd * 7; }}"), "n=42"), |abc| {
                let i = abc.strings.iter().position(|s| s == "odd").unwrap();
                (abc.strings[i], abc.strings_raw[i]) = ("an odd-one".into(), b"an odd-one".to_vec());
            }),
            Row { what: "a class in a block after the package's own", base: "SSF2Character", after: "n=6",
                swf: ssf2_converter::package_code::add_code(&small(&[]), "later", &test_content::blocks::block(&test_content::api().classes.iter().map(|s| s.as_str()).collect::<Vec<_>>(), &[source("Late", plain("Late"))]), &[]).unwrap() },
            Row { what: "a class before a block that is not its", base: "SSF2Character", after: "n=6",
                swf: ssf2_converter::package_code::add_code(&small(&[source("Early", plain("Early"))]), "later", &test_content::blocks::block(&[], &[source("Other", "package { public class Other { public var n:int = 1; } }")]), &[]).unwrap() },
            // the shapes code takes
            own("if and else", "public var s:String = \"\";", r#"for (var i:int = 0; i < 5; i++) { if (i == 0) { s += "z"; } else if (i == 1 || i == 2) { if (i == 2) { s += "t"; } else { s += "o"; } } else { s += "m"; } }"#, "s=zotmm"),
            own("and, or, and either", "public var a:*; public var b:*; public var c:String; public var d:*; public var e:*; public var f:Boolean; private var yes:Boolean = true;",
                r#"var x:int = 3; var y:Boolean = false; a = (x > 1 && x < 5) || y; b = x > 9 || (y && yes); c = x > 1 && y ? "both" : x == 3 ? "three" : "not"; d = null || "or"; e = 0 && "and"; f = !(x > 1 && (y || yes)); if (yes && x > 2 && !y) { c += "!"; }"#, "a=true;b=false;c=three!;d=or;e=0;f=false"),
            own("loops left and gone on with", "public var s:String = \"\";", r#"var i:int = 0; while (true) { i++; if (i == 2) { continue; } if (i > 4) { break; } s += i; } do { s += "d"; i--; } while (i > 3); for (var j:int = 10; j > 0; j -= 4) { for (var k:int = 0; k < 3; k++) { if (k == 1) { continue; } if (j < 4) { break; } s += "," + (j + k); } }"#, "s=134dd,10,12,6,8"),
            own("ways out of a nest", "public var s:String = \"\"; private function half(n:*):int { try { if (n < 0) { throw \"no\"; } return n.of / 2; } catch (e:String) { return -1; } catch (e:TypeError) { return -2; } return 0; }", r#"outer: for (var i:int = 0; i < 3; i++) { for (var j:int = 0; j < 3; j++) { if (j == 1 && i == 0) { continue outer; } if (i == 2) { break outer; } s += i + "" + j + ";"; } } for each (var v:* in [3, null, 5, 6]) { try { if (v == null) { continue; } if (v == 5) { break; } s += v.of.it; } catch (e:*) { s += v; } } s += "," + half({ of: 9 }) + half(-3) + half(null);"#, "s=00;10;11;12;3,4-1-2"),
            own("loops over what is held", "public var keys:String = \"\"; public var sum:int = 0; public var last:String;", r#"var o:Object = { only: 7 }; for (var k:String in o) { keys += k + o[k]; } for each (var v:int in [1, 2, 3]) { if (v == 2) { continue; } sum += v; } for (var at:String in ["a", "b"]) { last = at; }"#, "keys=only7;last=1;sum=4"),
            own("a switch that falls through", "public var s:String = \"\";", r#"for (var i:int = 0; i < 5; i++) { switch (i) { case 0: s += "z"; break; case 1: case 2: s += "o"; break; case 3: s += "t"; default: s += "d"; } } switch (s) { case "zoo": s = "no"; break; case "zootdd": s += "!"; break; }"#, "s=zootdd!"),
            own("what is thrown and caught", "public var s:String = \"\";", r#"try { throw new Error("boom"); } catch (e:Error) { s += e.message; } try { var o:Object = null; o.x = 1; } catch (e2:*) { s += "|" + (e2 is TypeError); } try { s += "|fine"; } catch (e3:*) { s += "|no"; } for (var i:int = 0; i < 2; i++) { try { if (i == 1) { throw "x"; } s += "|" + i; } catch (e4:String) { s += e4; } }"#, "s=boom|true|fine|0x"),
            own("lists and objects written out", "public var a:int; public var b:String; public var c:Object = { deep: { list: [4, 5] } }; public var n:int;", r#"var o:Object = { a: 1, "b c": [2, { d: 3 }] }; a = o.a + o["b c"][0] + o["b c"][1].d; b = [1, "two", null, true].join("-"); n = c.deep.list[1]; c = null; delete o.a; b += o.hasOwnProperty("a");"#, "a=6;b=1-two--truefalse;c=null;n=5"),
            own("a value worked on in its place", "public var n:Number = 10; public var b:int = 6; public var u:uint;", "n -= 3; n *= 4; n /= 2; n %= 5; b |= 9; b &= 13; b ^= 1; b <<= 2; b >>= 1; u = -1; u >>>= 28;", "b=24;n=4;u=15"),
            own("one more and one less", "public var s:String; public var i:int = 5; public var list:Array = [1, 2]; private var hid:int = 0;", r#"var a:int = i++; var b:int = ++i; var c:int = i--; var d:int = --i; s = a + "," + b + "," + c + "," + d; list[0]++; ++list[1]; list[1] += 10; hid++; s += "," + hid++ + hid;"#, "i=5;list=2,13;s=5,7,7,5,12"),
            own("functions that keep what is around them", "public var total:int; public var doubled:int; private var by:int = 4;", "var n:int = 1; var me:* = this; var add:Function = function(k:int):int { n += k; return n; }; add(2); add(3); total = n; var f:Function = function(g:Function, x:int):int { return g(g(x)); }; doubled = f(function(x:int):int { return x * me.scale(); }, 2);} public function scale():int { return by;", "doubled=32;total=6"),
            own("what the class above does", "public var got:Number; public var hurt:Number; override public function getX():Number { return super.getX() + 5; } override public function recover(arg0:int):void { super.recover(arg0); hurt = getDamage(); }", "setX(10); got = getX(); setDamage(9); recover(4);", "got=15;hurt=5"),
            own("what a thing is", "public var s:String;", r#"var o:* = 5; s = (o is int) + "," + (o is String) + "," + ((o as String) == null) + "," + (this is SSF2Character) + "," + typeof o + "," + (("a" in { a: 1 }) as Boolean) + "," + (this as SSF2GameObject != null);"#, "s=true,false,true,true,number,true,true"),
            own("members of its own and of the class", "public static const STEP:int = 7; private static var made:int = 0; private static function bump():int { return ++made; } private var seed:int = 3; public var s:String; private function own(n:int = 2, ...rest):String { return n + \"/\" + rest.length; } public function get half():Number { return seed / 2; } public function set half(v:Number):void { seed = v * 2; }", r#"bump(); bump(); s = made + "," + STEP + "," + seed + "," + own() + "," + own(1, 2, 3); half = 4; s += "," + seed + "," + half;"#, "s=2,7,3,2/0,1/2,8,4"),
            own("numbers of every kind", "public var a:int = 7.9; public var b:int; public var c:uint; public var d:Number; public var e:Number = NaN; public var f:Number; public var g:Number = -5; public var h:Number = 1e21; public var i:int = -2147483648; public var j:Number = 0.000001; public var k:uint = 0xFF336699;",
                "b = -7 / 2; c = -1; d = 0.1 + 0.2; f = -1 / 0;", "a=7;b=-3;c=4294967295;d=0.30000000000000004;e=NaN;f=-Infinity;g=-5;h=1e+21;i=-2147483648;j=0.000001;k=4281558681"),
            own("text with everything in it", "public var s:String = \"he said \\\"hi\\\" \\\\ it's\\n\\tcafé //no /*no*/ \"; public var n:String = null; public var t:String = \"\";", "t = s.charAt(3) + s.length + 'single \"q\"'; s = s.substr(0, 12) + s.indexOf(\"café\");", "n=null;s=he said \"hi\"21;t=s38single \"q\""),
            own("vectors", "public var s:String;", r#"var v:Vector.<int> = new Vector.<int>(); v.push(3); v.push(4.7); v[2] = 5; var w:Vector.<String> = new <String>["p", "q"]; var t:int = 0; for each (var x:int in v) { t += x; } s = v.join("+") + "=" + t + w[1] + w.length;"#, "s=3+4+5=12q2"),
            // code laid down by hand: the instructions no compiler of ours writes
            by_hand(own("every way to compare and leave", "public var s:String = \"\"; public var n:int = 0;", ";", "n=6;s=lt.le.gt.ge.eq.ne.sne.two"), |abc| write_code(abc, "Blockman", "initialize", 4, 3, HAND)),
        ]
    })
}

/// each comparison left by the branch only when it holds, then a loop over the short instructions and a jump table
const HAND: &str = "getlocal0\npushscope\npushbyte 0\nsetlocal1\n\
pushbyte 1\npushbyte 2\niflt a\njump bad\na:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring lt.\nadd\ninitproperty s\n\
pushbyte 2\npushbyte 2\nifle b\njump bad\nb:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring le.\nadd\ninitproperty s\n\
pushbyte 3\npushbyte 2\nifgt c\njump bad\nc:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring gt.\nadd\ninitproperty s\n\
pushbyte 2\npushbyte 2\nifge d\njump bad\nd:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring ge.\nadd\ninitproperty s\n\
pushbyte 2\npushstring 2\nifeq e\njump bad\ne:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring eq.\nadd\ninitproperty s\n\
pushbyte 1\npushbyte 2\nifne f\njump bad\nf:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring ne.\nadd\ninitproperty s\n\
pushbyte 2\npushstring 2\nifstrictne g\njump bad\ng:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring sne.\nadd\ninitproperty s\n\
jump test\nround:\nlabel\ninclocal_i 1\ngetlocal0\ngetlocal0\ngetproperty n\ngetlocal1\nadd\ninitproperty n\n\
test:\ngetlocal1\npushbyte 3\niflt round\n\
pushbyte 1\nlookupswitch bad zero one\nzero:\njump bad\n\
one:\ngetlocal0\ngetlocal0\ngetproperty s\npushstring two\nadd\ninitproperty s\nreturnvoid\n\
bad:\ngetlocal0\npushstring wrong\ninitproperty s\nreturnvoid";

/// every tag but the code block the class is in, as bytes
fn beside_the_code(swf: &[u8], block: usize) -> Vec<Vec<u8>> {
    let data = swf::decompress_swf(swf).unwrap().data;
    let mut at = 0;
    ssf2_converter::clip_write::tag_ranges(&data).unwrap().into_iter().filter(|&(a, _)| {
        let code = u16::from_le_bytes([data[a], data[a + 1]]) >> 6 == 82;
        at += code as usize;
        !(code && at == block + 1)
    }).map(|(a, b)| data[a..b].to_vec()).collect()
}

#[test]
fn every_kind_of_package_takes_a_change_and_runs_it() { changes(); }

pub fn changes() {
    let mut list = vec![];
    for r in rows() {
        let t = target_of(&r.swf, r.base).unwrap();
        let (changed_swf, changed) = as3c::into_package(&r.swf, &[edit(&t)]).unwrap_or_else(|e| panic!("{}: {e:#}", r.what));
        let mut want: Vec<String> = [("initialize", t.has_init), ("update", t.has_update)].iter().filter(|x| x.1).map(|x| format!("{}.{}", t.class, x.0)).collect();
        // (a field given a value is one its class's own start has to give it)
        let mut replaced: Vec<String> = changed.replaced.iter().filter(|n| !n.ends_with(".constructor")).cloned().collect();
        want.sort();
        replaced.sort();
        assert_eq!(replaced, want, "{}: {changed:?}", r.what);
        // what is not that class's code is as it was, to the byte
        assert!(beside_the_code(&r.swf, t.block) == beside_the_code(&changed_swf, t.block), "{}: more than the code changed", r.what);
        list.push(Load { name: r.what.into(), swf: r.swf.clone(), class: t.class.clone(), init: false, update: false, fields: false });
        list.push(Load { name: format!("{}, changed", r.what), swf: changed_swf, class: t.class, init: true, update: t.has_update, fields: false });
    }
    let said = common::load(&list);
    let mut problems = vec![];
    for (r, pair) in rows().iter().zip(said.chunks(2)) {
        let t = target_of(&r.swf, r.base).unwrap();
        let want = format!("OK ran 42 {}{}", if t.private.is_some() { "true" } else { "no private field" }, if t.has_update { " ticks 2" } else { "" });
        if pair != ["OK made", &want] { problems.push(format!("{} ({}): {pair:?} (wanted {want})", r.what, t.class)); }
    }
    assert!(problems.is_empty(), "{} of {} packages:\n{}", problems.len(), rows().len(), problems.join("\n"));
}

#[test]
fn every_kind_of_package_runs_the_same_from_its_written_source() { written(); }

pub fn written() {
    let (mut list, mut texts) = (vec![], vec![]);
    for r in rows() {
        let t = target_of(&r.swf, r.base).unwrap();
        let block = &ssf2_converter::swf_parser::parse(&r.swf).unwrap().abc_blocks[t.block];
        let source = ssf2_converter::as3_source::classes(block).unwrap().into_iter().find(|c| c.name == t.class).unwrap();
        assert!(!source.text.contains("/* ? */"), "{}: not all of it is read:\n{}", r.what, source.text);
        let (swf, _) = as3c::into_package(&r.swf, &[Source { path: format!("{}.as", t.class), text: source.text.clone() }]).unwrap_or_else(|e| panic!("{}: {e:#}\n{}", r.what, source.text));
        texts.push(source.text);
        for (name, swf) in [(r.what.to_string(), r.swf.clone()), (format!("{}, written", r.what), swf)] { list.push(Load { name, swf, class: t.class.clone(), init: true, update: t.has_update, fields: true }); }
    }
    let said = common::load(&list);
    let mut problems = vec![];
    for ((r, pair), text) in rows().iter().zip(said.chunks(2)).zip(&texts) {
        let want = format!("OK{} {}", if target_of(&r.swf, r.base).unwrap().has_update { " updated" } else { "" }, r.after);
        for (which, got) in ["shipped", "written"].iter().zip(pair) { if *got != want { problems.push(format!("{}, {which}:\n  {got}\n  wanted {want}\n{text}", r.what)); } }
    }
    assert!(problems.is_empty(), "{} of {} packages:\n{}", problems.len(), 2 * rows().len(), problems.join("\n"));
}

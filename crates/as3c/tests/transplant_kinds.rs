//! every kind of member and every shape of code a file can put into a class a package already has,
//! run on SSF2's own runtime. the package is compiled first, the edits into it, and then the code
//! that uses them, as the game's own code would.
#![cfg(target_os = "macos")]

use as3c::{compile, compile_into, Source};

fn src(path: &str, text: &str) -> Source { Source { path: path.into(), text: text.into() } }

const SHIPPED: &[(&str, &str)] = &[
    ("Base.as", r#"package game {
    public class Base {
        protected var baseVal:String;
        public function Base(v:String = "b") { baseVal = v; }
        public function hello():String { return "base"; }
        protected function prot():String { return "prot:" + baseVal; }
        public function get level():int { return 1; }
    }
}"#),
    ("Fighter.as", r#"package game {
    public class Fighter extends Base {
        private var hp:int = 10;
        protected var speed:Number = 2;
        internal var tag:String = "t";
        private var _set:int = 0;
        public static const NAME:String = "old";
        private static var count:int = 0;
        public static var table:Array = [1, 2];
        public function Fighter() { super("f"); hp = 12; }
        public static function make():Fighter { count++; return new Fighter(); }
        private function hit(n:int):void { hp -= n; }
        public function attack():String { hit(1); return "attack " + hp; }
        override public function hello():String { return "fighter " + super.hello(); }
        public function stats():String { return NAME + " " + speed + " " + tag; }
        public function get hpText():String { return "hp" + hp; }
        public function set hpSet(v:int):void { _set = v; }
        public function get setVal():int { return _set; }
        public function withOpts(a:int, b:int = 5, ...rest):String { return a + "," + b + "," + rest.length; }
        public function later():Function { return function():String { return "old later"; }; }
    }
}"#),
    ("Heavy.as", r#"package game {
    public class Heavy extends Fighter {
        public function Heavy() { super(); }
        override public function attack():String { return "heavy " + super.attack(); }
        public function fast():Number { return speed * 2; }
    }
}"#),
    ("Top.as", r#"package {
    public class Top {
        private var secret:String = "s";
        public function Top() {}
        public function show():String { return "old " + secret; }
    }
}"#),
    ("Built.as", r#"package game {
    public class Built {
        public var a:int = 1;
        public var b:String;
        public function Built(x:int) { b = "orig" + x; }
    }
}"#),
];

const EDITS: &[(&str, &str)] = &[
    ("Fighter.as", r#"package game {
    public class Fighter extends Base {
        public static const NAME:String = "new";
        public static var more:String = NAME + table.length;
        public var added:String;
        public function attack():String {
            hit(2);
            var parts:Array = [];
            for each (var n:int in [1, 2]) { parts.push(n * hp); }
            var add:Function = function(k:int):String { return String(k + hp); };
            var caught:String = "none";
            try { throw new Error("boom"); } catch (e:Error) { caught = e.message; }
            return "attack " + hp + " " + parts.join("+") + " " + add(1) + " " + caught + " " + twice(hp);
        }
        private function twice(n:int):int { return n * 2; }
        override public function hello():String { return "new " + super.hello() + " " + prot() + " " + level + " " + tag; }
        public function get hpText():String { return "HP=" + hp; }
        public function set hpSet(v:int):void { _set = v * 10; }
        public static function make():Fighter { count += 5; return new Fighter(); }
        public function withOpts(a:int, b:int = 7, ...rest):String { return "new " + a + "," + b + "," + rest.length; }
        public function later():Function { var me:Fighter = this; return function():String { return "new later " + me.hp; }; }
        public static function extra():String { return "extra " + count + " " + NAME; }
        override public function get level():int { return 9; }
    }
}"#),
    ("Top.as", r#"package {
    public class Top {
        public function show():String { return "new " + secret + " " + more(); }
        private function more():String { return "more"; }
    }
    public class TopFriend {
        public function TopFriend() {}
        public function hi():String { return "friend " + new Top().show(); }
    }
}"#),
    ("Built.as", r#"package game {
    public class Built {
        public var c:Array = [1, 2];
        public function Built(x:int) { b = "new" + (x + c.length); }
    }
}"#),
    ("Helper.as", r#"package game {
    public class Helper {
        public static function go():String { return Fighter.extra() + "/" + new Top().show(); }
    }
}"#),
];

const CASE: &str = r#"package {
    import game.*;
    public class Case {
        public static function run():String {
            var out:Array = [];
            var f:Fighter = Fighter.make();
            out.push(f.attack());
            out.push(f.hello());
            out.push(f.stats());
            out.push(f.hpText);
            f.hpSet = 3;
            out.push(f.setVal);
            out.push(f.withOpts(3));
            out.push(f.withOpts(1, 2, 3, 4));
            out.push(f.later()());
            out.push(Fighter.extra());
            f.added = "x";
            out.push(f.added);
            var h:Heavy = new Heavy();
            out.push(h.attack());
            out.push(h.fast());
            h.added = "through heavy";
            out.push(h.added + " " + h.level);
            out.push(new Top().show());
            out.push(new TopFriend().hi());
            var b:Built = new Built(3);
            out.push(b.a + " " + b.b + " " + b.c.length);
            out.push(Helper.go());
            out.push(Fighter.more + " " + Fighter.table);
            return out.join("|");
        }
    }
}"#;

fn sources(list: &[(&str, &str)]) -> Vec<Source> { list.iter().map(|(p, t)| src(p, t)).collect() }

#[test]
fn every_kind_of_member_goes_in_and_runs() {
    let shipped = compile(&sources(SHIPPED)).unwrap();
    let (abc, changed) = compile_into(shipped, &sources(EDITS)).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let mut replaced = changed.replaced.clone();
    replaced.sort();
    assert_eq!(replaced, ["Top.show", "game.Built.constructor", "game.Fighter.NAME", "game.Fighter.attack", "game.Fighter.hello",
        "game.Fighter.hpSet", "game.Fighter.hpText", "game.Fighter.later", "game.Fighter.make", "game.Fighter.static", "game.Fighter.withOpts"]);
    let mut added = changed.added.clone();
    added.sort();
    assert_eq!(added, ["Top.more", "game.Built.c", "game.Fighter.added", "game.Fighter.extra", "game.Fighter.level", "game.Fighter.more", "game.Fighter.twice"]);
    let mut classes = changed.classes.clone();
    classes.sort();
    assert_eq!(classes, ["TopFriend", "game.Helper"]);

    let Some(ran) = as3c::air::run_built(&["Case".to_string()], |harness| {
        let (abc, _) = compile_into(abc, &[src("Case.as", CASE), harness]).map_err(|e| e.join("\n"))?;
        Ok(ssf2_converter::abc_codec::write(&abc))
    }) else {
        eprintln!("skipped: no SSF2 app to run it in");
        return;
    };
    let got = ran.expect("the movie ran").remove(0).expect("the case did not throw");
    let want = [
        "attack 10 10+20 11 boom 20", "new base prot:f 9 t", "new 2 t", "HP=10", "30", "new 3,7,0", "new 1,2,2", "new later 10",
        "extra 5 new", "x", "heavy attack 10 10+20 11 boom 20", "4", "through heavy 9", "new s more", "friend new s more", "1 new5 2", "extra 5 new/new s more", "new2 1,2",
    ];
    let got: Vec<&str> = got.split('|').collect();
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() { assert_eq!(g, w, "part {i}"); }
    assert_eq!(got.len(), want.len());
}

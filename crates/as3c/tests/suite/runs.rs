//! compiled code run, each case's answer checked: the ones wanted were recorded on the player itself
//! (`cargo run --release -p as3c --example air` runs them there again). a case is the body of a class whose
//! `public static function run():String` builds a string out of what it computed; a case may bring
//! more source (helper classes) alongside.

use crate::common;

struct Case {
    name: &'static str,
    body: &'static str,
    extra: &'static str,
    want: &'static str,
}

const fn case(name: &'static str, body: &'static str, want: &'static str) -> Case {
    Case { name, body, extra: "", want }
}

const fn with(name: &'static str, body: &'static str, extra: &'static str, want: &'static str) -> Case {
    Case { name, body, extra, want }
}

const CASES: &[Case] = &[
    case("string", r#"public static function run():String { return "hello"; }"#, "hello"),
    case("a class named in full", r#"public static function run():String {
        var p:Object = new flash.geom.Point(1, 2);
        return (p is flash.geom.Point) + " " + flash.geom.Point(p).x + " " + flash.geom.Point.distance(new flash.geom.Point(0, 0), new flash.geom.Point(3, 4));
    }"#, "true 1 5"),
    case("arithmetic", r#"public static function run():String {
        var a:int = 7; var b:int = 2; var n:Number = 7 / 2;
        return [a + b, a - b, a * b, a % b, n, int(n), -a % b, a / b, 1 + 2 * 3 - 4].join(",");
    }"#, "9,5,14,1,3.5,3,-1,3.5,3"),
    case("int wraps and truncates", r#"public static function run():String {
        var i:int = 2147483647; i++; var t:int = 3.9; var u:uint = -1; var neg:int = -3.9;
        return i + " " + t + " " + u + " " + neg;
    }"#, "-2147483648 3 4294967295 -3"),
    case("a uint's default", r#"public static function run():String { return some() + " " + some(1); }
    private static function some(a:uint = 5, b:uint = 0xFFFF0000, c:uint = 0):String { return a + " " + b + " " + c; }"#, "5 4294901760 0 1 4294901760 0"),
    case("bitwise", r#"public static function run():String {
        var a:int = 0xF0; return [a & 0x3C, a | 1, a ^ 0xFF, ~a, a << 2, -16 >> 2, -16 >>> 28].join(",");
    }"#, "48,241,15,-241,960,-4,15"),
    case("compare and logic", r#"public static function run():String {
        var s:String = ""; var x:Object = null;
        s += (1 < 2) + "," + (2 <= 1) + "," + (3 == 3.0) + "," + ("3" == 3) + "," + ("3" === 3) + "," + (1 != 2);
        s += "," + (x || "dflt") + "," + (0 && "no") + "," + !x + "," + (x == null) + "," + (undefined == null);
        return s;
    }"#, "true,false,true,true,false,true,dflt,0,true,true,true"),
    case("ternary and typeof", r#"public static function run():String {
        var n:Number = 5;
        return (n > 3 ? "big" : "small") + " " + typeof n + " " + typeof "x" + " " + typeof null + " " + typeof {} + " " + typeof undefined;
    }"#, "big number string object object undefined"),
    case("if else chains", r#"public static function run():String {
        var out:String = "";
        for (var i:int = 0; i < 4; i++) { if (i == 0) out += "a"; else if (i == 1) { out += "b"; } else out += "c"; }
        return out;
    }"#, "abcc"),
    case("loops", r#"public static function run():String {
        var s:String = ""; var i:int = 0;
        while (i < 3) { s += i; i++; }
        do { s += "d"; } while (false);
        for (var j:int = 10; j > 0; j -= 4) s += "," + j;
        for (var k:int = 0; k < 10; k++) { if (k == 2) continue; if (k == 4) break; s += "k" + k; }
        return s;
    }"#, "012d,10,6,2k0k1k3"),
    case("nested loop labels", r#"public static function run():String {
        var s:String = "";
        outer: for (var i:int = 0; i < 3; i++) { for (var j:int = 0; j < 3; j++) { if (j == 1) continue outer; if (i == 2) break outer; s += i + "" + j; } }
        return s;
    }"#, "0010"),
    case("switch", r#"public static function run():String {
        var s:String = "";
        for (var i:int = 0; i < 5; i++) { switch (i) { case 0: s += "z"; break; case 1: case 2: s += "o"; break; case 3: s += "t"; default: s += "d"; } }
        switch ("b") { case "a": s += "A"; break; case "b": s += "B"; break; }
        return s;
    }"#, "zootddB"),
    case("arrays", r#"public static function run():String {
        var a:Array = [3, 1, 2]; a.push(5); a[a.length] = 9; a.sort(Array.NUMERIC);
        var b:Array = new Array(); b.push("x"); var c:Array = a.slice(1, 3);
        return a.join("-") + " " + a.length + " " + b[0] + " " + c + " " + a.indexOf(5) + " " + a.pop() + " " + a.shift();
    }"#, "1-2-3-5-9 5 x 2,3 3 9 1"),
    case("objects", r#"public static function run():String {
        var o:Object = {a: 1, "b": 2}; o.c = 3; o["d"] = 4; delete o.a;
        var keys:Array = []; for (var k:String in o) keys.push(k); keys.sort();
        var sum:int = 0; for each (var v:int in o) sum += v;
        return keys.join(",") + " " + sum + " " + ("b" in o) + " " + ("a" in o) + " " + o.hasOwnProperty("c");
    }"#, "b,c,d 9 true false true"),
    case("vectors", r#"public static function run():String {
        var v:Vector.<Number> = new Vector.<Number>(); v.push(1.5); v.push(2); v[2] = 3;
        var w:Vector.<String> = new <String>["p", "q"];
        var t:Number = 0; for each (var x:Number in v) t += x;
        return v.length + " " + t + " " + w.join("") + " " + w[1];
    }"#, "3 6.5 pq q"),
    case("closures capture", r#"public static function run():String {
        var n:int = 1; var add:Function = function(k:int):int { n += k; return n; };
        add(2); add(3);
        function twice(f:Function, x:int):int { return f(f(x)); }
        var fs:Array = []; for (var i:int = 0; i < 3; i++) { fs.push(function():int { return i; }); }
        return n + " " + twice(function(x:int):int { return x * 3; }, 2) + " " + fs[0]();
    }"#, "6 18 3"),
    case("default and rest params", r#"
        private static function f(a:int, b:int = 10, ...rest):String { return a + "," + b + "," + rest.length; }
        public static function run():String { return f(1) + " " + f(1, 2) + " " + f(1, 2, 3, 4); }"#, "1,10,0 1,2,0 1,2,2"),
    case("statics", r#"
        public static const K:int = 7; private static var count:int = 0; static var list:Array = [K, K * 2];
        private static function bump():int { return ++count; }
        public static function run():String { bump(); bump(); return K + " " + count + " " + list; }"#, "7 2 7,14"),
    with("instances and inheritance", r#"public static function run():String {
            var a:Animal = new Animal("rex"); var d:Animal = new Dog("fido");
            return a.speak() + " " + d.speak() + " " + d.name + " " + (d is Dog) + " " + (a is Dog) + " " + ((d as Dog) != null) + " " + Dog(d).legs;
        }"#, r#"package {
        public class Animal {
            public var name:String; protected var sound:String = "...";
            public function Animal(n:String) { name = n; }
            public function speak():String { return name + " says " + sound; }
        }
    }
    package {
        public class Dog extends Animal {
            public var legs:int = 4;
            public function Dog(n:String) { super(n); sound = "woof"; }
            override public function speak():String { return super.speak() + "!"; }
        }
    }"#, "rex says ... fido says woof! fido true false true 4"),
    with("getters setters", r#"public static function run():String {
            var b:Box = new Box(); b.size = 4; b.size += 1; return b.size + " " + b.area + " " + b.sets;
        }"#, r#"package {
        public class Box {
            private var _s:Number = 0; public var sets:int = 0;
            public function get size():Number { return _s; }
            public function set size(v:Number):void { _s = v; sets++; }
            public function get area():Number { return _s * _s; }
        }
    }"#, "5 25 2"),
    with("method closures keep this", r#"public static function run():String {
            var c:Counter = new Counter(); var f:Function = c.inc; f(); f(); return String(c.n);
        }"#, r#"package { public class Counter { public var n:int = 0; public function inc():void { n++; } } }"#, "2"),
    case("increments on places", r#"public static function run():String {
        var a:Array = [1, 2]; var o:Object = {x: 5};
        a[0]++; ++a[1]; o.x--; o.x *= 3; a[1] += 10; var y:int = o.x++;
        return a + " " + o.x + " " + y;
    }"#, "2,13 13 12"),
    case("try catch throw", r#"public static function run():String {
        var s:String = "";
        try { throw new Error("boom"); } catch (e:Error) { s += e.message; }
        try { var o:Object = null; o.x = 1; } catch (e:TypeError) { s += " type"; } catch (e:*) { s += " other"; }
        try { s += " t"; } catch (e:*) { s += " no"; }
        try { throw "str"; } catch (e:String) { s += " " + e; }
        return s;
    }"#, "boom type t str"),
    case("strings", r#"public static function run():String {
        var s:String = "Hello, World";
        return s.length + " " + s.charAt(1) + " " + s.toUpperCase() + " " + s.indexOf("o") + " " + s.substr(7, 3) + " " + s.split(", ").length + " " + String(12) + " " + s.charCodeAt(0) + " " + String.fromCharCode(65);
    }"#, "12 e HELLO, WORLD 4 Wor 2 12 72 A"),
    case("numbers", r#"public static function run():String {
        var n:Number = 3.14159;
        return n.toFixed(2) + " " + Math.round(2.5) + " " + Math.floor(-1.5) + " " + Math.max(1, 5, 3) + " " + Math.abs(-2) + " " + parseInt("42px") + " " + parseFloat("1.5") + " " + isNaN(NaN) + " " + (1 / 0) + " " + int("0x10") + " " + Number("") + " " + (0.1 + 0.2 == 0.3);
    }"#, "3.14 3 -2 5 2 42 1.5 true Infinity 16 0 false"),
    case("flash classes", r#"public static function run():String {
        var p:Point = new Point(3, 4); var m:Matrix = new Matrix(); m.translate(10, 0); var q:Point = m.transformPoint(p);
        var sp:Sprite = new Sprite(); sp.graphics.beginFill(0xFF0000); sp.graphics.drawRect(0, 0, 10, 20); sp.graphics.endFill();
        var c:Sprite = new Sprite(); sp.addChild(c); c.x = 5;
        sp.transform.colorTransform = new ColorTransform(1, 0.5, 0.5, 1);
        sp.filters = [new GlowFilter(0xFFFFFF)];
        return p.length + " " + q.x + " " + sp.width + "x" + sp.height + " " + sp.numChildren + " " + (c.parent == sp) + " " + sp.filters.length;
    }"#, "5 13 10x20 1 true 1"),
    case("a uint named in a loop", r#"public static function run():String {
        var s:String = "";
        for (var i:int = 0; i < 3; i++) { var u:uint = i * 2; var n:uint; if (i == 1) n = 7; s += u + ":" + n + " "; }
        return s;
    }"#, "0:0 2:7 4:7 "),
    case("a name written twice in a record", r#"public static function run():String {
        var o:Object = {a: 1, b: 2, a: 3};
        return o.a + " " + o.b;
    }"#, "1 2"),
];

#[test]
fn cases_give_what_the_player_gives() { check(); }

pub fn check() {
    let mut sources = vec![];
    let mut classes = vec![];
    for (i, c) in CASES.iter().enumerate() {
        let class = format!("Case{i}");
        let mut add = |text: String| sources.push(as3c::Source { path: format!("{class} ({}).as", c.name), text });
        add(format!("package {{\n import flash.geom.*; import flash.display.*; import flash.filters.*;\n public class {class} {{\n{}\n}}\n}}\n", c.body));
        if !c.extra.is_empty() { add(c.extra.to_string()); }
        classes.push(class);
    }
    let got = common::run_sources(&sources, &classes);
    assert_eq!(got.len(), CASES.len());
    let bad: Vec<String> = CASES.iter().zip(&got).filter(|(c, g)| g.as_deref() != Ok(c.want)).map(|(c, g)| format!("{}: got {g:?}, want {:?}", c.name, c.want)).collect();
    assert!(bad.is_empty(), "{} of {} cases wrong:\n{}", bad.len(), CASES.len(), bad.join("\n"));
}

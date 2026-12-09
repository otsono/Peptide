//! source compiled into a block that already has code: a class the block has takes the members
//! the source states and keeps the rest, private ones included. checked on SSF2's own runtime.

use as3c::{compile, compile_into, Source};

fn src(path: &str, text: &str) -> Source { Source { path: path.into(), text: text.into() } }

/// the package as it shipped: a base, a class with private state, and a subclass of it
const SHIPPED: &str = r#"package game {
    public class Base {
        public function Base() {}
        public function hello():String { return "base"; }
    }
}
"#;
const FIGHTER: &str = r#"package game {
    public class Fighter extends Base {
        private var hp:int = 10;
        protected var speed:Number = 2;
        public static const NAME:String = "old";
        public function Fighter() { super(); hp = 12; }
        private function hit(n:int):void { hp -= n; }
        public function attack():String { hit(1); return "attack " + hp; }
        override public function hello():String { return "fighter " + super.hello(); }
        public function stats():String { return NAME + " " + speed; }
    }
}
"#;
const SUB: &str = r#"package game {
    public class Heavy extends Fighter {
        public function Heavy() { super(); }
        override public function attack():String { return "heavy " + super.attack(); }
    }
}
"#;

/// the edit: one method changed, using a private field and a private method the package's class
/// already has and one it does not; a new static, a constant's value changed
const EDIT: &str = r#"package game {
    public class Fighter extends Base {
        private var hp:int;
        public static const NAME:String = "new";
        public function attack():String { hit(2); return "attack " + hp + " " + twice(hp); }
        private function twice(n:int):int { return n * 2; }
        public static function made():String { return "made"; }
    }
}
"#;

#[cfg(target_os = "macos")]
const CASE: &str = r#"package {
    import game.*;
    public class Case {
        public static function run():String {
            var f:Fighter = new Fighter();
            var h:Heavy = new Heavy();
            return [f.attack(), f.hello(), f.stats(), Fighter.made(), h.attack()].join("|");
        }
    }
}
"#;

#[test]
fn a_class_the_block_has_takes_the_members_the_source_states() {
    let shipped = compile(&[src("Base.as", SHIPPED), src("Fighter.as", FIGHTER), src("Heavy.as", SUB)]).unwrap();
    let classes = shipped.instances.len();
    let (abc, changed) = compile_into(shipped, &[src("Fighter.as", EDIT)]).unwrap();
    assert_eq!(abc.instances.len(), classes, "no class added");
    assert_eq!(changed.replaced, vec!["game.Fighter.attack", "game.Fighter.NAME"]);
    assert_eq!(changed.added, vec!["game.Fighter.twice", "game.Fighter.made"]);

    // the game's runtime only runs on macos; elsewhere the compile is checked and the run skipped
    #[cfg(target_os = "macos")]
    {
        let Some(ran) = as3c::air::run_built(&["Case".to_string()], |harness| {
            let (abc, _) = compile_into(abc, &[src("Case.as", CASE), harness]).map_err(|e| e.join("\n"))?;
            Ok(ssf2_converter::abc_codec::write(&abc))
        }) else {
            eprintln!("skipped: no SSF2 app to run it in");
            return;
        };
        let got = ran.expect("the movie ran").remove(0).expect("the case did not throw");
        // (the constructor is still the package's: hp starts at 12; the static constant reads the new value)
        assert_eq!(got, "attack 10 20|fighter base|new 2|made|heavy attack 10 20");
    }
}

#[test]
fn what_cannot_go_into_a_class_the_block_has_is_an_error() {
    let shipped = compile(&[src("Base.as", SHIPPED), src("Fighter.as", FIGHTER)]).unwrap();
    let bad = r#"package game { public class Fighter extends Base { private var list:Array = []; } }"#;
    let err = compile_into(shipped, &[src("Fighter.as", bad)]).unwrap_err().join("\n");
    assert!(err.contains("needs the constructor"), "{err}");
}

#[test]
fn a_replaced_method_keeps_the_signature_it_had() {
    let shipped = compile(&[src("Base.as", SHIPPED), src("Fighter.as", FIGHTER)]).unwrap();
    let bad = r#"package game { public class Fighter extends Base { public function attack(n:int):String { return ""; } } }"#;
    let err = compile_into(shipped.clone(), &[src("Fighter.as", bad)]).unwrap_err().join("\n");
    assert!(err.contains("takes 0 parameter(s)"), "{err}");
    let bad = r#"package game { public class Fighter extends Base { public function attack():int { return 1; } } }"#;
    let err = compile_into(shipped, &[src("Fighter.as", bad)]).unwrap_err().join("\n");
    assert!(err.contains("gives back String"), "{err}");
}

#[test]
fn a_method_that_gives_back_anything_can_be_replaced_by_one_that_gives_back_nothing() {
    let shipped = r#"package game { public class Loose { public function Loose() {} public function step() { } } }"#;
    let shipped = compile(&[src("Loose.as", shipped)]).unwrap();
    let edit = r#"package game { public class Loose { public function step():void { } } }"#;
    let (_, changed) = compile_into(shipped.clone(), &[src("Loose.as", edit)]).unwrap();
    assert_eq!(changed.replaced, vec!["game.Loose.step"]);
    // (the other way round is still refused: something stated can't stand in for nothing)
    let edit = r#"package game { public class Loose { public function step():int { return 1; } } }"#;
    assert!(compile_into(shipped, &[src("Loose.as", edit)]).is_err());
}

#[test]
fn a_package_takes_the_change_in_its_own_code_block_and_new_classes_in_one_of_their_own() {
    let shipped = ssf2_converter::abc_codec::write(&compile(&[src("Base.as", SHIPPED), src("Fighter.as", FIGHTER)]).unwrap());
    let swf = as3c::movie(&shipped, "game.Fighter", 29).unwrap();
    let blocks = |swf: &[u8]| -> Vec<ssf2_converter::abc_codec::Abc> {
        let buf = swf::decompress_swf(swf).unwrap();
        swf::parse_swf(&buf).unwrap().tags.iter().filter_map(|t| match t { swf::Tag::DoAbc2(a) => Some(ssf2_converter::abc_codec::parse(a.data).unwrap()), _ => None }).collect()
    };
    let (out, changed) = as3c::into_package(&swf, &[src("Fighter.as", EDIT)]).unwrap();
    assert_eq!(changed.added, vec!["game.Fighter.twice", "game.Fighter.made"]);
    let got = blocks(&out);
    assert_eq!(got.len(), 1, "changed in place");
    let f = got[0].find_class_by_name("game.Fighter").unwrap();
    assert!(got[0].instances[f].traits.iter().any(|t| got[0].multiname_local(t.name).as_deref() == Some("twice")));
    let (out, changed) = as3c::into_package(&swf, &[src("Extra.as", "package game { public class Extra { public function Extra() {} } }")]).unwrap();
    assert_eq!(changed.classes, vec!["game.Extra"]);
    assert_eq!(blocks(&out).len(), 2, "a block of its own");
}

const HEAVY: &str = r#"package game {
    public class Heavy extends Fighter {
        public function Heavy() { super(); }
        public function fast():int { return 2; }
    }
}
"#;

fn refused(edit: &[(&str, &str)]) -> String {
    let shipped = compile(&[src("Base.as", SHIPPED), src("Fighter.as", FIGHTER), src("Heavy.as", HEAVY)]).unwrap();
    let edits: Vec<Source> = edit.iter().map(|(p, t)| src(p, t)).collect();
    match compile_into(shipped, &edits) { Ok(_) => panic!("taken: {edit:?}"), Err(e) => e.join("\n") }
}

#[test]
fn what_cannot_go_in_is_refused_with_the_reason() {
    let class = |body: &str| format!("package game {{ public class Fighter extends Base {{ {body} }} }}");
    let cases: &[(&str, &str)] = &[
        // a member the class has as another kind
        ("public function hp():int { return 1; }", "another kind of member"),
        ("public function get attack():String { return \"\"; }", "another kind of member"),
        ("public var attack:String;", "another kind of member"),
        // a constructor called as the package calls it
        ("public function Fighter(a:int) { super(); }", "constructor: the package's takes 0"),
        // a method a class under it has already
        ("public function fast():int { return 1; }", "Heavy under it has a fast"),
        // a field computed with no constructor to compute it in
        ("private var list:Array = [];", "needs the constructor"),
    ];
    for (body, want) in cases {
        let err = refused(&[("Fighter.as", &class(body))]);
        assert!(err.contains(want), "{body}: {err}");
    }
    let one = class("public function stats():String { return \"a\"; }");
    let err = refused(&[("A.as", &one), ("B.as", &one)]);
    assert!(err.contains("more than one file"), "{err}");
    let err = refused(&[("Broken.as", "package game { public class Fighter extends Base { public function attack():String { return ; ")]);
    assert!(err.contains("Broken.as:1"), "{err}");
}

#[test]
fn an_added_override_takes_the_signature_of_what_it_overrides() {
    let shipped = compile(&[src("Base.as", SHIPPED), src("Fighter.as", FIGHTER), src("Heavy.as", HEAVY)]).unwrap();
    let bad = "package game { public class Heavy extends Fighter { override public function hello():int { return 1; } } }";
    let err = compile_into(shipped.clone(), &[src("Heavy.as", bad)]).unwrap_err().join("\n");
    assert!(err.contains("Heavy.hello: gives back String"), "{err}");
    // (a type left out is the overridden one's)
    let fine = "package game { public class Heavy extends Fighter { override public function hello() { return \"h\"; } } }";
    let (abc, _) = compile_into(shipped, &[src("Heavy.as", fine)]).unwrap();
    let ret = abc.methods.iter().rev().find(|m| m.return_type != 0).map(|m| abc.multiname_qualified(m.return_type));
    assert!(ret.is_some());
}

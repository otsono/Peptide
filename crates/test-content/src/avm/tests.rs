//! that the machine refuses what the player refuses, and says what it does not know. what it answers for code
//! that is right is held to the player's own answers in as3c's tests

use super::*;
use as3c::Source;

fn block(text: &str) -> Abc { as3c::compile(&[Source { path: "Odd.as".into(), text: text.into() }]).unwrap_or_else(|e| panic!("{}", e.join("\n"))) }
fn odd() -> Abc { block("package { public class Odd { public var n:int = 0; public function look():* { return null; } public static function run():String { return \"\" + new Odd().look(); } } }") }

/// `look`'s code by hand, with what it declares: what it gives back, or why it is refused
fn by_hand(stack: u32, locals: u32, text: &str) -> Result<String, String> {
    let mut abc = odd();
    write_code(&mut abc, "Odd", "look", stack, locals, text);
    ran(&abc)
}
fn ran(abc: &Abc) -> Result<String, String> { run(&codec::write(abc), &["Odd".into()])?.remove(0) }
fn look(abc: &mut Abc) -> &mut codec::MethodBody {
    let at = abc.instances[abc.find_class_by_name("Odd").unwrap()].traits.iter().find_map(|t| match t.data { TraitKindData::Method { method, .. } => Some(method), _ => None }).unwrap();
    abc.bodies.iter_mut().find(|b| b.method == at).unwrap()
}
fn raw(bytes: &[u8]) -> Result<String, String> { let mut abc = odd(); let b = look(&mut abc); b.code = bytes.to_vec(); (b.max_stack, b.local_count) = (4, 1); ran(&abc) }

#[track_caller]
fn refused(got: Result<String, String>, why: &str) { let e = got.expect_err("it was taken"); assert!(e.contains(why), "{e}\nwanted: {why}"); }

#[test]
fn code_that_holds_together_runs() {
    assert_eq!(by_hand(2, 1, "pushbyte 4\npushbyte 5\nadd\nreturnvalue").unwrap(), "9");
    assert_eq!(by_hand(2, 2, "pushbyte 0\nsetlocal1\njump t\nr:\nlabel\ninclocal_i 1\nt:\ngetlocal1\npushbyte 7\niflt r\ngetlocal1\nreturnvalue").unwrap(), "7");
    // (what is never reached is read, and not followed)
    assert_eq!(by_hand(1, 1, "pushbyte 1\nreturnvalue\npop").unwrap(), "1");
}

#[test]
fn code_that_does_not_is_refused() {
    for (stack, locals, text, why) in [
        (1, 1, "pop\nreturnvoid", "at byte 0 (POP): takes 1 from a stack of 0"),
        (1, 1, "pushnull\npushnull\nreturnvalue", "the stack is 2 deep, and it declares 1"),
        (2, 1, "pushtrue\niffalse b\npushnull\nb:\nreturnvoid", "the stack is 0 deep one way and 1 another"),
        (2, 2, "pushbyte 1\nsetlocal1\npushtrue\niffalse b\npushstring x\nsetlocal1\nb:\ngetlocal1\nreturnvalue", "register 1 is Int one way and Text another"),
        (1, 1, "getlocal 1\nreturnvalue", "register 1 of 1"),
        (1, 1, "getlocal3\nreturnvalue", "register 3 of 1"),
        (1, 1, "a:\npushtrue\niffalse a\nreturnvoid", "goes back to byte 0, which is no label"),
        (1, 1, "pushnull\npop", "its code runs off its end"),
        (1, 1, "popscope\nreturnvoid", "no scope is open"),
        (1, 1, "getlocal0\npushscope\npushtrue\niffalse b\ngetlocal0\npushscope\nb:\nreturnvoid", "2 scopes are open, and it declares 1"),
        (1, 1, "getscopeobject 0\nreturnvalue", "scope 0 of 0"),
        (1, 1, "pushnull\npushscope\nreturnvoid", "null as a scope"),
        (1, 1, "newactivation\nreturnvalue", "not marked as having one"),
        (2, 3, "pushnull\nsetlocal1\npushnull\nsetlocal2\nhasnext2 1 2\nreturnvalue", "its place is in a register that is Null"),
    ] { refused(by_hand(stack, locals, text), why); }
    refused(raw(&[]), "it has no code");
    refused(raw(&[0xFE, 0x47]), "at byte 0: 0xfe is not an instruction this machine runs");
    refused(raw(&[0x24]), "the code ends inside an instruction");
    refused(raw(&[0x2C, 0xFF, 0x7F, 0x48]), "string 16383 of");
    refused(raw(&[0x60, 0x00, 0x48]), "name 0 of");
    // (into a string's operand)
    refused(raw(&[0x10, 0x01, 0, 0, 0x24, 0x02, 0x48]), "goes to byte 5, where no instruction starts");
    refused(raw(&[0x10, 0x40, 0, 0, 0x47]), "goes to byte 68, where no instruction starts");
    // more scopes than it says it opens
    let mut abc = odd();
    write_code(&mut abc, "Odd", "look", 1, 1, "getlocal0\npushscope\nreturnvoid");
    let b = look(&mut abc); b.max_scope_depth = b.init_scope_depth;
    refused(ran(&abc), "1 scopes are open, and it declares 0");
    // open one way and not another
    let mut abc = odd();
    write_code(&mut abc, "Odd", "look", 1, 1, "pushtrue\niffalse b\ngetlocal0\npushscope\nb:\nreturnvoid");
    refused(ran(&abc), "0 scopes are open one way and 1 another");
    // a handler that names no instruction, and one before what it covers
    for (from, to, target, why) in [(0, 1, 2, "handler 0 names byte 1"), (2, 3, 0, "handler 0 covers bytes 2 to 3 and is at 0")] {
        let mut abc = odd();
        write_code(&mut abc, "Odd", "look", 1, 1, "pushbyte 1\nreturnvalue");
        look(&mut abc).exceptions = vec![codec::Exception { from, to, target, exc_type: 0, var_name: 0 }];
        refused(ran(&abc), why);
    }
}

/// a class that does not go with the one it is built on, made from one that does
#[test]
fn a_class_that_does_not_fit_is_refused() {
    let two = |a: &str, b: &str| as3c::compile(&[("Base", a), ("Odd", b)].map(|(n, t)| Source { path: format!("{n}.as"), text: format!("package {{ {t} }}") })).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let fits = || two("public class Base { public function go(a:int):int { return a; } }", "public class Odd extends Base { override public function go(a:int):int { return super.go(a) + 1; } public static function run():String { return \"\" + new Odd().go(2); } }");
    assert_eq!(ran(&fits()).unwrap(), "3");
    let at = |abc: &Abc| { let i = abc.find_class_by_name("Odd").unwrap(); let t = abc.instances[i].traits.iter().position(|t| matches!(t.data, TraitKindData::Method { .. })).unwrap(); let TraitKindData::Method { method, .. } = abc.instances[i].traits[t].data else { unreachable!() }; (i, t, method as usize) };
    let mut abc = fits();
    let (i, t, _) = at(&abc);
    abc.instances[i].traits[t].kind_byte &= !0x20;
    refused(ran(&abc), "it is not marked as one");
    let mut abc = fits();
    let (_, _, m) = at(&abc);
    abc.methods[m].param_types.clear();
    refused(ran(&abc), "illegal override");
    let mut abc = fits();
    let base = abc.find_class_by_name("Base").unwrap();
    abc.instances[base].flags |= 0x02;
    refused(ran(&abc), "Base, which is final");
    // a function made in place has no class above it
    let mut abc = block("package { public class Odd { public static function run():String { var f:Function = function():* { return 1; }; return \"\" + f(); } } }");
    assert_eq!(ran(&abc).unwrap(), "1");
    let named: std::collections::HashSet<u32> = abc.instances.iter().flat_map(|x| &x.traits).chain(abc.classes.iter().flat_map(|c| &c.traits)).filter_map(|t| match t.data { TraitKindData::Method { method, .. } => Some(method), _ => None })
        .chain(abc.instances.iter().map(|x| x.iinit)).chain(abc.classes.iter().map(|c| c.cinit)).chain(abc.scripts.iter().map(|s| s.init)).collect();
    let f = abc.bodies.iter_mut().find(|b| !named.contains(&b.method)).unwrap();
    (f.code, f.max_stack) = (vec![0xD0, 0x49, 0x00, 0x47], 2);
    refused(ran(&abc), "uses super, and it is no class's");
}

#[test]
fn what_goes_wrong_as_it_runs_is_the_players_error() {
    let says = |body: &str| ran(&block(&format!("package {{ public class Odd {{ public var n:int; public var kin:Odd; public function look(a:int):int {{ return a; }} public static function run():String {{ {body} }} }} }}")));
    for (body, why) in [
        ("var o:Object = null; return o.x;", "#1009"),
        ("var o:*; return o.x;", "#1010"),
        ("var o:* = \"text\"; new Odd().kin = o; return \"on\";", "#1034"),
        ("var o:* = new Odd(); return o.look();", "#1063"),
        ("var o:* = new Odd(); return o.other;", "#1069"),
        ("var o:* = new Odd(); return o.n();", "#1006"),
        ("throw \"mine\";", "mine"),
    ] { refused(says(body), why); }
    // code that never ends is said to, and cannot catch that
    let endless = codec::write(&block("package { public class Odd { public static function run():String { try { while (true) { } } catch (e:*) { } return \"on\"; } } }"));
    refused(with(|vm| { vm.load(&endless).unwrap(); vm.patience(1000); vm.call_static("Odd", "run", &[]).map(|_| String::new()) }), "it never ends");
    assert_eq!(says("try { var o:Object = null; o.x = 1; } catch (e:TypeError) { return \"caught\"; } return \"on\";").unwrap(), "caught");
}

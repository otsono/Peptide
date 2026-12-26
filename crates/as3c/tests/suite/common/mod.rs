//! where these tests run what was compiled: the test machine. `examples/air` has this module's twin, which
//! runs the same cases on the player itself.

use test_content::avm;

/// what each class's `public static function run():String` gives back or throws
pub fn run(block: &[u8], classes: &[String]) -> Vec<Result<String, String>> { avm::run(block, classes).unwrap_or_else(|e| panic!("the block is refused: {e}")) }

/// source compiled and run
pub fn run_sources(sources: &[as3c::Source], classes: &[String]) -> Vec<Result<String, String>> {
    run(&as3c::compile_bytes(sources).unwrap_or_else(|e| panic!("it does not compile: {}", e.join("\n"))), classes)
}

/// a package to load, the class in it to make (with nothing for what its constructor takes), whether to call its
/// `initialize` and (twice) its `update`, and what to tell: every public field after, or the two an edit adds
pub struct Load { pub name: String, pub swf: Vec<u8>, pub class: String, pub init: bool, pub update: bool, pub fields: bool }

/// a line for each package: `OK` and what it told, or where it stopped and the error
pub fn load(all: &[Load]) -> Vec<String> {
    all.iter().map(|l| avm::with(|vm| {
        if let Err(e) = vm.load_movie(&l.swf) { return format!("LOAD {}: {e}", l.name); }
        if let Err(e) = vm.make("Main", &[]) { return format!("LOAD Main: {e}"); }
        let none = match vm.takes(&l.class) { Ok(n) => vec![avm::Value::Null; n], Err(e) => return format!("LOAD {e}") };
        let o = match vm.make(&l.class, &none) { Ok(o) => o, Err(e) => return format!("MAKE {e}") };
        let mut said = "OK made".to_string();
        let told = |vm: &mut avm::Vm, field: &str| vm.read(&o, field).and_then(|v| vm.text(&v)).unwrap_or_else(|e| e);
        if l.init {
            said = match vm.call(&o, "initialize", &[]) { Err(e) => format!("INIT {e}"), Ok(_) if l.fields => "OK".into(), Ok(_) => format!("OK {}", told(vm, "peptideSaid")) };
            if l.update {
                said += &match vm.call(&o, "update", &[]).and_then(|_| vm.call(&o, "update", &[])) { Err(e) => format!(" UPDATE {e}"), Ok(_) if l.fields => " updated".into(), Ok(_) => format!(" ticks {}", told(vm, "peptideTicks")) };
            }
        }
        if l.fields { said += &format!(" {}", vm.fields(&o).unwrap_or_else(|e| e)); }
        said
    })).collect()
}

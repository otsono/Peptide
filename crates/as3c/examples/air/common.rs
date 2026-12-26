//! the twin of tests/suite/common for the player itself

use crate::player;
use std::time::Duration;

pub fn run(block: &[u8], classes: &[String]) -> Vec<Result<String, String>> {
    let text = player::play("PeptideTestMain", Duration::from_secs(60), |out| {
        let main = as3c::Source { path: "PeptideTestMain.as".into(), text: player::harness(out, classes) };
        vec![block.to_vec(), as3c::compile_beside(classes, &[main]).unwrap_or_else(|e| panic!("{}", e.join("\n")))]
    }).unwrap_or_else(|e| panic!("{e}"));
    let all: Vec<_> = text.split('\u{1}').take(classes.len()).map(|t| t.strip_prefix("OK ").map(str::to_string).ok_or_else(|| t.to_string())).collect();
    assert_eq!(all.len(), classes.len(), "it stopped early: {text}");
    all
}

pub fn run_sources(sources: &[as3c::Source], classes: &[String]) -> Vec<Result<String, String>> {
    run(&as3c::compile_bytes(sources).unwrap_or_else(|e| panic!("it does not compile: {}", e.join("\n"))), classes)
}

pub struct Load { pub name: String, pub swf: Vec<u8>, pub class: String, pub init: bool, pub update: bool, pub fields: bool }

pub fn load(all: &[Load]) -> Vec<String> {
    let args: Vec<usize> = all.iter().map(|l| test_content::avm::with(|vm| { vm.load_movie(&l.swf)?; vm.takes(&l.class) }).unwrap_or_else(|e| panic!("{}: {e}", l.name))).collect();
    loaded(all, &args)
}

/// each one's class made with that many arguments
pub fn loaded(all: &[Load], args: &[usize]) -> Vec<String> {
    let work = std::env::temp_dir().join(format!("peptide-air-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let list: Vec<_> = all.iter().zip(args).enumerate().map(|(n, (l, args))| {
        let file = work.join(format!("{n}.swf"));
        std::fs::write(&file, &l.swf).unwrap();
        (file.display().to_string(), l.class.clone(), *args, l.init, l.update, l.fields)
    }).collect();
    let ran = player::play("LoadMain", Duration::from_secs(120), |out| {
        vec![as3c::compile_bytes(&[as3c::Source { path: "LoadMain.as".into(), text: main_class(out, &list) }]).unwrap_or_else(|e| panic!("{}", e.join("\n")))]
    });
    let _ = std::fs::remove_dir_all(&work);
    let ran = ran.unwrap_or_else(|e| panic!("{e}"));
    let lines: Vec<String> = ran.lines().filter(|l| !l.starts_with('#')).map(|l| l.split_once('\t').map_or(l, |p| p.1).to_string()).collect();
    assert_eq!(lines.len(), all.len(), "it stopped early:\n{ran}");
    lines
}

/// loads each (file, class, constructor's parameter count, call initialize, call update, tell the fields) on its own and writes a line for it.
fn main_class(out: &std::path::Path, list: &[(String, String, usize, bool, bool, bool)]) -> String {
    let items: Vec<String> = list.iter().map(|(f, c, n, i, u, state)| format!("[\"{f}\", \"{c}\", {n}, {i}, {u}, {state}]")).collect();
    format!(r##"package {{
    import flash.display.Sprite; import flash.display.Loader; import flash.events.Event; import flash.events.IOErrorEvent; import flash.events.UncaughtErrorEvent;
    import flash.filesystem.File; import flash.filesystem.FileStream; import flash.filesystem.FileMode; import flash.utils.ByteArray;
    import flash.system.LoaderContext; import flash.system.ApplicationDomain;
    import flash.desktop.NativeApplication; import flash.utils.describeType;
    public class LoadMain extends Sprite {{
        private var list:Array; private var at:int = 0; private var loader:Loader; private var made:*; private var left:int; private var soFar:String;
        public function LoadMain() {{ list = [{}]; next(); }}
        private function next():void {{
            if (at >= list.length) {{ NativeApplication.nativeApplication.exit(0); return; }}
            var s:FileStream = new FileStream(); s.open(new File(list[at][0]), FileMode.READ);
            var bytes:ByteArray = new ByteArray(); s.readBytes(bytes); s.close();
            var ctx:LoaderContext = new LoaderContext(false, new ApplicationDomain());
            ctx.allowCodeImport = true;
            loader = new Loader();
            loader.contentLoaderInfo.addEventListener(Event.COMPLETE, done);
            loader.contentLoaderInfo.addEventListener(IOErrorEvent.IO_ERROR, failed);
            loader.uncaughtErrorEvents.addEventListener(UncaughtErrorEvent.UNCAUGHT_ERROR, quiet);
            loader.loadBytes(bytes, ctx);
        }}
        // (each line written as it is known, so a movie that stops still says how far it got)
        private function say(line:String):void {{ var o:FileStream = new FileStream(); o.open(new File("{}"), FileMode.APPEND); o.writeUTFBytes(line + "\n"); o.close(); }}
        private function quiet(e:*):void {{
            e.preventDefault();
            // (code the runtime refuses stops the load: it never completes, so that is the package's answer)
            if (String(e.error).indexOf("VerifyError") >= 0) {{ failed(e.error); return; }}
            say("#\t" + list[at][0] + " threw while loading: " + e.error);
        }}
        // every public field and its value, by name
        private function fields(o:*):String {{
            var vars:* = describeType(o).child("variable"); var all:Array = [];
            for (var i:int = 0; i < vars.length(); i++) {{ var n:String = String(vars[i].attribute("name")); var v:String; try {{ v = String(o[n]); }} catch (e:*) {{ v = "?"; }} all.push(n + "=" + v); }}
            all.sort(); return all.join(";");
        }}
        private function failed(e:*):void {{
            loader.contentLoaderInfo.removeEventListener(Event.COMPLETE, done);
            loader.uncaughtErrorEvents.removeEventListener(UncaughtErrorEvent.UNCAUGHT_ERROR, quiet);
            say(list[at][0] + "\tLOAD " + e); loader.unloadAndStop(); at++; next();
        }}
        private function done(e:*):void {{
            var item:Array = list[at]; var r:String;
            try {{
                var c:Class = Class(loader.contentLoaderInfo.applicationDomain.getDefinition(item[1]));
                var o:*;
                if (item[2] == 0) {{ o = new c(); }} else if (item[2] == 1) {{ o = new c(null); }} else {{ o = new c(null, null); }}
                r = "OK made";
                if (item[3]) {{
                    try {{ o.initialize(); r = item[5] ? "OK" : "OK " + o.peptideSaid; }} catch (e2:*) {{ r = "INIT " + e2; }}
                    if (item[4]) {{ try {{ o.update(); o.update(); r += item[5] ? " updated" : " ticks " + o.peptideTicks; }} catch (e3:*) {{ r += " UPDATE " + e3; }} }}
                }}
                // (its fields are read once it has had a few frames to fill them in)
                if (item[5]) {{ made = o; left = 4; soFar = r; addEventListener(Event.ENTER_FRAME, settle); return; }}
            }} catch (e1:*) {{ r = "MAKE " + e1; }}
            finish(r);
        }}
        private function settle(e:*):void {{ if (--left > 0) return; removeEventListener(Event.ENTER_FRAME, settle); finish(soFar + " " + fields(made)); }}
        private function finish(r:String):void {{ say(list[at][0] + "\t" + r); loader.unloadAndStop(); at++; next(); }}
    }}
}}
"##, items.join(", "), out.display())
}

//! a fighter's stats written back when the package works one out from other numbers, or does not
//! state it at all: the package is made that way first, from its own written source.

use ssf2_converter::declared_write::{read_from, write_into};

fn mario() -> Option<Vec<u8>> {
    let dir = std::env::var("SSF2_SSFS_DIR").map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ssf2-ssfs"));
    let raw = std::fs::read(dir.join("mario.ssf")).ok()?;
    ssf2_converter::ssf::decompress(&raw).ok()
}

#[test]
fn a_worked_out_stat_and_one_the_package_lacks_are_written_and_read_back() {
    let Some(swf) = mario() else { eprintln!("skipped: no mario.ssf"); return };
    let parsed = ssf2_converter::swf_parser::parse(&swf).unwrap();
    let main = parsed.abc_blocks.iter().find_map(|b| ssf2_converter::as3_source::classes(b).ok()?.into_iter().find(|c| c.name == "Main")).unwrap();
    assert!(main.text.contains("gravity: 1.3,"));
    let text = main.text.replacen("gravity: 1.3,", "gravity: 0.65 * 2,", 1);
    let (made, _) = as3c::into_package(&swf, &[as3c::Source { path: "Main.as".into(), text }]).unwrap();
    let stats = |swf: &[u8]| read_from(swf, "mario").unwrap().stats.unwrap().values;

    // read the way the code works it out
    assert_eq!(stats(&made)["gravity"], 1.3);

    let mut want = read_from(&made, "mario").unwrap();
    let values = &mut want.stats.as_mut().unwrap().values;
    values.insert("gravity".into(), 1.5);
    values.insert("jumpSpeed".into(), 20.0);
    values.insert("unstated".into(), 3.5);
    let wanted = values.clone();
    let (out, w) = write_into(&made, "mario", &want).unwrap();
    assert!(w.not_written.is_empty(), "{w:?}");
    assert_eq!(w.changed.len(), 3, "{w:?}");
    assert_eq!(stats(&out), wanted);
    // and everything else the fighter states reads as it did
    let (was, now) = (read_from(&made, "mario").unwrap(), read_from(&out, "mario").unwrap());
    assert_eq!(format!("{:?}", was.attacks.keys().collect::<Vec<_>>()), format!("{:?}", now.attacks.keys().collect::<Vec<_>>()));
}

/// the written package loads in the game's own runtime, and the method holding the stats runs
/// there (the runtime checks a method's code the first time it runs) and gives the new numbers
#[test]
#[cfg(target_os = "macos")]
fn a_written_stat_runs_in_the_game_runtime() {
    let Some(swf) = mario() else { eprintln!("skipped: no mario.ssf"); return };
    let parsed = ssf2_converter::swf_parser::parse(&swf).unwrap();
    let main = parsed.abc_blocks.iter().find_map(|b| ssf2_converter::as3_source::classes(b).ok()?.into_iter().find(|c| c.name == "Main")).unwrap();
    // the method whose object holds the stats: the last one opened before them
    let head = &main.text[..main.text.find("gravity: 1.3,").unwrap()];
    let from = head.rfind("function ").unwrap() + "function ".len();
    let method = head[from..].split('(').next().unwrap().trim().to_string();
    let text = main.text.replacen("gravity: 1.3,", "gravity: 0.65 * 2,", 1);
    let (made, _) = as3c::into_package(&swf, &[as3c::Source { path: "Main.as".into(), text }]).unwrap();
    let mut want = read_from(&made, "mario").unwrap();
    let values = &mut want.stats.as_mut().unwrap().values;
    values.insert("gravity".into(), 1.5);
    values.insert("unstated".into(), 3.5);
    let (out, _) = write_into(&made, "mario", &want).unwrap();
    let work = std::env::temp_dir().join(format!("peptide-stats-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("mario.swf");
    std::fs::write(&file, &out).unwrap();
    let movie = |out: &std::path::Path| format!(r##"package {{
    import flash.display.Sprite; import flash.display.Loader; import flash.events.Event; import flash.events.UncaughtErrorEvent;
    import flash.filesystem.File; import flash.filesystem.FileStream; import flash.filesystem.FileMode; import flash.utils.ByteArray;
    import flash.system.LoaderContext; import flash.system.ApplicationDomain; import flash.desktop.NativeApplication;
    public class LoadStats extends Sprite {{
        private var loader:Loader;
        public function LoadStats() {{
            var s:FileStream = new FileStream(); s.open(new File("{file}"), FileMode.READ);
            var bytes:ByteArray = new ByteArray(); s.readBytes(bytes); s.close();
            var ctx:LoaderContext = new LoaderContext(false, new ApplicationDomain()); ctx.allowCodeImport = true;
            loader = new Loader();
            loader.contentLoaderInfo.addEventListener(Event.COMPLETE, done);
            loader.uncaughtErrorEvents.addEventListener(UncaughtErrorEvent.UNCAUGHT_ERROR, function(e:*):void {{ e.preventDefault(); }});
            loader.loadBytes(bytes, ctx);
        }}
        private function say(line:String):void {{ var o:FileStream = new FileStream(); o.open(new File("{out}"), FileMode.APPEND); o.writeUTFBytes(line); o.close(); NativeApplication.nativeApplication.exit(0); }}
        // the object that states the stats, wherever the method's answer keeps it
        private function holding(o:*, deep:int):* {{
            if (o == null || typeof o != "object" || deep > 4) return null;
            if (o.hasOwnProperty("gravity")) return o;
            for (var k:String in o) {{ var f:* = holding(o[k], deep + 1); if (f) return f; }}
            return null;
        }}
        private function done(e:*):void {{
            try {{
                var c:Class = Class(loader.contentLoaderInfo.applicationDomain.getDefinition("Main"));
                var stats:* = holding(new c().{method}(), 0);
                say(stats ? "gravity=" + stats.gravity + " unstated=" + stats.unstated : "no object holds gravity");
            }} catch (x:*) {{ say("THREW " + x); }}
        }}
    }}
}}
"##, file = file.display(), out = out.display());
    let ran = as3c::air::run_movie("LoadStats", std::time::Duration::from_secs(60), |out| {
        as3c::compile_bytes(&[as3c::Source { path: "LoadStats.as".into(), text: movie(out) }]).map_err(|e| e.join("\n"))
    });
    let _ = std::fs::remove_dir_all(&work);
    let Some(ran) = ran else { eprintln!("skipped: no SSF2 app to run it in"); return };
    assert_eq!(ran.expect("the movie ran"), "gravity=1.5 unstated=3.5");
}

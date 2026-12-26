//! real packages changed, loaded and run on the player itself

use crate::air::{loaded, Load};
use crate::files::{each_file, stem, unpacked, Files, Said};
use crate::transplant_packages::{edit, target_of, Target};
use as3c::Source;
use ssf2_converter::{abc_codec, as3_source, swf_parser};
use std::path::PathBuf;
use std::time::Duration;

/// the api's classes a package is built on, and how many of the game's are, at least
const BASES: [(&str, usize); 2] = [("SSF2Character", 40), ("SSF2Stage", 100)];

struct Real { path: PathBuf, target: Target, args: usize }

fn targets(files: &Files) -> (Vec<Real>, Vec<String>) {
    let (found, mut wrong) = each_file(&files.game(), |p, _| {
        let swf = unpacked(p);
        BASES.iter().filter_map(|(base, _)| target_of(&swf, base)).map(|target| {
            let abc = abc_codec::parse(&swf_parser::parse(&swf).unwrap().abc_blocks[target.block]).unwrap();
            let inst = abc.instances.iter().find(|i| abc.multiname_qualified(i.name).as_deref() == Some(&target.class)).unwrap();
            Real { path: p.into(), args: abc.methods[inst.iinit as usize].param_types.len(), target }
        }).collect::<Vec<_>>()
    });
    let found: Vec<Real> = found.into_iter().flatten().collect();
    for (base, least) in BASES {
        let n = found.iter().filter(|r| r.target.base == base).count();
        if n < least { wrong.push(format!("only {n} packages built on {base}")) }
    }
    (found, wrong)
}

/// every one as shipped and as `change` makes it, run beside each other; `check` says what is wrong with the two answers
fn pairs(files: &Files, what: &str, change: impl Fn(&Real, &[u8], &mut Vec<String>) -> Vec<u8> + Sync, load: impl Fn(&Real, bool, Vec<u8>) -> Load + Sync, check: impl Fn(&Real, &str, &str) -> Option<String>) -> Said {
    let (all, mut wrong) = targets(files);
    let mut made = 0;
    // (so many at a time, or all their movies would be held at once)
    for some in all.chunks(24) {
        let (loads, bad) = crate::files::each(some, |r| format!("{} {}", stem(&r.path), r.target.class), |r, wrong| {
            let swf = unpacked(&r.path);
            let changed = change(r, &swf, wrong);
            (r, [load(r, false, swf), load(r, true, changed)])
        });
        wrong.extend(bad);
        let (some, loads): (Vec<_>, Vec<_>) = loads.into_iter().unzip();
        let loads: Vec<Load> = loads.into_iter().flatten().collect();
        let args: Vec<usize> = some.iter().flat_map(|r| [r.args; 2]).collect();
        for (r, said) in some.iter().zip(loaded(&loads, &args).chunks(2)) {
            // (its own start may want the match it is not in)
            made += (said[0].starts_with("OK") || said[0].starts_with("INIT")) as usize;
            if let Some(w) = check(r, &said[0], &said[1]) { wrong.push(format!("{} {}: {w}", stem(&r.path), r.target.class)) }
        }
    }
    if made * 2 < all.len() { wrong.push(format!("only {made} could be made at all")) }
    Said { counts: format!("{} packages {what} on the player, {made} of them made outside the game", all.len()), wrong }
}

/// a change put into each package's own class runs, and nothing else about it changes
pub fn changed(files: &Files) -> Said {
    pairs(files, "changed and run",
        |r, swf, wrong| {
            let t = &r.target;
            let (out, changed) = as3c::into_package(swf, &[edit(t)]).unwrap_or_else(|e| panic!("{e:#}"));
            // (a field given a value is one its class's own start has to give it)
            let n = changed.replaced.iter().filter(|n| !n.ends_with(".constructor")).count();
            if n != t.has_init as usize + t.has_update as usize { wrong.push(format!("replaced {:?}", changed.replaced)) }
            out
        },
        |r, changed, swf| Load { name: String::new(), swf, class: r.target.class.clone(), init: changed, update: changed && r.target.has_update, fields: false },
        |r, shipped, changed| {
            // (one that can't be made outside the game has to fail in the same way once changed)
            if shipped != "OK made" { return (!changed.starts_with(&shipped[..4.min(shipped.len())])).then(|| format!("shipped {shipped}, changed {changed}")) }
            let want = format!("OK ran 42 {}{}", if r.target.private.is_some() { "true" } else { "no private field" }, if r.target.has_update { " ticks 2" } else { "" });
            (changed != want).then(|| format!("{changed}, not {want}"))
        })
}

/// each package's own class, written out as source and compiled back in its place, runs to the same end
pub fn written(files: &Files) -> Said {
    pairs(files, "run from their written source",
        |r, swf, _| {
            let block = &swf_parser::parse(swf).unwrap().abc_blocks[r.target.block];
            let text = as3_source::classes(block).unwrap().into_iter().find(|c| c.name == r.target.class).unwrap().text;
            as3c::into_package(swf, &[Source { path: format!("{}.as", r.target.class), text }]).unwrap_or_else(|e| panic!("{e:#}")).0
        },
        |r, _, swf| Load { name: String::new(), swf, class: r.target.class.clone(), init: r.target.has_init, update: r.target.has_update, fields: true },
        |_, shipped, written| (shipped != written).then(|| format!("\n  shipped {shipped}\n  written {written}")))
}

/// three stats as the player gets them from a fighter's package, by the method that states them
pub fn told(swf: &[u8], method: &str) -> String {
    let dir = crate::files::temp();
    let file = dir.path().join("fighter.swf");
    std::fs::write(&file, swf).unwrap();
    crate::player::play("Teller", Duration::from_secs(60), |out| {
        let text = format!(r##"package {{
    import flash.display.Sprite; import flash.display.Loader; import flash.events.Event; import flash.events.UncaughtErrorEvent;
    import flash.filesystem.File; import flash.filesystem.FileStream; import flash.filesystem.FileMode; import flash.utils.ByteArray;
    import flash.system.LoaderContext; import flash.system.ApplicationDomain; import flash.desktop.NativeApplication;
    public class Teller extends Sprite {{
        private var loader:Loader = new Loader();
        public function Teller() {{
            var s:FileStream = new FileStream(); s.open(new File("{file}"), FileMode.READ);
            var bytes:ByteArray = new ByteArray(); s.readBytes(bytes); s.close();
            var ctx:LoaderContext = new LoaderContext(false, new ApplicationDomain()); ctx.allowCodeImport = true;
            loader.contentLoaderInfo.addEventListener(Event.COMPLETE, done);
            loader.uncaughtErrorEvents.addEventListener(UncaughtErrorEvent.UNCAUGHT_ERROR, function(e:*):void {{ e.preventDefault(); }});
            loader.loadBytes(bytes, ctx);
        }}
        private function say(line:String):void {{ var o:FileStream = new FileStream(); o.open(new File("{out}"), FileMode.WRITE); o.writeUTFBytes(line); o.close(); NativeApplication.nativeApplication.exit(0); }}
        // the object that states them, wherever the method's answer keeps it
        private function holding(o:*, deep:int):* {{
            if (o == null || typeof o != "object" || deep > 4) return null;
            if (o.hasOwnProperty("gravity")) return o;
            for (var k:String in o) {{ var f:* = holding(o[k], deep + 1); if (f) return f; }}
            return null;
        }}
        private function done(e:*):void {{
            try {{
                var c:Class = Class(loader.contentLoaderInfo.applicationDomain.getDefinition("Main"));
                var o:* = holding(new c().{method}(), 0);
                say("gravity=" + o.gravity + " jumpSpeed=" + o.jumpSpeed + " unstated=" + o.unstated);
            }} catch (x:*) {{ say("THREW " + x); }}
        }}
    }}
}}
"##, file = file.display(), out = out.display());
        vec![as3c::compile_bytes(&[Source { path: "Teller.as".into(), text }]).unwrap_or_else(|e| panic!("{}", e.join("\n")))]
    }).unwrap_or_else(|e| panic!("{e}"))
}

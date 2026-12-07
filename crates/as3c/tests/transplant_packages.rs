//! a file's change put into the fighter class, and the stage class, of every package of the installed
//! game: each package, as shipped and as changed, is loaded on the game's own runtime, its class made
//! and the changed `initialize` called (and `update`, twice, where the class has one). the change
//! replaces `initialize` where the class has one and adds an override of it where it has not,
//! replaces `update`, adds fields and a private method, and reads a private field of the class's own.
//! skips without the game.
#![cfg(target_os = "macos")]

use as3c::Source;
use ssf2_converter::abc_codec::{self, Multiname, TraitKindData};
use std::time::Duration;

struct Target { file: String, class: String, base: String, args: usize, has_init: bool, has_update: bool, private: Option<String> }

fn ident(s: &str) -> bool { s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') }

fn target_of(abc: &abc_codec::Abc, file: &str, base: &str) -> Option<Target> {
    let inst = abc.instances.iter().find(|i| abc.multiname_local(i.super_name).as_deref() == Some(base))?;
    let class = abc.multiname_qualified(inst.name)?;
    let has = |m: &str| inst.traits.iter().any(|t| matches!(t.data, TraitKindData::Method { .. }) && abc.multiname_local(t.name).as_deref() == Some(m));
    let (has_init, has_update) = (has("initialize"), has("update"));
    let private = inst.traits.iter().filter(|t| matches!(t.data, TraitKindData::Slot { .. })).find_map(|t| {
        let Some(Multiname::QName { ns, .. }) = abc.multinames.get(t.name as usize - 1) else { return None };
        let n = abc.multiname_local(t.name)?;
        (abc.namespaces[*ns as usize - 1].kind == 0x05 && ident(&n)).then_some(n)
    });
    let args = abc.methods[inst.iinit as usize].param_types.len();
    Some(Target { file: file.into(), class, base: base.into(), args, has_init, has_update, private })
}

fn edit(f: &Target) -> String {
    let (pkg, name) = f.class.rsplit_once('.').unwrap_or(("", &f.class));
    let seen = f.private.as_ref().map_or("\"no private field\"".to_string(), |p| format!("String(typeof {p} != \"\")"));
    format!(r#"package {pkg} {{
    public class {name} extends {base} {{
        public var peptideSaid:String;
        public var peptideTicks:int = 0;
        override public function initialize():void {{ peptideSaid = "ran " + twice(21) + " " + {seen}; }}
        private function twice(n:int):int {{ return n * 2; }}
        {update}
    }}
}}
"#, base = f.base, update = if f.has_update { "override public function update():void { peptideTicks++; }" } else { "" })
}

/// loads each (file, class, constructor's parameter count, call initialize, call update) on its own and writes a line for it.
/// `state`: the line says every public field's value after, in place of what the change said
fn main_class(out: &std::path::Path, list: &[(String, String, usize, bool, bool)], state: bool) -> String {
    let items: Vec<String> = list.iter().map(|(f, c, n, i, u)| format!("[\"{f}\", \"{c}\", {n}, {i}, {u}, {state}]")).collect();
    format!(r##"package {{
    import flash.display.Sprite; import flash.display.Loader; import flash.events.Event; import flash.events.IOErrorEvent; import flash.events.UncaughtErrorEvent;
    import flash.filesystem.File; import flash.filesystem.FileStream; import flash.filesystem.FileMode; import flash.utils.ByteArray;
    import flash.system.LoaderContext; import flash.system.ApplicationDomain;
    import flash.desktop.NativeApplication; import flash.utils.describeType;
    public class LoadMain extends Sprite {{
        private var list:Array; private var at:int = 0; private var loader:Loader;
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
                if (item[5]) {{ r += " " + fields(o); }}
            }} catch (e1:*) {{ r = "MAKE " + e1; }}
            say(item[0] + "\t" + r);
            loader.unloadAndStop(); at++; next();
        }}
    }}
}}
"##, items.join(", "), out.display())
}

#[test]
fn every_fighter_package_of_the_game_takes_a_change_and_runs_it() { every_package_with("SSF2Character", 40); }

#[test]
fn every_stage_package_of_the_game_takes_a_change_and_runs_it() { every_package_with("SSF2Stage", 100); }

fn every_package_with(base: &str, at_least: usize) {
    let Some(data) = as3c::air::game_data() else { eprintln!("skipped: no SSF2 app"); return };
    let work = std::env::temp_dir().join(format!("peptide-transplant-{}-{base}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&data).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ssf")).collect();
    files.sort();
    let mut fighters = vec![];
    let mut list = vec![];
    for path in files {
        let raw = std::fs::read(&path).unwrap();
        let Ok(swf) = ssf2_converter::ssf::decompress(&raw) else { continue };
        let buf = swf::decompress_swf(&swf[..]).unwrap();
        let found = swf::parse_swf(&buf).unwrap().tags.iter().find_map(|t| match t {
            swf::Tag::DoAbc2(a) => abc_codec::parse(a.data).ok().and_then(|abc| target_of(&abc, &path.file_name().unwrap().to_string_lossy(), base)),
            _ => None,
        });
        let Some(f) = found else { continue };
        // (`PEPTIDE_TRANSPLANT_ONLY=DAT106` runs one package)
        if std::env::var("PEPTIDE_TRANSPLANT_ONLY").is_ok_and(|only| !f.file.starts_with(&only)) { continue; }
        let (changed_swf, changed) = as3c::into_package(&swf, &[Source { path: format!("{}.as", f.class), text: edit(&f) }])
            .unwrap_or_else(|e| panic!("{}: {e:#}", f.file));
        let want_replaced = f.has_init as usize + f.has_update as usize;
        assert_eq!(changed.replaced.len(), want_replaced, "{}: {changed:?}", f.file);
        let shipped = work.join(format!("{}.shipped.swf", f.file));
        let edited = work.join(format!("{}.edited.swf", f.file));
        std::fs::write(&shipped, &swf).unwrap();
        std::fs::write(&edited, &changed_swf).unwrap();
        list.push((shipped.display().to_string(), f.class.clone(), f.args, false, false));
        list.push((edited.display().to_string(), f.class.clone(), f.args, true, f.has_update));
        fighters.push(f);
    }
    if std::env::var("PEPTIDE_TRANSPLANT_ONLY").is_err() { assert!(fighters.len() > at_least, "{} packages with a {base} found", fighters.len()); }
    let ran = as3c::air::run_movie("LoadMain", Duration::from_secs(120), |out| {
        let main = Source { path: "LoadMain.as".into(), text: main_class(out, &list, false) };
        as3c::compile_bytes(&[main]).map_err(|e| e.join("\n"))
    }).expect("the game's runtime").expect("the movie ran");
    let _ = std::fs::remove_dir_all(&work);
    for l in ran.lines().filter(|l| l.starts_with('#')) { eprintln!("{l}"); }
    let lines: Vec<&str> = ran.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(lines.len(), list.len(), "every package reported:\n{ran}");
    let mut problems = vec![];
    for (f, pair) in fighters.iter().zip(lines.chunks(2)) {
        let shipped = pair[0].split('\t').nth(1).unwrap_or("");
        let edited = pair[1].split('\t').nth(1).unwrap_or("");
        // (where the package as shipped can't be made outside the game, the changed one is held to the same)
        if shipped != "OK made" {
            if !edited.starts_with(&shipped[..4.min(shipped.len())]) { problems.push(format!("{} {}: shipped {shipped}, changed {edited}", f.file, f.class)); }
            continue;
        }
        let want = format!("OK ran 42 {}{}", if f.private.is_some() { "true" } else { "no private field" }, if f.has_update { " ticks 2" } else { "" });
        if edited != want { problems.push(format!("{} {}: {edited} (wanted {want})", f.file, f.class)); }
    }
    eprintln!("{} packages with a {base}, {} made outside the game", fighters.len(), lines.chunks(2).filter(|p| p[0].ends_with("OK made")).count());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_fighter_package_runs_the_same_from_its_written_source() { every_package_from_written_source("SSF2Character", 40); }

#[test]
fn every_stage_package_runs_the_same_from_its_written_source() { every_package_from_written_source("SSF2Stage", 100); }

/// the class each package's code is built on, written out as source (what an imported mod
/// shows) and compiled back into the package in its place, every method of it from that source:
/// made, initialized and updated twice beside the package as shipped, it ends with the same
/// value in every public field
fn every_package_from_written_source(base: &str, at_least: usize) {
    let Some(data) = as3c::air::game_data() else { eprintln!("skipped: no SSF2 app"); return };
    let work = std::env::temp_dir().join(format!("peptide-written-{}-{base}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&data).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ssf")).collect();
    files.sort();
    let (mut targets, mut list, mut refused) = (vec![], vec![], vec![]);
    for path in files {
        let raw = std::fs::read(&path).unwrap();
        let Ok(swf) = ssf2_converter::ssf::decompress(&raw) else { continue };
        let Ok(parsed) = ssf2_converter::swf_parser::parse(&swf) else { continue };
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        let Some((block, f)) = parsed.abc_blocks.iter().find_map(|b| abc_codec::parse(b).ok().and_then(|abc| target_of(&abc, &file, base)).map(|f| (b, f))) else { continue };
        if std::env::var("PEPTIDE_TRANSPLANT_ONLY").is_ok_and(|only| !f.file.starts_with(&only)) { continue; }
        let written = ssf2_converter::as3_source::classes(block).unwrap().into_iter().find(|c| c.name == f.class).unwrap();
        // (a class with code of its own outside its methods can't take a file's change: the
        // compiler says so, and that class is left out)
        let changed_swf = match as3c::into_package(&swf, &[Source { path: format!("{}.as", f.class), text: written.text }]) {
            Ok((s, _)) => s,
            Err(e) if format!("{e:#}").contains("static fields or loose code") => { refused.push(f.file.clone()); continue; }
            Err(e) => panic!("{} {}: {e:#}", f.file, f.class),
        };
        let shipped = work.join(format!("{}.shipped.swf", f.file));
        let rewritten = work.join(format!("{}.written.swf", f.file));
        std::fs::write(&shipped, &swf).unwrap();
        std::fs::write(&rewritten, &changed_swf).unwrap();
        list.push((shipped.display().to_string(), f.class.clone(), f.args, f.has_init, f.has_update));
        list.push((rewritten.display().to_string(), f.class.clone(), f.args, f.has_init, f.has_update));
        targets.push(f);
    }
    if std::env::var("PEPTIDE_TRANSPLANT_ONLY").is_err() { assert!(targets.len() > at_least, "{} packages with a {base} found", targets.len()); }
    let ran = as3c::air::run_movie("LoadMain", Duration::from_secs(300), |out| {
        let main = Source { path: "LoadMain.as".into(), text: main_class(out, &list, true) };
        as3c::compile_bytes(&[main]).map_err(|e| e.join("\n"))
    }).expect("the game's runtime").expect("the movie ran");
    let _ = std::fs::remove_dir_all(&work);
    let lines: Vec<&str> = ran.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(lines.len(), list.len(), "every package reported:\n{ran}");
    let mut problems = vec![];
    for (f, pair) in targets.iter().zip(lines.chunks(2)) {
        let shipped = pair[0].split('\t').nth(1).unwrap_or("");
        let written = pair[1].split('\t').nth(1).unwrap_or("");
        if shipped != written { problems.push(format!("{} {}:\n  shipped {shipped}\n  written {written}", f.file, f.class)); }
    }
    eprintln!("{} packages with a {base} ran from their written source, {} made and run outside the game, {} left out for code outside methods ({})",
        targets.len(), lines.chunks(2).filter(|p| p[0].contains("\tOK")).count(), refused.len(), refused.join(", "));
    assert!(problems.is_empty(), "{} of {} differ:\n{}", problems.len(), targets.len(), problems.join("\n"));
}

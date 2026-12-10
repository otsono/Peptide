//! runs compiled code on SSF2's own AIR runtime: a private copy of the game's app (its runtime
//! and launcher, not its data) whose main movie is the test. the test's main class writes what it
//! found to a file and quits; the runner waits for the process to end.
//!
//! needs SSF2's macOS app: `$PEPTIDE_SSF2_APP`, else the usual places. without it `run` gives
//! None and the tests that run code skip, as the corpus tests do.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn game_app() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PEPTIDE_SSF2_APP") { return Some(PathBuf::from(p)).filter(|p| p.join("Contents").exists()); }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let mut places = vec![PathBuf::from("/Applications/SSF2.app"), home.join("Applications/SSF2.app")];
    if let Ok(d) = std::fs::read_dir(home.join("Downloads")) {
        for e in d.flatten() { places.push(e.path().join("SSF2.app")); }
    }
    places.into_iter().find(|p| p.join("Contents/MacOS/SSF2").exists())
}

#[cfg(unix)]
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let t = to.join(e.file_name());
        let ft = e.file_type()?;
        if ft.is_symlink() {
            let target = std::fs::read_link(e.path())?;
            let _ = std::fs::remove_file(&t);
            std::os::unix::fs::symlink(target, &t)?;
        } else if ft.is_dir() {
            copy_tree(&e.path(), &t)?;
        } else if !t.exists() {
            std::fs::copy(e.path(), &t)?;
        }
    }
    Ok(())
}

/// the test app, made once from the game's: runtime, launcher and app description only
fn runner() -> Option<PathBuf> {
    let game = game_app()?;
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let app = home.join("Library/Caches/peptide-as3c/AS3Test.app");
    let c = app.join("Contents");
    if !c.join("MacOS/SSF2").exists() {
        let g = game.join("Contents");
        for part in ["MacOS", "Frameworks"] { copy_tree(&g.join(part), &c.join(part)).ok()?; }
        for f in ["Info.plist", "PkgInfo"] { std::fs::copy(g.join(f), c.join(f)).ok()?; }
        std::fs::create_dir_all(c.join("Resources/META-INF/AIR")).ok()?;
        std::fs::copy(g.join("Resources/mimetype"), c.join("Resources/mimetype")).ok()?;
        std::fs::copy(g.join("Resources/META-INF/AIR/hash"), c.join("Resources/META-INF/AIR/hash")).ok()?;
        let xml = std::fs::read_to_string(g.join("Resources/META-INF/AIR/application.xml")).ok()?;
        let xml = xml.replace("<id>com.mcleodgaming.ssf2</id>", "<id>peptide.as3c.test</id>")
            .replace("<content>SSF2.swf</content>", "<content>test.swf</content>")
            .replace("<visible>true</visible>", "<visible>false</visible>");
        std::fs::write(c.join("Resources/META-INF/AIR/application.xml"), xml).ok()?;
    }
    Some(app)
}

/// what the test movie's main class does around the code under test: calls each case's `run()`,
/// writes what each returned (or the error it threw) to `out`, one per case, and quits
fn harness(out: &Path, classes: &[String]) -> String {
    let calls: String = classes.iter().map(|c| format!(
        "            try {{ text += \"OK \" + {c}.run(); }} catch (e:*) {{ text += \"THREW \" + e; }}\n            text += \"\\u0001\";\n")).collect();
    format!(r#"package {{
    import flash.display.Sprite;
    import flash.filesystem.File;
    import flash.filesystem.FileStream;
    import flash.filesystem.FileMode;
    import flash.desktop.NativeApplication;
    public class PeptideTestMain extends Sprite {{
        public function PeptideTestMain() {{
            var text:String = "";
{calls}            var f:File = new File("{}");
            var s:FileStream = new FileStream();
            s.open(f, FileMode.WRITE);
            s.writeUTFBytes(text);
            s.close();
            NativeApplication.nativeApplication.exit(0);
        }}
    }}
}}
"#, out.display())
}

/// compiles `sources` (each declaring the classes named in `classes`, each with
/// `public static function run():String`) with the harness, runs them in one movie, and gives
/// back what each `run` returned or threw. None when there is no SSF2 app to run it in.
pub fn run(sources: &[String], classes: &[String]) -> Option<Result<Vec<Result<String, String>>, String>> {
    run_sources(&sources.iter().enumerate().map(|(i, t)| crate::Source { path: format!("case{i}.as"), text: t.clone() }).collect::<Vec<_>>(), classes)
}

/// as `run`, the sources named
pub fn run_sources(sources: &[crate::Source], classes: &[String]) -> Option<Result<Vec<Result<String, String>>, String>> {
    run_built(classes, |harness| {
        let mut all: Vec<crate::Source> = sources.to_vec();
        all.push(harness);
        crate::compile_bytes(&all).map_err(|e| format!("compile: {}", e.join("\n")))
    })
}

/// as `run`, the block made by `build` from the harness's source (which it has to compile in)
pub fn run_built(classes: &[String], build: impl FnOnce(crate::Source) -> Result<Vec<u8>, String>) -> Option<Result<Vec<Result<String, String>>, String>> {
    let text = match run_movie("PeptideTestMain", Duration::from_secs(30), |out| build(crate::Source { path: "PeptideTestMain.as".into(), text: harness(out, classes) }))? {
        Ok(t) => t,
        Err(e) => return Some(Err(e)),
    };
    Some(Ok(text.split('\u{1}').take(classes.len()).map(|t| match t.strip_prefix("OK ") {
        Some(v) => Ok(v.to_string()),
        None => Err(t.to_string()),
    }).collect()))
}

/// the movie `build` makes (its block, `main` its main class) run to its end: `build` is told the
/// file the movie writes what it found to, and gets back what it wrote. the movie ends the process
/// itself; one that hasn't within `limit` is stopped and reported as hung.
pub fn run_movie(main: &str, limit: Duration, build: impl FnOnce(&Path) -> Result<Vec<u8>, String>) -> Option<Result<String, String>> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // (and one at a time across processes too: every test run on this machine, from any checkout, shares the one test
    // app, its movie and the file it writes back, so two at once read each other's answers)
    let _all = std::env::var_os("HOME").map(PathBuf::from).and_then(|h| {
        let dir = h.join("Library/Caches/peptide-as3c");
        std::fs::create_dir_all(&dir).ok()?;
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("run.lock")).ok()?;
        f.lock().ok()?;
        Some(f)
    });
    let app = runner()?;
    let out = app.parent()?.join("out.txt");
    let _ = std::fs::remove_file(&out);
    let abc = match build(&out) {
        Ok(b) => b,
        Err(e) => return Some(Err(e)),
    };
    let swf = crate::movie(&abc, main, 29).ok()?;
    std::fs::write(app.join("Contents/Resources/test.swf"), swf).ok()?;
    let mut child = Command::new(app.join("Contents/MacOS/SSF2")).spawn().ok()?;
    // (a thread waits on the process, this one on that thread's word)
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(child.wait()); });
    if rx.recv_timeout(limit).is_err() {
        let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
        let so_far = std::fs::read_to_string(&out).unwrap_or_default();
        return Some(Err(format!("the movie never finished (it hung). it wrote:\n{so_far}")));
    }
    Some(std::fs::read_to_string(&out).map_err(|_| "the movie ended without writing its result (the runtime refused it)".to_string()))
}

/// the installed game's packages
pub fn game_data() -> Option<PathBuf> { game_app().map(|g| g.join("Contents/Resources/data")).filter(|d| d.is_dir()) }

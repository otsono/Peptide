//! runs compiled code on the player itself: a private copy of the installed app (its runtime and launcher, not
//! its data) whose main movie is the test. the test's main class writes what it found to a file and quits; the
//! runner waits for the process to end. a Mac's app: `$PEPTIDE_SSF2_APP`, else the usual places.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn game_app() -> Option<PathBuf> {
    if let Some(p) = test_content::shell().get("PEPTIDE_SSF2_APP") { return Some(PathBuf::from(p)).filter(|p| p.join("Contents").exists()); }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let mut places = vec![PathBuf::from("/Applications/SSF2.app"), home.join("Applications/SSF2.app")];
    if let Ok(d) = std::fs::read_dir(home.join("Downloads")) {
        for e in d.flatten() { places.push(e.path().join("SSF2.app")); }
    }
    places.into_iter().find(|p| p.join("Contents/MacOS/SSF2").exists())
}

#[cfg(not(unix))]
fn copy_tree(_: &Path, _: &Path) -> std::io::Result<()> { Err(std::io::Error::other("the player is run on a Mac")) }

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
    let game = game_app().unwrap_or_else(|| panic!("no app to run it in: set PEPTIDE_SSF2_APP to the Mac's SSF2.app"));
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
pub fn harness(out: &Path, classes: &[String]) -> String {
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

/// the movie of these blocks, `main` its main class, run to its end: what it wrote to the file its code was told
/// of. the movie ends the process itself; one that hasn't within `limit` is stopped and said to hang.
pub fn play(main: &str, limit: Duration, build: impl FnOnce(&Path) -> Vec<Vec<u8>>) -> Result<String, String> {
    // (one at a time across processes: every run on this machine shares the one test app, its movie and its answer)
    let dir = std::env::var_os("HOME").map(PathBuf::from).expect("a home").join("Library/Caches/peptide-as3c");
    std::fs::create_dir_all(&dir).expect("the test app's folder");
    let lock = std::fs::File::create(dir.join("run.lock")).expect("the test app's lock");
    lock.lock().expect("the test app's lock");
    let app = runner().expect("the test app is not made");
    let out = dir.join("out.txt");
    let _ = std::fs::remove_file(&out);
    std::fs::write(app.join("Contents/Resources/test.swf"), movie(&build(&out), main)).expect("the test's movie");
    let mut child = Command::new(app.join("Contents/MacOS/SSF2")).spawn().expect("the test app does not start");
    // (a thread waits on the process, this one on that thread's word)
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(child.wait()); });
    let Ok(ended) = rx.recv_timeout(limit) else {
        let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
        return Err(format!("the movie never finished (it hung). it wrote:\n{}", std::fs::read_to_string(&out).unwrap_or_default()));
    };
    std::fs::read_to_string(&out).map_err(|_| format!("the movie ended without writing its result ({ended:?})"))
}

/// `as3c::movie` with several blocks
fn movie(blocks: &[Vec<u8>], main: &str) -> Vec<u8> {
    use swf::*;
    let header = Header { compression: Compression::Zlib, version: 29, stage_size: Rectangle { x_min: Twips::ZERO, x_max: Twips::from_pixels(800.0), y_min: Twips::ZERO, y_max: Twips::from_pixels(600.0) }, frame_rate: Fixed8::from_f32(30.0), num_frames: 1 };
    let mut tags = vec![Tag::FileAttributes(FileAttributes::IS_ACTION_SCRIPT_3)];
    tags.extend(blocks.iter().map(|data| Tag::DoAbc2(DoAbc2 { flags: DoAbc2Flag::LAZY_INITIALIZE, name: SwfStr::from_utf8_str(""), data })));
    tags.extend([Tag::SymbolClass(vec![SymbolClassLink { id: 0, class_name: SwfStr::from_utf8_str(main) }]), Tag::ShowFrame]);
    let mut out = vec![];
    write_swf(&header, &tags, &mut out).expect("the test's movie");
    out
}

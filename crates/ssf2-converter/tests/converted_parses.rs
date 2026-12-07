//! Every script a conversion writes parses, sandbag's frame code included. The engine drops a
//! script it cannot parse whole, and a script the writer prints wrong still converts cleanly and
//! still hashes, so the golden can't see it. Parsed with the Haxe toolchain (`tools/hxcheck`)
//! where it is installed; skips cleanly where it is not, or without the corpus.

mod common;

use std::process::Command;

#[test]
fn sandbags_converted_scripts_parse() {
    let Some(dir) = common::shared_conversion("sandbag") else { return };
    let scripts = dir.join("sandbag/library/scripts");
    let check = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/hxcheck");
    let Ok(out) = Command::new("haxe").arg("-cp").arg(&check)
        .arg("--macro").arg(format!("HxCheck.run('{}')", scripts.display())).output()
    else {
        eprintln!("haxe not installed: converted parse check skipped");
        return;
    };
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let summary = text.lines().find(|l| l.contains("that do not parse")).unwrap_or("");
    assert!(summary.contains(" 0 that do not parse"), "converted scripts that do not parse:\n{text}");
}

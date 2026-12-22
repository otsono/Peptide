//! Every native skeleton and helper parses. Their pieces go into every converted script, and the
//! engine drops a script it cannot parse whole, so one stray brace in `runtime/native/` takes down
//! every fighter and stage at once while converting cleanly. Parsed with the Haxe toolchain
//! (`tools/hxcheck`) where it is installed; skips cleanly where it is not.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

#[test]
fn native_scripts_parse() {
    let root = repo_root();
    let runtime = root.join("crates/ssf2-converter/runtime/native");
    let check = root.join("tools/hxcheck");
    let out = match Command::new("haxe")
        .arg("-cp").arg(&check)
        .arg("--macro").arg(format!("HxCheck.run('{}')", runtime.display()))
        .output()
    {
        Ok(o) => o,
        Err(_) => {
            eprintln!("haxe not installed: native parse check skipped");
            return;
        }
    };
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let summary = text.lines().find(|l| l.contains("that do not parse")).unwrap_or("");
    assert!(summary.contains(" 0 that do not parse"), "native scripts that do not parse:\n{text}");
}

/// the rules run on a stand-in fighter (`native_rules/`): each block of `runtime/native/`, its words
/// filled, is a module of its own that `Checks.hx` calls
#[test]
fn native_rules_behave() {
    use ssf2_converter::compile::{native::helper, runtime::Runtime};
    let runtime = Runtime::load(&repo_root().join("crates/ssf2-converter/runtime"));
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("native_rules");
    std::fs::create_dir_all(&dir).unwrap();
    let number = |w: &'static str| (w, "1".to_string());
    let copy = [number("SIZE"), number("SPEED"), ("COPY_MOVES", "[\"b\"]".into()), ("SWALLOW", "null".into()), ("SPIT_IT", "stanceJump(null)".into()), ("SPIT_AT", "1".into()), ("SPIT_NEXT", "fullNext.set(\"spitting\")".into()), ("SUCKING", "null".into()),
        ("SUCKING_FIELD", "full".into()), ("POWER_FIELD", "full".into()), ("COPY_START", "self.toState(CState.SPECIAL_NEUTRAL)".into()), ("STRIKE_FRAMES", "[]".into()), ("HATS", "[]".into())];
    let link = [number("SIZE"), number("SPEED"), number("ACCEL")];
    let stat = [("KEPT", "heavyArmorStat".to_string()), ("DECLARED", "4".into())];
    type Rule<'a> = (&'a str, &'a str, &'a str, &'a str, &'a [(&'a str, String)]);
    let rules: [Rule; 8] = [
        ("ThrowBoxes", "fighter_rules", "throw_boxes", "", &[]), ("PoisonBoxes", "fighter_rules", "poison_boxes", "", &[]),
        ("MoveListeners", "fighter_rules", "move_listeners", "", &[]), ("FrameLinks", "fighter_rules", "frame_links", "", &[]),
        ("Autolink", "fighter_rules", "autolink", "", &link), ("CopyPower", "fighter_rules", "copy_power", "", &copy),
        ("GrantFinal", "utils", "grantFinal", "", &[]), ("OwnerStat", "helpers", "owner_stat", "ownerStat", &stat)];
    let constant = regex::Regex::new(r"\b(?:CState|CStateGroup|EntityEvent|GameObjectEvent|CollisionBoxType|EntityType)\.(\w+)").unwrap();
    // (a script of the engine's says no types, which haxe would work out for it)
    let each = regex::Regex::new(r"for \((\w+) in (.+?)\) ").unwrap();
    let var = regex::Regex::new(r"\bvar (\w+) =").unwrap();
    let takes = regex::Regex::new(r"\bfunction( \w+)?\(([^)]+)\)").unwrap();
    for (module, file, key, name, words) in rules {
        let mut text = helper(&runtime, file, key, name, words, &[]).unwrap();
        // (less the drawing of a power's move, which nothing here asks for)
        if module == "CopyPower" { text = text.split("\nvar POWER_POSES").next().unwrap_or(&text).to_string() + "\nfunction borrowedFrame() {}\nfunction stanceJump(to) {}\nfunction ejectFoes(c, inside) {}\n"; }
        let text = each.replace_all(&constant.replace_all(&text, "\"$1\""), "for ($1 in ($2 : Array<Dynamic>)) ").into_owned();
        let text = var.replace_all(&text, "var $1: Dynamic =").into_owned();
        let text = takes.replace_all(&text, |c: &regex::Captures| format!("function{}({})", c.get(1).map_or("", |n| n.as_str()), c[2].split(", ").map(|p| format!("{p}: Dynamic")).collect::<Vec<_>>().join(", ")));
        std::fs::write(dir.join(format!("{module}.hx")), format!("import Mock;\n\n{text}\n")).unwrap();
    }
    let Ok(out) = Command::new("haxe").arg("-cp").arg(&dir).arg("-cp").arg(repo_root().join("crates/ssf2-converter/tests/native_rules")).args(["--main", "Checks", "--interp"]).output() else {
        eprintln!("haxe not installed: native rules not run");
        return;
    };
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(said.trim(), "CHECKED", "native rules that do not behave:\n{said}");
}

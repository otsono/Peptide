//! `as3c` on the command line: files and folders of ActionScript to a SWF or a bare code block.

use std::path::{Path, PathBuf};
use std::process::exit;

const HELP: &str = "\
as3c: compiles ActionScript 3 to a SWF, or to a code block

usage: as3c [options] <file.as or folder>...

  -o <file>            where to write: a .swf, or an .abc for the code block alone
  --main <Class>       the class the SWF starts (`pkg.Name`); needed when there is more than one
  --swf-version <n>    the SWF version, 9 to 255 (default 29)
  --check              report errors and write nothing
  -h, --help           this text
  -V, --version        the version

a folder stands for every .as file in it and under it.";

fn fail(why: &str) -> ! { eprintln!("as3c: {why}"); exit(2) }

/// every .as file under `at`, in name order
fn under(at: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(at)?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>()?;
    all.sort();
    for p in all {
        // (a link to a folder may lead back up)
        if p.is_dir() && p.is_symlink() { continue }
        if p.is_dir() { under(&p, out)?; } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("as")) { out.push(p); }
    }
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut files, mut out, mut main, mut version, mut check) = (Vec::new(), None, None, 29u8, false);
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| fail(&format!("{a} needs a value")));
        match a.as_str() {
            "-h" | "--help" => { println!("{HELP}"); return }
            "-V" | "--version" => { println!("as3c {}", env!("CARGO_PKG_VERSION")); return }
            "-o" => out = Some(PathBuf::from(value())),
            "--main" => main = Some(value()),
            "--swf-version" => version = value().parse().ok().filter(|v| *v >= 9).unwrap_or_else(|| fail("--swf-version is a number from 9 to 255")),
            "--check" => check = true,
            x if x.starts_with('-') => fail(&format!("there is no option {x} (--help lists them)")),
            _ => {
                let at = PathBuf::from(&a);
                if at.is_dir() { under(&at, &mut files).unwrap_or_else(|e| fail(&format!("{a}: {e}"))); } else { files.push(at); }
            }
        }
    }
    // (a file named twice is one file)
    let mut seen = std::collections::HashSet::new();
    files.retain(|p| seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())));
    if files.is_empty() { fail("no .as files given (--help says how)"); }
    let to_abc = match &out {
        Some(o) => match o.extension().and_then(|x| x.to_str()).map(str::to_lowercase).as_deref() {
            Some("swf") => false,
            Some("abc") => true,
            _ => fail("-o names a .swf or an .abc file"),
        },
        None if check => false,
        None => fail("say where to write with -o, or pass --check"),
    };
    let sources: Vec<as3c::Source> = files.iter().map(|p| as3c::Source {
        path: p.display().to_string(),
        text: std::fs::read_to_string(p).unwrap_or_else(|e| fail(&format!("{}: {e}", p.display()))),
    }).collect();
    let stop = |errors: Vec<String>| -> ! { for e in errors { eprintln!("{e}"); } exit(1) };
    let abc = as3c::compile_bytes(&sources).unwrap_or_else(|e| stop(e));
    let classes = as3c::declared(&sources).unwrap_or_else(|e| stop(e));
    let mut names = std::collections::HashSet::new();
    if let Some(c) = classes.iter().find(|c| !names.insert(*c)) { stop(vec![format!("the class {c} is declared twice")]) }
    if check { return }
    let out = out.expect("checked above");
    let bytes = if to_abc { abc } else {
        let main = main.unwrap_or_else(|| match &classes[..] {
            [one] => one.clone(),
            [] => fail("a SWF needs a class to start: these files declare none"),
            _ => fail("these files declare several classes: name the one the SWF starts with --main"),
        });
        if !classes.contains(&main) { fail(&format!("these files declare no class {main}")); }
        as3c::movie(&abc, &main, version).unwrap_or_else(|e| fail(&format!("{e:#}")))
    };
    std::fs::write(&out, bytes).unwrap_or_else(|e| fail(&format!("{}: {e}", out.display())));
}

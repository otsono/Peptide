//! the `as3c` command: what it writes, and how it stops.

use std::path::Path;
use std::process::{Command, Output};

fn as3c(at: &Path, args: &[&str]) -> Output { Command::new(env!("CARGO_BIN_EXE_as3c")).current_dir(at).args(args).output().unwrap() }

#[test]
fn a_folder_becomes_a_swf_or_a_code_block() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src/kit")).unwrap();
    std::fs::write(dir.path().join("src/Main.as"), "package { import flash.display.Sprite; import kit.Tool; public class Main extends Sprite { public var t:Tool = new Tool(); } }").unwrap();
    std::fs::write(dir.path().join("src/kit/Tool.as"), "\u{feff}package kit { public class Tool { } }").unwrap();
    std::fs::write(dir.path().join("src/notes.txt"), "not source").unwrap();
    let ran = as3c(dir.path(), &["-o", "out.swf", "--main", "Main", "src", "src/Main.as"]);
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let raw = swf::decompress_swf(&std::fs::read(dir.path().join("out.swf")).unwrap()[..]).unwrap();
    let movie = swf::parse_swf(&raw).unwrap();
    let main = movie.tags.iter().find_map(|t| match t { swf::Tag::SymbolClass(l) => Some(l[0].class_name.to_string_lossy(swf::UTF_8)), _ => None });
    let code = movie.tags.iter().find_map(|t| match t { swf::Tag::DoAbc2(a) => Some(a.data.to_vec()), _ => None }).unwrap();
    assert_eq!(main.as_deref(), Some("Main"));
    assert!(as3c(dir.path(), &["src", "-o", "out.abc"]).status.success());
    assert_eq!(std::fs::read(dir.path().join("out.abc")).unwrap(), code);
    assert_eq!(as3c::abc::parse(&code).unwrap().instances.len(), 2);
}

#[test]
fn an_error_names_its_place_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Bad.as"), "package {\n\tpublic class Bad {\n\t\tpublic function go( { }\n\t}\n}").unwrap();
    std::fs::write(dir.path().join("Good.as"), "package { public class Good { } }").unwrap();
    let ran = as3c(dir.path(), &["-o", "out.swf", "Bad.as"]);
    assert_eq!(ran.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&ran.stderr).contains("Bad.as:3:"), "{}", String::from_utf8_lossy(&ran.stderr));
    assert!(!dir.path().join("out.swf").exists());
    // (two files that declare one class, and two classes with none named to start)
    std::fs::write(dir.path().join("Same.as"), "package { public class Good { } }").unwrap();
    std::fs::write(dir.path().join("More.as"), "package { public class More { } }").unwrap();
    assert_eq!(as3c(dir.path(), &["--check", "Good.as", "Same.as"]).status.code(), Some(1));
    assert_eq!(as3c(dir.path(), &["-o", "x.swf", "Good.as", "More.as"]).status.code(), Some(2));
    // (a wrong command is told apart from wrong source)
    for wrong in [&["Good.as"][..], &[], &["--nope", "Good.as"], &["-o", "x.txt", "Good.as"], &["-o"], &["--check", "Missing.as"], &["-o", "x.swf", "--main", "Other", "Good.as"], &["--swf-version", "8", "--check", "Good.as"]] {
        assert_eq!(as3c(dir.path(), wrong).status.code(), Some(2), "{wrong:?}");
    }
    assert!(as3c(dir.path(), &["--check", "Good.as"]).status.success());
}

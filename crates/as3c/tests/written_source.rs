//! every class of every package of the installed game, written out as the source an imported mod
//! shows (`ssf2_converter::as3_source`), reads as ActionScript: each file parses. skips without
//! the game.
#![cfg(target_os = "macos")]

use as3_parser::ns::*;

#[test]
fn every_class_the_game_ships_is_written_as_source_that_parses() {
    let Some(data) = as3c::air::game_data() else { eprintln!("skipped: no SSF2 app"); return };
    let mut files: Vec<_> = std::fs::read_dir(&data).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ssf")).collect();
    files.sort();
    let (mut classes, mut unread) = (0, 0);
    let mut failed = vec![];
    // (the classes every package carries a copy of are read once)
    let mut seen = std::collections::HashSet::new();
    for path in files {
        let raw = std::fs::read(&path).unwrap();
        let Ok(swf) = ssf2_converter::ssf::decompress(&raw) else { continue };
        let Ok(parsed) = ssf2_converter::swf_parser::parse(&swf) else { continue };
        for block in &parsed.abc_blocks {
            for class in ssf2_converter::as3_source::classes(block).unwrap() {
                if !seen.insert((class.name.clone(), class.text.clone())) { continue; }
                classes += 1;
                // (what the decompiler could not read is marked, and still parses)
                unread += class.text.matches("/* ? */").count();
                let cu = CompilationUnit::new(Some(class.name.clone()), class.text.clone());
                ParserFacade(&cu, ParserOptions::default()).parse_program();
                let errors: Vec<String> = cu.diagnostics().iter().filter(|d| d.is_error()).map(|d| {
                    let line = class.text.lines().nth(d.location().first_line_number().saturating_sub(1)).unwrap_or("").trim();
                    format!("{} `{}`", d.format_english(), line.chars().take(160).collect::<String>())
                }).collect();
                if !errors.is_empty() {
                    let f = format!("{} {}: {}", path.file_name().unwrap().to_string_lossy(), class.name, errors[..errors.len().min(3)].join(" | "));
                    eprintln!("{f}");
                    failed.push(f);
                }
            }
        }
    }
    eprintln!("{classes} classes written, {} do not parse, {unread} unread values marked", failed.len());
    assert!(classes > 500, "only {classes} classes");
    assert!(failed.is_empty(), "{} of {classes} do not parse:\n{}", failed.len(), failed[..failed.len().min(40)].join("\n"));
}

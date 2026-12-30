//! `peptide convert` — the CLI face of the in-process SSF2 → Fraymakers
//! converter (folded in from the old standalone `ssf2_converter` binary).
//!
//! Usage:
//!   peptide convert <file.ssf> [--output DIR] [--name NAME]
//!                              [--misc-ssf FILE] [--with FILE]... [--per-character-projects] [-v]
//!
//! A thin argument adapter + human-readable summary over
//! [`crate::native_project::convert_new`], the same call the Peptide GUI makes.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Once;

use ssf2_converter::ConvertOptions;

static LOGGER_INIT: Once = Once::new();

/// The conversion-permission notice shown before any SSF2 → Fraymakers conversion.
const PERMISSION_NOTICE: &str = "\
Super Smash Flash 2 content is developed over months/years with a lot of
deliberate care and attention from an unpaid dev team.

Respecting the team's work and their wishes is paramount.
If this is a character that is built into the engine, please only proceed if
you've received permission from their team to convert the character.";

/// Show the permission notice and require explicit confirmation before converting.
///
/// `--yes`/`-y` (or a non-interactive stdin, where there is no one to answer)
/// records acknowledgement and proceeds; otherwise the user must type `y`/`yes`.
fn confirm_permission(assume_yes: bool) -> anyhow::Result<bool> {
    println!("\n{PERMISSION_NOTICE}\n");

    if assume_yes {
        println!("Proceeding (permission acknowledged via --yes).");
        return Ok(true);
    }

    if !std::io::stdin().is_terminal() {
        // No interactive terminal to prompt; refuse rather than convert silently.
        eprintln!(
            "convert: refusing to proceed without confirmation (no interactive \
             terminal). Re-run with --yes once you have permission."
        );
        return Ok(false);
    }

    print!("Have you received permission to convert this character? [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let answer = line.trim().to_ascii_lowercase();
    Ok(matches!(answer.as_str(), "y" | "yes"))
}

/// Initialise the global logger exactly once for the whole process. The converter
/// library logs via the `log` facade but never installs a logger (it can be called
/// many times from the long-running GUI); the binary owns that, once.
pub fn init_logger(verbose: bool) {
    LOGGER_INIT.call_once(|| {
        let level = if verbose { log::LevelFilter::Debug } else { log::LevelFilter::Info };
        // `from_default_env` still lets RUST_LOG override the level.
        let _ = env_logger::Builder::from_default_env().filter_level(level).try_init();
    });
}

/// A conversion writes a Fraymakers PROJECT, which the game cannot load: it reads only a built
/// package sitting directly in `custom/<name>/`. A project written into that folder shows up in
/// the game as content that holds nothing, so an output folder inside it is refused, with where
/// the built package goes instead.
pub fn refuse_output_in_game(output: &std::path::Path) -> anyhow::Result<()> {
    let Some(root) = crate::config::Config::load().fraymakers_root() else { return Ok(()) };
    output_outside_custom(output, &root.join("custom"))
}

fn output_outside_custom(output: &std::path::Path, custom: &std::path::Path) -> anyhow::Result<()> {
    // compared as they resolve, as far as each exists (the output folder often does not yet)
    let real = |p: &std::path::Path| -> PathBuf {
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let mut tail = Vec::new();
        let mut at = abs.as_path();
        loop {
            if let Ok(c) = std::fs::canonicalize(at) { return tail.iter().rev().fold(c, |d, n| d.join(n)); }
            match (at.parent(), at.file_name()) {
                (Some(up), Some(name)) => { tail.push(name.to_os_string()); at = up; }
                _ => return abs,
            }
        }
    };
    if real(output).starts_with(real(custom)) {
        anyhow::bail!("{} is inside the game's custom folder. a conversion writes a Fraymakers project, \
            which the game cannot load from there (it would list it as content that holds nothing). \
            convert into a projects folder outside the game, then publish: that builds the package \
            and puts it in the game's custom folder itself", output.display());
    }
    Ok(())
}

/// Parse `convert` args (everything after the `convert` word) and run a conversion.
pub fn run_cli(args: &[String]) -> anyhow::Result<()> { run_cli_as(args, false) }

/// the same, as an import (`native`): the package's own code is kept, not translated.
pub fn run_cli_as(args: &[String], native: bool) -> anyhow::Result<()> {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let mut id: Option<String> = None;
    let mut display_name: Option<String> = None;
    let mut misc_ssf: Option<PathBuf> = None;
    let mut game: Option<PathBuf> = None;
    let mut packages: Vec<PathBuf> = Vec::new();
    let mut per_character_projects = false;
    let mut verbose = false;
    let mut assume_yes = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => { output = args.get(i + 1).map(PathBuf::from); i += 2; }
            "-n" | "--name" => { name = args.get(i + 1).cloned(); i += 2; }
            "--id" => { id = args.get(i + 1).cloned(); i += 2; }
            "--display-name" => { display_name = args.get(i + 1).cloned(); i += 2; }
            "--misc-ssf" => { misc_ssf = args.get(i + 1).map(PathBuf::from); i += 2; }
            "--game" => { game = args.get(i + 1).map(PathBuf::from); i += 2; }
            "--with" => { packages.extend(args.get(i + 1).map(PathBuf::from)); i += 2; }
            "--per-character-projects" => { per_character_projects = true; i += 1; }
            "-y" | "--yes" => { assume_yes = true; i += 1; }
            "-v" | "--verbose" => { verbose = true; i += 1; }
            "-h" | "--help" => { print!("{}", help_text()); return Ok(()); }
            s if s.starts_with('-') => {
                anyhow::bail!("convert: unknown flag {s:?}\n\n{}", help_text());
            }
            _ => {
                if input.is_none() { input = Some(PathBuf::from(&args[i])); }
                else { anyhow::bail!("convert: unexpected extra argument {:?}", args[i]); }
                i += 1;
            }
        }
    }

    let input = input.ok_or_else(|| {
        anyhow::anyhow!("convert: missing <file.ssf>\n\n{}", help_text())
    })?;

    if !confirm_permission(assume_yes)? {
        anyhow::bail!("convert: aborted — permission not confirmed");
    }

    init_logger(verbose);

    // what a fighter borrows from the game (shared sounds, shared classes) is looked for in the
    // game, so the converter is told where it is, the same way the stage command does
    if std::env::var_os("PEPTIDE_SSF2_APP").is_none() && std::env::var_os("PEPTIDE_SSF2_DATA").is_none() {
        if let Some(app) = crate::config::Config::load().ssf2_app() {
            // SAFETY: single-threaded CLI setup, before any conversion work starts.
            unsafe { std::env::set_var("PEPTIDE_SSF2_APP", app) };
        }
    }

    let mut opts = ConvertOptions::new(input);
    if let Some(o) = output { opts.output = o; }
    opts.name = name;
    opts.id = id;
    opts.display_name = display_name;
    opts.misc_ssf = misc_ssf;
    opts.game = game.or_else(|| crate::config::Config::load().ssf2_app());
    opts.packages = packages;
    opts.per_character_projects = per_character_projects;
    refuse_output_in_game(&opts.output)?;

    let from = opts.input.clone();
    // a new project is made the way the app makes one (a stage as a stage, music as music), and one
    // already in the output folder is replaced only on --yes or a yes here, as the app asks first
    let summary = match crate::native_project::convert_new(opts.clone(), native, assume_yes) {
        Err(e) if e.to_string().starts_with(crate::native_project::PROJECT_EXISTS) && std::io::stdin().is_terminal() => {
            print!("{e}. Replace it? [y/N] ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            if !matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") { anyhow::bail!("convert: kept the project already there"); }
            crate::native_project::convert_new(opts, native, true)?
        }
        ran => ran?,
    };

    // Human-readable summary (stdout — the log facade goes to stderr).
    println!();
    if summary.multi_char {
        println!(
            "Converted {} characters into one project: {}",
            summary.characters.len(),
            summary.project_dir.display()
        );
    } else if summary.characters.is_empty() {
        println!("Converted {} into {}", from.display(), summary.project_dir.display());
    } else {
        println!(
            "Converted {} into {}",
            summary.characters.join(", "),
            summary.project_dir.display()
        );
    }
    for f in &summary.fraytools_files {
        println!("  project file: {}", f.display());
    }
    if !summary.warnings.is_empty() {
        println!("  {} warning(s):", summary.warnings.len());
        for w in &summary.warnings {
            println!("    - {w}");
        }
    }
    if !summary.left_out.is_empty() {
        println!("  left out of its source (port_report.json in the project's folder has each):");
        for l in &summary.left_out {
            println!("    - {l}");
        }
    }
    // (what it borrows from files it was not given, and how to give them)
    if summary.missing.costumes {
        println!("  no costume table: pass misc.ssf with --misc-ssf");
    }
    if !summary.missing.borrowed.is_empty() {
        println!("  found in no file given: {}", summary.missing.borrowed.join(", "));
        println!("  pass the fighter files that carry them with --with <FILE>");
    }
    if (summary.missing.costumes || !summary.missing.borrowed.is_empty()) && !summary.missing.searched_game {
        println!("  SSF2 wasn't found, which has them: set its path in Settings, or pass it with --game <PATH>");
    }
    Ok(())
}

fn help_text() -> String {
    "\
peptide convert — SSF2 → Fraymakers converter

USAGE:
  peptide convert <file.ssf> [OPTIONS]

The input may be a pre-decompiled character .swf, a SWF-wrapped .ssf, or one of
SSF2's shipped DAT<n>.ssf data archives (the embedded character SWF is unwrapped
automatically). A fighter becomes a character project, a stage a stage project,
and a package of neither (music, shared data) a project of its own clips and
sounds.

OPTIONS:
  -o, --output <DIR>          Output directory          [default: ./characters]
  -n, --name <NAME>           which fighter to convert, for a package that
                              declares several (matched ignoring case and
                              spaces; converts every declared one otherwise)
      --id <ID>               what to file the project under [default: the
                              package's id, or the fighter's own name as an id
                              when it is built into another fighter's slot]
      --display-name <NAME>   what the fighter goes by [default: the name it
                              declares]
      --misc-ssf <FILE>       misc.ssf for costume palettes (auto-detected next
                              to the input file otherwise)
      --game <PATH>           the installed SSF2 (app or data folder): its shared
                              packages hold the items, sounds and effects a
                              fighter uses without carrying them [default: the
                              configured SSF2 path]
      --with <FILE>           another SSF2 file to search for what the fighter
                              borrows (another fighter's projectile or sound);
                              repeat for more
      --per-character-projects  Emit each character of a multi-character .ssf as
                              its own project (the pre-Stage-B layout)
  -y, --yes                   Acknowledge the conversion-permission notice and
                              replace a project already in the output folder,
                              without asking (for scripts/CI)
  -v, --verbose               Debug-level logging
  -h, --help                  Show this help

Output for <id> lands in <output>/<id>/ (one fighter or a stage) or
<output>/<project_id>/ (a unified multi-character project).
"
    .to_string()
}

#[cfg(test)]
mod output_tests {
    use super::output_outside_custom;

    #[test]
    fn an_output_inside_the_games_custom_folder_is_refused() {
        let game = std::env::temp_dir().join(format!("peptide-out-{}", std::process::id()));
        let custom = game.join("custom");
        std::fs::create_dir_all(&custom).unwrap();
        assert!(output_outside_custom(&custom, &custom).is_err());
        assert!(output_outside_custom(&custom.join("KFM"), &custom).is_err());
        assert!(output_outside_custom(&custom.join("..").join("custom").join("KFM"), &custom).is_err());
        assert!(output_outside_custom(&game.join("projects"), &custom).is_ok());
        assert!(output_outside_custom(&game.join("customs"), &custom).is_ok());
        let _ = std::fs::remove_dir_all(&game);
    }
}

//! which game a project is native to, and what that means for import and publish.
//!
//! a project is always in the one format the editor works on (entities, pictures, sounds, the
//! manifest). what differs is its code: a project native to Fraymakers holds Fraymakers scripts;
//! one native to SSF2 holds the code of the package it was imported from and the stats that
//! package declares, both as the package states them, with the package itself kept beside it. `peptide.json` in the project's folder says which.
//! the code and stats of an SSF2-native project are translated only when it is published for Fraymakers
//! (`for_fraymakers`), into the project's `build` folder, never into the project.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use ssf2_converter::{run_conversion, ConversionSummary, ConvertOptions};
use std::path::{Path, PathBuf};

const TAG: &str = "peptide.json";

fn tag(project_dir: &Path) -> Value {
    std::fs::read_to_string(project_dir.join(TAG)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// the game a project's code is written for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Native { Fraymakers, Ssf2 }

impl Native {
    /// as `peptide.json` and the page spell it
    pub fn name(self) -> &'static str { match self { Native::Ssf2 => "ssf2", Native::Fraymakers => "fraymakers" } }
}

/// the game the project in this folder is native to (Fraymakers, where nothing says otherwise).
pub fn native_of(project_dir: &Path) -> Native {
    if matches!(tag(project_dir)["native"].as_str(), Some("ssf2")) { Native::Ssf2 } else { Native::Fraymakers }
}

/// a project converted for Fraymakers is marked as native to it, with where it came from.
pub fn mark_fraymakers(project_dir: &Path, input: &Path) {
    let _ = std::fs::write(project_dir.join(TAG), serde_json::to_string_pretty(&json!({ "native": Native::Fraymakers.name(), "from": input.display().to_string() })).unwrap_or_default());
}

fn copy_tree(from: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if skip(&src) { continue; }
        if src.is_dir() { copy_tree(&src, &dst, skip)?; continue; }
        // (a file already there with the same size and time is the same file: publishing again copies only what changed)
        let same = match (src.metadata(), dst.metadata()) {
            (Ok(a), Ok(b)) => a.len() == b.len() && a.modified().ok() <= b.modified().ok(),
            _ => false,
        };
        if !same { std::fs::copy(&src, &dst).with_context(|| format!("copying {}", src.display()))?; }
    }
    Ok(())
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { files_under(&p, out); } else { out.push(p); }
    }
}

/// a script the conversion wrote for Fraymakers: its translated behaviour and its translated
/// stats. the colours it wrote (`...Costumes`) are the project's own, like its pictures.
fn is_translated(script: &Path) -> bool {
    let meta: Value = std::fs::read_to_string(format!("{}.meta", script.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    script.extension().is_some_and(|x| x == "hx") && !meta["id"].as_str().unwrap_or("").ends_with("Costumes")
}

/// where an SSF2-native project keeps what its package declares, one file a fighter.
fn stats_dir(project_dir: &Path) -> PathBuf { project_dir.join("library/stats") }

/// import an SSF2 package as a project native to SSF2: the structure in the editor's format, the
/// package's own code in place of scripts, the package kept in `source/`. the options are a
/// conversion's. a Fraymakers-native project already at the destination is left alone.
pub fn import(mut opts: ConvertOptions) -> Result<ConversionSummary> {
    let (input, output) = (opts.input.clone(), opts.output.clone());
    let staging = output.join(format!(".import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    opts.output = staging.clone();
    let done = (|| -> Result<ConversionSummary> {
        // (what the package declares is written out as the conversion reads it)
        let declared = staging.join(".declared");
        let mut summary = { let _keep = ssf2_converter::declared::record_into(&declared); run_conversion(opts)? };
        let made = summary.project_dir.clone();
        let rel = made.strip_prefix(&staging).map_err(|_| anyhow!("the conversion wrote outside its folder"))?.to_path_buf();
        if rel.as_os_str().is_empty() { bail!("import: this package converts into several projects; import one fighter of it with --name"); }
        let dest = output.join(&rel);
        if dest.exists() && native_of(&dest) != Native::Ssf2 {
            bail!("import: {} already holds a project native to Fraymakers. import under another id (--id), or move that project", dest.display());
        }
        // the stats, as the package states them
        copy_tree(&declared, &stats_dir(&made), &|_| false)?;
        // the code: every script translated for Fraymakers goes, and the package's own classes come in its place
        let scripts = made.join("library/scripts");
        let mut all = Vec::new();
        files_under(&scripts, &mut all);
        for f in all.iter().filter(|f| is_translated(f)) {
            let _ = std::fs::remove_file(f);
            let _ = std::fs::remove_file(format!("{}.meta", f.display()));
        }
        let raw = std::fs::read(&input)?;
        let swf_bytes = ssf2_converter::ssf::decompress(&raw).unwrap_or(raw.clone());
        let swf = ssf2_converter::swf_parser::parse(&swf_bytes)?;
        let source = scripts.join("Source");
        std::fs::create_dir_all(&source)?;
        let mut classes = 0;
        for block in &swf.abc_blocks {
            let Ok(abc) = ssf2_converter::abc_parser::parse(block) else { continue };
            for class in &abc.classes {
                let name: String = class.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
                if name.is_empty() { continue; }
                let file = source.join(format!("{name}.hx"));
                std::fs::write(&file, crate::ssf2::class_text(&abc, class))?;
                std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                    "export": false, "guid": ssf2_converter::uuid_gen::det_uuid(&format!("source:{}", class.name)), "id": format!("source_{name}"),
                    "language": "as3", "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
                classes += 1;
            }
        }
        // the package itself, which is where its code is read from when the project is published
        let kept = made.join("source");
        std::fs::create_dir_all(&kept)?;
        let file = input.file_name().ok_or_else(|| anyhow!("the input has no file name"))?;
        std::fs::write(kept.join(file), &raw)?;
        std::fs::write(made.join(TAG), serde_json::to_string_pretty(&json!({
            "native": Native::Ssf2.name(), "source": format!("source/{}", file.to_string_lossy()), "from": std::fs::canonicalize(&input).unwrap_or(input.clone()).display().to_string(), "classes": classes }))?)?;
        let _ = std::fs::remove_dir_all(made.join("build"));
        if dest.exists() { std::fs::remove_dir_all(&dest)?; }
        if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::rename(&made, &dest)?;
        summary.fraytools_files = summary.fraytools_files.iter().map(|f| f.strip_prefix(&staging).map(|r| output.join(r)).unwrap_or_else(|_| f.clone())).collect();
        summary.project_dir = dest;
        Ok(summary)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// the project to pack for Fraymakers. one native to Fraymakers is itself. one native to SSF2 is
/// built in its `build/fraymakers` folder: everything of the project as it stands (its entities,
/// pictures, sounds, colours, manifest), with its code and its stats translated: the code from the
/// package kept in it, the stats from the project's own files. the translation is kept in
/// `build/translated` and done again only when the package or those files change.
pub fn for_fraymakers(project: &Path) -> Result<PathBuf> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    if native_of(dir) != Native::Ssf2 { return Ok(project.to_path_buf()); }
    let t = tag(dir);
    let source = dir.join(t["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?);
    let stem = project.file_stem().and_then(|s| s.to_str()).ok_or_else(|| anyhow!("the project has no name"))?.to_string();
    let translated = dir.join("build/translated");
    // (the translation is of the package's code and of the stats the project holds: it is done again when either changes)
    let mut inputs = vec![source.clone()];
    files_under(&stats_dir(dir), &mut inputs);
    inputs.sort();
    let stamp = inputs.iter().map(|f| format!("{}:{}:{}", f.display(), f.metadata().map(|m| m.len()).unwrap_or(0),
        f.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis())))
        .chain([env!("CARGO_PKG_VERSION").to_string()]).collect::<Vec<_>>().join("|");
    if std::fs::read_to_string(translated.join("stamp")).ok().as_deref() != Some(stamp.as_str()) {
        let _ = std::fs::remove_dir_all(&translated);
        let mut opts = ConvertOptions::new(&source);
        opts.output = translated.clone();
        // (its costumes and what it borrows from the game are looked for where the package was imported from)
        let from = t["from"].as_str().map(PathBuf::from);
        opts.misc_ssf = from.as_ref().and_then(|f| f.parent()).map(|p| p.join("misc.ssf")).filter(|p| p.exists());
        opts.game = crate::config::Config::load().ssf2_app();
        { let _from = ssf2_converter::declared::read_from(&stats_dir(dir)); run_conversion(opts).context("translating the project's code and stats for Fraymakers")?; }
        std::fs::write(translated.join("stamp"), &stamp)?;
    }
    // (the conversion files the project under the id it works out, the same one the import did)
    let made = std::fs::read_dir(&translated)?.flatten().map(|e| e.path()).find(|p| p.join("library").is_dir())
        .or_else(|| translated.join("library").is_dir().then(|| translated.clone())).ok_or_else(|| anyhow!("the translation made no project"))?;
    let out = dir.join("build/fraymakers");
    // the project as it stands, less the package's own code, which Fraymakers cannot run
    copy_tree(&dir.join("library"), &out.join("library"), &|p| p.ends_with("scripts/Source") || p.ends_with("library/stats"))?;
    // and the translated code: every script the project does not hold itself
    let mut code = Vec::new();
    files_under(&made.join("library/scripts"), &mut code);
    for f in code {
        let rel = f.strip_prefix(made.join("library"))?;
        if dir.join("library").join(rel).exists() { continue; }
        let to = out.join("library").join(rel);
        if let Some(parent) = to.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::copy(&f, &to)?;
    }
    let built = out.join(format!("{stem}.fraytools"));
    if !built.exists() {
        let from = std::fs::read_dir(&made)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "fraytools")).ok_or_else(|| anyhow!("the translation made no project file"))?;
        std::fs::copy(from, &built)?;
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_says_which_game_it_is_native_to_and_only_translated_code_counts_as_code() {
        let dir = std::env::temp_dir().join(format!("peptide-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(native_of(&dir), Native::Fraymakers);
        mark_fraymakers(&dir, Path::new("a.ssf"));
        assert_eq!(native_of(&dir), Native::Fraymakers);
        std::fs::write(dir.join(TAG), r#"{ "native": "ssf2", "source": "source/a.ssf" }"#).unwrap();
        assert_eq!(native_of(&dir), Native::Ssf2);
        for (file, id) in [("Script.hx", "aScript"), ("HitboxStats.hx", "aHitboxStats"), ("Costumes.hx", "aCostumes")] {
            std::fs::write(dir.join(file), "").unwrap();
            std::fs::write(dir.join(format!("{file}.meta")), format!(r#"{{ "id": "{id}" }}"#)).unwrap();
        }
        assert!(is_translated(&dir.join("Script.hx")));
        assert!(is_translated(&dir.join("HitboxStats.hx")));
        assert!(!is_translated(&dir.join("Costumes.hx")));
        // a project native to Fraymakers is packed as it is
        std::fs::write(dir.join(TAG), r#"{ "native": "fraymakers" }"#).unwrap();
        assert_eq!(for_fraymakers(&dir.join("a.fraytools")).unwrap(), dir.join("a.fraytools"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

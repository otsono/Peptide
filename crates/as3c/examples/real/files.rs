//! where the real files are, and going over many of them at once

use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// what a check has to say: what it looked at, and everything that was wrong
pub struct Said { pub counts: String, pub wrong: Vec<String> }

/// the folder of packages by name, the installed game, and the few to convert whole (all of them, with none named)
pub struct Files { pub ssfs: PathBuf, pub app: PathBuf, pub only: Vec<String> }

impl Files {
    pub fn find() -> Result<Files, String> {
        let there = |d: &PathBuf| d.join("sandbag.ssf").is_file();
        let ssfs = match std::env::var_os("SSF2_SSFS_DIR") {
            Some(d) => Some(PathBuf::from(d)).filter(there),
            // (beside the repository, or beside the one this is a worktree of)
            None => Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().skip(2).map(|a| a.join("../ssf2-ssfs")).find(there),
        }.ok_or_else(|| match std::env::var("SSF2_SSFS_DIR") {
            Ok(d) => format!("no SSF2 packages in SSF2_SSFS_DIR ({d})"),
            Err(_) => "no SSF2 packages: put them in ../ssf2-ssfs beside the repository, or set SSF2_SSFS_DIR".into(),
        })?;
        // (the places player.rs looks in)
        let app = match test_content::shell().get("PEPTIDE_SSF2_APP") {
            Some(p) => vec![PathBuf::from(p)],
            None => {
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                let loose = std::fs::read_dir(home.join("Downloads")).into_iter().flatten().flatten().map(|e| e.path().join("SSF2.app"));
                [PathBuf::from("/Applications/SSF2.app"), home.join("Applications/SSF2.app")].into_iter().chain(loose).collect()
            }
        }.into_iter().find(|p| p.join("Contents/Resources/SSF2.swf").is_file() && p.join("Contents/Resources/data").is_dir())
            .ok_or("no SSF2 app: install it, or set PEPTIDE_SSF2_APP to a Mac's SSF2.app")?;
        Ok(Files { ssfs: ssfs.canonicalize().map_err(|e| e.to_string())?, app, only: vec![] })
    }
    /// those of `all` asked for by name, or all
    pub fn asked<T: Copy>(&self, all: &[T], name: impl Fn(&T) -> &str) -> Vec<T> {
        let some: Vec<T> = all.iter().filter(|t| self.only.iter().any(|o| o == name(t))).copied().collect();
        if some.is_empty() { all.to_vec() } else { some }
    }
    pub fn movie(&self) -> PathBuf { self.app.join("Contents/Resources/SSF2.swf") }
    pub fn data(&self) -> PathBuf { self.app.join("Contents/Resources/data") }
    pub fn ssf(&self, name: &str) -> PathBuf {
        let p = self.ssfs.join(format!("{name}.ssf"));
        assert!(p.is_file(), "no {}", p.display());
        p
    }
    pub fn swf(&self, name: &str) -> Vec<u8> { unpacked(&self.ssf(name)) }
    /// the folder's own packages, and its stages'
    pub fn folder(&self) -> Vec<PathBuf> { packages(&self.ssfs) }
    pub fn stages(&self) -> Vec<PathBuf> { packages(&self.ssfs.join("stages")) }
    pub fn game(&self) -> Vec<PathBuf> { packages(&self.data()) }
    pub fn all(&self) -> Vec<PathBuf> { [self.folder(), self.stages(), self.game()].concat() }
}

fn packages(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ssf")).collect();
    all.sort();
    assert!(all.len() > 30, "only {} packages in {}", all.len(), dir.display());
    all
}

pub fn unpacked(path: &Path) -> Vec<u8> {
    ssf2_converter::ssf::decompress(&std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()))
}

pub fn stem(path: &Path) -> String { path.file_stem().unwrap_or_default().to_string_lossy().into_owned() }

/// what `f` gives, or what it panicked with
pub fn caught<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| match e.downcast::<String>() {
        Ok(s) => *s,
        Err(e) => e.downcast_ref::<&str>().map_or("it panicked".into(), |s| s.to_string()),
    })
}

/// `f` on each, several at once: what it gives of those it did not fail on, and what was wrong, under each one's name
pub fn each<'a, T: Sync, R: Send>(all: &'a [T], name: impl Fn(&T) -> String + Sync, f: impl Fn(&'a T, &mut Vec<String>) -> R + Sync) -> (Vec<R>, Vec<String>) {
    let ran: Vec<(Option<R>, Vec<String>)> = all.par_iter().map(|t| {
        let mut wrong = vec![];
        let got = caught(|| f(t, &mut wrong)).map_err(|e| wrong.push(e)).ok();
        (got, wrong.into_iter().map(|w| format!("{}: {w}", name(t))).collect())
    }).collect();
    let (got, wrong): (Vec<_>, Vec<_>) = ran.into_iter().unzip();
    (got.into_iter().flatten().collect(), wrong.concat())
}

pub fn each_file<R: Send>(all: &[PathBuf], f: impl Fn(&Path, &mut Vec<String>) -> R + Sync) -> (Vec<R>, Vec<String>) {
    each(all, |p| stem(p), |p, wrong| f(p, wrong))
}

/// a folder of its own, gone with it
pub fn temp() -> tempfile::TempDir { tempfile::Builder::new().prefix("peptide-real-").tempdir().expect("a folder of its own") }

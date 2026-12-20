//! what a package declares for a fighter as numbers and names: its stats, each attack's boxes
//! and stats, each projectile's. a project native to SSF2 keeps these in its stats scripts, as
//! the package states them; a conversion can be told to write them out as files
//! (`<fighter>.json`, `record_into`) or to take them from such files in place of what the
//! package says (`read_from`), so that a value changed in the project is the one that is translated.

use crate::abc_parser::{AttackData, CharStats, ProjectileData};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Default)]
pub struct Declared {
    #[serde(default)]
    pub stats: Option<CharStats>,
    #[serde(default)]
    pub attacks: BTreeMap<String, AttackData>,
    #[serde(default)]
    pub projectiles: BTreeMap<String, ProjectileData>,
}

enum Mode { Record(PathBuf), Read(PathBuf) }
static MODE: Mutex<Option<Mode>> = Mutex::new(None);

/// the script a conversion wrote for a fighter or for one of its projectiles, and what of the
/// package that script was made from. a project that keeps the package's own code and values in
/// place of the translated scripts puts each where this says its translation went.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// the fighter, by the id its package knows it by
    pub fighter: String,
    /// the projectile's declaration, by the name the fighter declares it under; none for a
    /// projectile it declares nothing of, and for the fighter itself
    pub projectile: Option<String>,
    /// whether it is one of the fighter's projectiles
    pub of_projectile: bool,
    /// the class the package runs it by, where the package has one of its own
    pub class: Option<String>,
    /// the class of the clip that is its art
    pub clip: Option<String>,
    /// its translated script, within the project's `library/scripts` (the project's own folder
    /// can be renamed before the conversion ends)
    pub script: PathBuf,
}
static LINKS: Mutex<Vec<Link>> = Mutex::new(Vec::new());

/// noted while a conversion's values are being written out (`record_into`)
pub(crate) fn link(l: Link) {
    if !matches!(MODE.lock().ok().as_deref(), Some(Some(Mode::Record(_)))) { return }
    if let Ok(mut all) = LINKS.lock() { all.push(l); }
}

/// the links noted since they were last taken, in the order the conversion wrote the scripts
pub fn links() -> Vec<Link> { LINKS.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default() }

/// in force until dropped.
pub struct Guard;
impl Drop for Guard {
    fn drop(&mut self) { if let Ok(mut m) = MODE.lock() { *m = None; } }
}

/// every fighter read from here on has what its package declares written into `dir`.
pub fn record_into(dir: &Path) -> Guard {
    if let Ok(mut l) = LINKS.lock() { l.clear(); }
    if let Ok(mut m) = MODE.lock() { *m = Some(Mode::Record(dir.to_path_buf())); }
    Guard
}

/// every fighter read from here on with a file in `dir` takes what that file declares.
pub fn read_from(dir: &Path) -> Guard {
    if let Ok(mut m) = MODE.lock() { *m = Some(Mode::Read(dir.to_path_buf())); }
    Guard
}

fn file(dir: &Path, fighter: &str) -> PathBuf {
    let name: String = fighter.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    dir.join(format!("{name}.json"))
}

/// a reading of ANOTHER package (one a fighter borrows a clip from) made while this is in force:
/// what that package declares is its own, so it is neither written into this project's files nor
/// taken from them.
pub(crate) fn outside<T>(read: impl FnOnce() -> T) -> T {
    let held = MODE.lock().ok().and_then(|mut m| m.take());
    let out = read();
    if let (Some(mode), Ok(mut m)) = (held, MODE.lock()) { *m = Some(mode); }
    out
}

/// called as a fighter's declared values have been read out of its package.
pub(crate) fn apply(fighter: &str, attacks: &mut BTreeMap<String, AttackData>, projectiles: &mut BTreeMap<String, ProjectileData>, stats: &mut Option<CharStats>) {
    let Ok(mode) = MODE.lock() else { return };
    match mode.as_ref() {
        Some(Mode::Record(dir)) => {
            let all = Declared { stats: stats.clone(), attacks: attacks.clone(), projectiles: projectiles.clone() };
            if std::fs::create_dir_all(dir).is_ok() {
                if let Ok(text) = serde_json::to_string_pretty(&all) { let _ = std::fs::write(file(dir, fighter), text); }
            }
        }
        Some(Mode::Read(dir)) => {
            let Ok(text) = std::fs::read_to_string(file(dir, fighter)) else { return };
            match serde_json::from_str::<Declared>(&text) {
                Ok(all) => { *stats = all.stats; *attacks = all.attacks; *projectiles = all.projectiles; }
                Err(e) => log::warn!("{}: not read ({e}); the package's own values are used", file(dir, fighter).display()),
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_recorded_is_what_is_read_back_and_a_changed_value_is_the_one_taken() {
        let dir = std::env::temp_dir().join(format!("peptide-declared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut stats = Some(CharStats { values: BTreeMap::from([("weight".to_string(), 90.0)]), names: BTreeMap::new() });
        let mut attacks = BTreeMap::from([("a".to_string(), AttackData { hitboxes: vec![BTreeMap::from([("damage".to_string(), 3.0)])], stats: BTreeMap::new(), source: String::new() })]);
        let mut projectiles = BTreeMap::new();
        { let _g = record_into(&dir); apply("zelda", &mut attacks, &mut projectiles, &mut stats); }
        let text = std::fs::read_to_string(file(&dir, "zelda")).unwrap().replace("3.0", "7.0");
        std::fs::write(file(&dir, "zelda"), text).unwrap();
        { let _g = read_from(&dir); apply("zelda", &mut attacks, &mut projectiles, &mut stats); apply("other", &mut attacks, &mut projectiles, &mut stats); }
        assert_eq!(attacks["a"].hitboxes[0]["damage"], 7.0);
        assert_eq!(stats.unwrap().values["weight"], 90.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

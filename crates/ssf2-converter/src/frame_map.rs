//! which of a package's clips each converted animation shows, and which of that clip's frames each
//! of the animation's frames is. a project native to SSF2 keeps the clips' own frame code on its
//! animations' frames by this, and puts code changed there back into those clips when it is
//! published. a conversion records it while `record` is held.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Shown {
    /// the entity file the animation is in
    pub entity: PathBuf,
    pub anim: String,
    /// the animation's `$id` in the project, which a new name leaves it
    #[serde(default)]
    pub id: String,
    /// the clip's class (`pkg.Name`)
    pub class: String,
    /// the clip frame (1-based) each source frame of the animation shows, in order
    pub frames: Vec<u32>,
    /// engine frames to a source frame
    pub step: u32,
}

static SEEN: Mutex<Option<Vec<Shown>>> = Mutex::new(None);

/// recording until dropped; `take` gives what was recorded.
pub struct Guard;
impl Drop for Guard {
    fn drop(&mut self) { if let Ok(mut s) = SEEN.lock() { *s = None; } }
}

pub fn record() -> Guard {
    if let Ok(mut s) = SEEN.lock() { *s = Some(Vec::new()); }
    Guard
}

/// what was recorded so far, emptied.
pub fn take() -> Vec<Shown> {
    SEEN.lock().ok().and_then(|mut s| s.as_mut().map(std::mem::take)).unwrap_or_default()
}

pub(crate) fn seen(shown: Shown) {
    if let Ok(mut s) = SEEN.lock() { if let Some(v) = s.as_mut() { v.push(shown); } }
}

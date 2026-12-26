//! what a launch is told through the environment about its injections, read and set here alone.
//! a test keeps its own on its own thread: it neither reads the shell's nor changes another test's.

use std::path::PathBuf;

#[cfg(test)]
thread_local! { static SET: std::cell::RefCell<std::collections::HashMap<String, String>> = Default::default(); }

#[cfg(not(test))]
pub fn get(name: &str) -> Option<String> { std::env::var(name).ok() }
#[cfg(test)]
pub fn get(name: &str) -> Option<String> { SET.with(|s| s.borrow().get(name).cloned()) }

#[cfg(not(test))]
pub fn set(name: &str, value: Option<&str>) {
    match value {
        Some(v) => std::env::set_var(name, v),
        None => std::env::remove_var(name),
    }
}
#[cfg(test)]
pub fn set(name: &str, value: Option<&str>) {
    SET.with(|s| match value {
        Some(v) => { s.borrow_mut().insert(name.into(), v.into()); }
        None => { s.borrow_mut().remove(name); }
    });
}

/// where Peptide keeps what is the user's own; a test has an empty place
pub fn kept_in() -> PathBuf {
    if cfg!(test) { return std::env::temp_dir().join(format!("peptide-nothing-kept-{}", std::process::id())); }
    dirs::config_dir().unwrap_or_default().join("peptide")
}

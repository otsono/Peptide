//! the editor's page and the Fraymakers half of a plugin are JavaScript to these tests, run in node

use std::ffi::OsStr;

/// what `node <args>` prints. it is needed: a test that has no node to run fails
pub fn run<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) -> String {
    let out = std::process::Command::new("node").args(args).output()
        .unwrap_or_else(|e| panic!("these tests run the page's JavaScript in node, which did not start ({e}): install Node.js (nodejs.org) and see that `node` is on the PATH"));
    let (said, wrong) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "node: {}\n{wrong}\n{said}", out.status);
    said
}

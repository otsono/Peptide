// vendored from hydroper/as3parser 1.0.25 (Apache-2.0), changed to build on stable rust and to take a byte-order mark:
// its `macro` items are `macro_rules!` here. see README.md.
#![allow(warnings, clippy::all)]

pub mod tree;
pub mod compilation_unit;
pub mod diagnostics;
pub mod operator;
pub mod parser;
pub mod util;

pub mod ns;
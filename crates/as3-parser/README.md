# as3_parser (vendored)

the ActionScript 3 parser by hydroper, [hydroper/as3parser](https://github.com/hydroper/as3parser)
1.0.25, Apache-2.0, copyright 2024 hydroper. kept here because the published crate needs nightly
rust. two changes: its `macro` items (`diagarg`, `impl_semantics_*`) are written as
`macro_rules!`, and a byte-order mark reads as whitespace. peptide's AS3 compiler (`crates/as3c`) reads source with it.

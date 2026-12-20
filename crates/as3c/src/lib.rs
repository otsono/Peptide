//! Peptide's ActionScript 3 compiler: AS3 source to the bytecode Flash and AIR run, written in
//! rust so nothing has to be installed to build it.
//!
//! the source is read by the vendored `as3_parser`, compiled here into an ABC block
//! (`ssf2_converter::abc_codec`'s model), and written out by that codec. `movie` wraps a block as
//! a SWF whose main class is one of the compiled classes.

#[cfg(target_os = "macos")]
pub mod air;
mod code;
mod gen;
mod pool;
mod transplant;
mod narrow;
pub mod literal;

pub use gen::Source;
pub use transplant::{compile_into, into_package, Changed};
pub use narrow::{changed_members, Narrowed};

/// compiles the sources into one ABC block. the errors name file, line and column.
pub fn compile(sources: &[Source]) -> Result<ssf2_converter::abc_codec::Abc, Vec<String>> {
    gen::compile(sources)
}

/// compiles the sources into ABC bytes
pub fn compile_bytes(sources: &[Source]) -> Result<Vec<u8>, Vec<String>> {
    compile(sources).map(|abc| ssf2_converter::abc_codec::write(&abc))
}

/// as `compile_bytes`, beside the classes named (`pkg.Name`) that another block of the package defines
pub fn compile_beside(beside: &[String], sources: &[Source]) -> Result<Vec<u8>, Vec<String>> {
    gen::compile_beside(beside, sources).map(|abc| ssf2_converter::abc_codec::write(&abc))
}

/// a SWF that runs the block, `main` (`pkg.Name` or `Name`) as its main class
pub fn movie(abc: &[u8], main: &str, swf_version: u8) -> anyhow::Result<Vec<u8>> {
    use swf::*;
    let header = Header {
        compression: Compression::Zlib,
        version: swf_version,
        stage_size: Rectangle { x_min: Twips::ZERO, x_max: Twips::from_pixels(800.0), y_min: Twips::ZERO, y_max: Twips::from_pixels(600.0) },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let main_name = SwfStr::from_utf8_str(main);
    let tags = vec![
        Tag::FileAttributes(FileAttributes::IS_ACTION_SCRIPT_3),
        Tag::DoAbc2(DoAbc2 { flags: DoAbc2Flag::LAZY_INITIALIZE, name: SwfStr::from_utf8_str(""), data: abc }),
        Tag::SymbolClass(vec![SymbolClassLink { id: 0, class_name: main_name }]),
        Tag::ShowFrame,
    ];
    let mut out = Vec::new();
    write_swf(&header, &tags, &mut out)?;
    Ok(out)
}

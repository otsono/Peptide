//! compiles .as files and reports errors: `cargo run -p as3c --example check -- a.as b.as`
fn main() {
    let sources: Vec<as3c::Source> = std::env::args().skip(1).map(|p| as3c::Source { text: std::fs::read_to_string(&p).unwrap(), path: p }).collect();
    match as3c::compile_bytes(&sources) {
        Ok(b) => println!("ok, {} bytes", b.len()),
        Err(e) => { for l in e { println!("{l}"); } std::process::exit(1); }
    }
}

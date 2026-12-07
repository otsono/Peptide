//! compiles .as files into the test app's movie: `cargo run -p as3c --example try -- Main a.as b.as`
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let main = &args[0];
    let sources: Vec<as3c::Source> = args[1..].iter().map(|p| as3c::Source { path: p.clone(), text: std::fs::read_to_string(p).unwrap() }).collect();
    let abc = as3c::compile_bytes(&sources).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let swf = as3c::movie(&abc, main, 29).unwrap();
    let home = std::env::var("HOME").unwrap();
    std::fs::write(format!("{home}/Library/Caches/peptide-as3c/AS3Test.app/Contents/Resources/test.swf"), &swf).unwrap();
    std::fs::write("/tmp/ours.swf", &swf).unwrap();
}

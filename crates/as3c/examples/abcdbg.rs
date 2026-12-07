//! prints a movie's DoAbc2 as the swf crate reads it
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let data = std::fs::read(p).unwrap();
    let buf = swf::decompress_swf(&data[..]).unwrap();
    let s = swf::parse_swf(&buf).unwrap();
    for t in &s.tags {
        if let swf::Tag::DoAbc2(a) = t {
            let abc = swf::avm2::read::Reader::new(a.data).read().unwrap();
            println!("{:#?}", abc);
        }
    }
}

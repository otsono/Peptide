//! what a save back to SSF2 rests on: a movie read into tags and written out again holds the same
//! tags. the movie has every kind of tag packages have (`test_content::blocks::every_tag`).

use std::collections::BTreeSet;
use swf::Tag;
use test_content::blocks;

fn movie() -> Vec<u8> { blocks::every_tag(&[blocks::nothing(), blocks::every_kind(), test_content::api().block.clone()]) }

fn kind(tag: &Tag) -> String { format!("{tag:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string() }

/// each tag on its own, written and read back, a clip's own tags one by one as well: what each of
/// them is, and how each that does not come back the same went wrong
fn alone(tags: &[Tag], version: u8, kinds: &mut BTreeSet<String>, faults: &mut Vec<String>) {
    for tag in tags {
        kinds.insert(kind(tag));
        if let Tag::DefineSprite(s) = tag { alone(&s.tags, version, kinds, faults); }
        let mut out = Vec::new();
        if let Err(e) = swf::write::write_tag(tag, version, &mut out) { faults.push(format!("{}: did not write ({e})", kind(tag))); continue }
        let mut reader = swf::read::Reader::new(&out, version);
        match reader.read_tag() {
            Err(e) => faults.push(format!("{}: did not read back ({e})", kind(tag))),
            // (held as text, so a number that is none does not differ from itself)
            Ok(back) if format!("{back:?}") != format!("{tag:?}") => faults.push(format!("{}: read back different\n{tag:?}\n{back:?}", kind(tag))),
            Ok(_) if !reader.get_ref().is_empty() => faults.push(format!("{}: {} bytes past its end", kind(tag), reader.get_ref().len())),
            Ok(_) => {}
        }
    }
}

#[test]
fn every_kind_of_tag_is_written_as_it_was_read() {
    let bytes = movie();
    let buf = swf::decompress_swf(&bytes[..]).expect("a movie");
    let parsed = swf::parse_swf(&buf).expect("its tags");
    let (mut kinds, mut faults) = (BTreeSet::new(), Vec::new());
    alone(&parsed.tags, parsed.header.version(), &mut kinds, &mut faults);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert_eq!(kinds.iter().map(String::as_str).collect::<Vec<_>>(), [
        "CsmTextSettings", "DefineBinaryData", "DefineBits", "DefineBitsJpeg2", "DefineBitsJpeg3", "DefineBitsLossless", "DefineButton2", "DefineEditText", "DefineFont2",
        "DefineFontAlignZones", "DefineFontName", "DefineMorphShape", "DefineScalingGrid", "DefineSceneAndFrameLabelData", "DefineShape", "DefineSound", "DefineSprite", "DefineText", "DefineText2",
        "DoAbc", "DoAbc2", "FileAttributes", "FrameLabel", "JpegTables", "Metadata", "PlaceObject", "RemoveObject", "SetBackgroundColor", "ShowFrame", "SoundStreamHead2", "StartSound", "SymbolClass",
    ]);
    // (and the parts those come with are in them as read, so the writer had them to lose)
    let all = format!("{:?}", parsed.tags);
    for part in ["DropShadowFilter {", "BlurFilter {", "GlowFilter {", "BevelFilter {", "GradientGlowFilter(", "ColorMatrixFilter {", "blend_mode: Some(Add)", "clip_depth: Some(9)", "is_visible: Some(false)", "is_bitmap_cached: Some(true)",
        "ratio: Some(32768)", "action: Replace(21)", "action: Modify", "has_image: true", "FocalGradient {", "RadialGradient(", "Bitmap { id: 65535", "new_styles: Some(", "CurvedEdge {", "miter_limit: 2.5", "spread: Reflect", "interpolation: LinearRgb",
        "version: 4, id: 5", "is_anchor: true", "envelope: Some(", "ColorMap8 {", "Rgb15", "Rgb32", "max_length: 12", "alpha_data: [4, 4, 4, 4]"] {
        assert!(all.contains(part), "{part}");
    }
}

/// the whole movie the same way, in each of the ways a movie may be packed
#[test]
fn a_movie_read_and_written_again_holds_the_same_tags() {
    let bytes = movie();
    let read = |bytes: &[u8]| {
        let buf = swf::decompress_swf(bytes).expect("a movie");
        let parsed = swf::parse_swf(&buf).expect("its tags");
        (parsed.header.swf_header().clone(), parsed.tags.iter().map(|t| format!("{t:?}")).collect::<Vec<_>>())
    };
    let buf = swf::decompress_swf(&bytes[..]).unwrap();
    let parsed = swf::parse_swf(&buf).unwrap();
    let (header, tags) = read(&bytes);
    assert_eq!((header.version, header.frame_rate.to_f32(), header.num_frames, header.stage_size.x_max.to_pixels(), tags.len()), (10, 24.5, 2, 640.0, 37));
    for compression in [swf::Compression::None, swf::Compression::Zlib] {
        let mut out = Vec::new();
        swf::write_swf(&swf::Header { compression, ..header.clone() }, &parsed.tags, &mut out).expect("written again");
        let (again, back) = read(&out);
        assert_eq!((again.version, again.frame_rate, again.num_frames, again.stage_size), (header.version, header.frame_rate, header.num_frames, header.stage_size));
        assert_eq!(back.iter().zip(&tags).position(|(a, b)| a != b), None);
        assert_eq!(back.len(), tags.len());
    }
}

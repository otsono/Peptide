//! a package's exported clips drawn frame by frame, the way the editor brings one in. the clips are
//! squares of flat colours, so what each frame shows is known to the pixel.

use ssf2_converter::clip_frames::{abcs_of, clips, nested, render, render_def, ClipDef, Frames, Mode, Play};
use ssf2_converter::clip_write::write_plays;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use test_content::{placed, rect, timeline, Clip, Parts};

const GREY: [u8; 3] = [100, 100, 100];
/// the lamp's four frames, whose third stops it, and the flag's two, which nothing stops
const LAMP: [[u8; 3]; 4] = [[200, 10, 20], [30, 180, 40], [50, 60, 220], [240, 230, 70]];
const FLAG: [[u8; 3]; 2] = [[250, 150, 5], [5, 90, 80]];
/// each over the grey: c * 100 / 255 multiplied, 255 - (255 - c) * 155 / 255 screened
const LAMP_MULTIPLIED: [[u8; 3]; 4] = [[78, 4, 8], [12, 71, 16], [20, 24, 86], [94, 90, 27]];
const FLAG_MULTIPLIED: [[u8; 3]; 2] = [[98, 59, 2], [2, 35, 31]];
const LAMP_SCREENED: [[u8; 3]; 4] = [[222, 106, 112], [118, 209, 124], [130, 136, 234], [246, 240, 143]];
const FLAG_SCREENED: [[u8; 3]; 2] = [[252, 191, 103], [103, 155, 149]];

/// `Show`: six frames of a grey board with a lamp at its top left and a flag at (20, 5) in it.
/// `Spark`: three frames, a square 10 further along in each. `Nothing`: a frame with only a box on it
fn movie() -> &'static [u8] {
    static ONE: OnceLock<Vec<u8>> = OnceLock::new();
    ONE.get_or_init(|| {
        let square = |rgb: [u8; 3]| vec![rect(1, [0.0, 0.0, 10.0, 10.0], rgb)];
        let clip = |class: Option<&str>, frames: Vec<_>| Clip { class: class.map(String::from), frames, labels: BTreeMap::new() };
        let mut hit = placed(4, 1, 2.0, 2.0, "attackBox");
        hit.matrix[0] = 9.0;
        let parts = Parts { clips: vec![
            clip(Some("show_fla.Lamp_1"), LAMP.iter().map(|c| square(*c)).collect()),
            clip(None, FLAG.iter().map(|c| square(*c)).collect()),
            clip(Some("Show"), vec![vec![rect(1, [0.0, 0.0, 40.0, 20.0], GREY), placed(2, 0, 0.0, 0.0, ""), placed(3, 1, 20.0, 5.0, "flag"), hit.clone()]; 6]),
            clip(Some("Spark"), (0..3).map(|f| { let x = f as f64 * 10.0; vec![rect(1, [x, 0.0, x + 5.0, 5.0], LAMP[f])] }).collect()),
            clip(Some("Nothing"), vec![vec![hit]]),
        ], ..Parts::default() };
        test_content::swf(parts, &[
            timeline("Main", "", &[]), timeline("show_fla.Lamp_1", "", &[(2, "stop();".into())]), timeline("Show", "", &[]), timeline("Spark", "", &[]), timeline("Nothing", "", &[]),
        ])
    })
}

fn with<T>(bytes: &[u8], f: impl FnOnce(&swf::Swf, &[ssf2_converter::abc_parser::AbcFile]) -> T) -> T {
    let buf = swf::decompress_swf(bytes).unwrap();
    f(&swf::parse_swf(&buf).unwrap(), &abcs_of(bytes))
}

fn draw(bytes: &[u8], def: &ClipDef) -> Frames { with(bytes, |swf, abcs| render_def(swf, abcs, def).unwrap()) }

/// what is shown at a point of the clip, frame by frame, each colour within one of what is asked
#[track_caller]
fn shows(f: &Frames, (x, y): (u32, u32), want: &[[u8; 3]]) {
    let got: Vec<[u8; 4]> = f.pictures.iter().map(|p| p.get_pixel(x, y).0).collect();
    let near = |g: &[u8; 4], w: &[u8; 3]| g[3] == 255 && g.iter().zip(w).all(|(a, b)| a.abs_diff(*b) <= 1);
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(g, w)| near(g, w)), "at {x},{y}: {got:?}, not {want:?}");
}
const AT_LAMP: (u32, u32) = (5, 5);
const AT_FLAG: (u32, u32) = (25, 10);
fn pick<const N: usize, const M: usize>(of: [[u8; 3]; N], frames: [usize; M]) -> [[u8; 3]; M] { frames.map(|i| of[i]) }

#[test]
fn every_exported_clip_draws_its_frames_on_one_canvas() {
    with(movie(), |swf, abcs| {
        let all: Vec<(String, u16)> = clips(swf).into_iter().map(|c| (c.name, c.frames)).collect();
        let named = |n: &str, f| (n.to_string(), f);
        assert_eq!(all, [named("show_fla.Lamp_1", 4), named("Show", 6), named("Spark", 3), named("Nothing", 1)]);
        // three squares 5 across at 0, 10 and 20: every picture is as large as all of them need
        let spark = render(swf, abcs, "Spark").unwrap();
        assert_eq!((spark.origin, spark.rate), ((0.0, 0.0), 30.0));
        for (i, p) in spark.pictures.iter().enumerate() {
            assert_eq!(p.dimensions(), (25, 5));
            for (n, x) in [2, 12, 22].into_iter().enumerate() {
                let [r, g, b] = LAMP[i];
                assert_eq!(p.get_pixel(x, 2).0, if n == i { [r, g, b, 255] } else { [0; 4] }, "frame {i} at {x}");
            }
        }
        // (the box is the game's to read: neither drawn nor given room)
        let show = render(swf, abcs, "Show").unwrap();
        assert!(show.pictures.iter().all(|p| p.dimensions() == (40, 20)));
        assert!(render(swf, abcs, "Nothing").is_err_and(|e| e.to_string() == "Nothing draws nothing"));
        assert!(render(swf, abcs, "Gone").is_err_and(|e| e.to_string().contains("no clip named Gone")));
    });
}

#[test]
fn a_nested_clip_plays_as_it_is_set_to_and_a_clip_draws_the_frames_asked_for() {
    let def = ClipDef::of("Show");
    let (frames, kids) = with(movie(), |swf, _| nested(swf, &def, &[]).unwrap());
    assert_eq!(frames, 6);
    let said: Vec<_> = kids.iter().map(|k| (k.depth, k.frames, k.name.as_deref(), k.class.as_deref())).collect();
    assert_eq!(said, [(2, 4, None, Some("show_fla.Lamp_1")), (3, 2, Some("flag"), None)]);
    // left to themselves: the lamp stops on its third frame, the flag goes round
    let scripted = draw(movie(), &def);
    shows(&scripted, AT_LAMP, &pick(LAMP, [0, 1, 2, 2, 2, 2]));
    shows(&scripted, AT_FLAG, &pick(FLAG, [0, 1, 0, 1, 0, 1]));
    shows(&scripted, (15, 15), &[GREY; 6]);
    for (mode, first, lamp) in [(Mode::Single, 3, [3, 3, 3, 3, 3, 3]), (Mode::Loop, 2, [2, 3, 0, 1, 2, 3]), (Mode::Once, 1, [1, 2, 3, 3, 3, 3])] {
        let mut set = def.clone();
        set.nested.insert(kids[0].key.clone(), Play { mode, first, blend: None });
        let drawn = draw(movie(), &set);
        shows(&drawn, AT_LAMP, &pick(LAMP, lamp));
        shows(&drawn, AT_FLAG, &pick(FLAG, [0, 1, 0, 1, 0, 1]));
    }
    // a range draws just those frames, the clips in it as far on as they would be
    let some = draw(movie(), &ClipDef { first: Some(1), last: Some(3), ..def.clone() });
    shows(&some, AT_LAMP, &pick(LAMP, [1, 2, 2]));
    shows(&some, AT_FLAG, &pick(FLAG, [1, 0, 1]));
    // a clip nested in it can be drawn on its own, by the placement it is reached by
    let inner = draw(movie(), &ClipDef { path: vec![(kids[0].depth, kids[0].clip)], ..def });
    shows(&inner, AT_LAMP, &LAMP);
    assert_eq!(inner.pictures[0].dimensions(), (10, 10));
}

#[test]
fn a_package_with_its_clips_set_to_play_draws_as_the_editor_drew_them() {
    let def = ClipDef::of("Show");
    let kids = with(movie(), |swf, _| nested(swf, &def, &[]).unwrap().1);
    // nothing set: the package as it came
    let (same, said) = write_plays(movie(), std::slice::from_ref(&def)).unwrap();
    assert!(said.is_empty() && same == movie());
    // each way of playing, and a blend on a clip left to play itself
    for (mode, first, blend, lamp, flag) in [
        (Mode::Single, 1, None, pick(LAMP, [1; 6]), pick(FLAG, [1; 6])),
        (Mode::Once, 1, None, pick(LAMP, [1, 2, 3, 3, 3, 3]), pick(FLAG, [1; 6])),
        (Mode::Loop, 1, Some(swf::BlendMode::Screen), pick(LAMP_SCREENED, [1, 2, 3, 0, 1, 2]), pick(FLAG_SCREENED, [1, 0, 1, 0, 1, 0])),
        (Mode::Scripted, 0, Some(swf::BlendMode::Multiply), pick(LAMP_MULTIPLIED, [0, 1, 2, 2, 2, 2]), pick(FLAG_MULTIPLIED, [0, 1, 0, 1, 0, 1])),
    ] {
        let mut set = def.clone();
        for k in &kids { set.nested.insert(k.key.clone(), Play { mode, first, blend }); }
        let want = draw(movie(), &set);
        shows(&want, AT_LAMP, &lamp);
        shows(&want, AT_FLAG, &flag);
        let (written, said) = write_plays(movie(), &[set]).unwrap();
        assert_eq!(said, kids.iter().map(|k| format!("Show {}", k.key)).collect::<Vec<_>>(), "{mode:?}");
        // the written package, drawn with nothing set, is what the editor drew with it set
        assert_eq!(draw(&written, &def).pictures, want.pictures, "{mode:?}");
        // and every other clip of it is as it was
        assert_eq!(with(&written, |swf, _| clips(swf)), with(movie(), |swf, _| clips(swf)));
        for other in ["show_fla.Lamp_1", "Spark"] { assert_eq!(draw(&written, &ClipDef::of(other)).pictures, draw(movie(), &ClipDef::of(other)).pictures, "{mode:?} {other}"); }
    }
}

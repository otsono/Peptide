//! the player plays a sound as the converter writes it out, whichever way its package keeps it

use crate::pictures::told;
use ssf2_converter::sound_extractor::{decode, parse_sounds};
use swf::*;
use test_content::media::{kept, mp3, nellymoser, Coded, Mp3, Sides};

pub fn check() {
    let (quiet, loud, skipped) = (6, 9, 1105);
    let mut all: Vec<(String, Coded)> = vec![];
    for rate in [44100, 22050, 11025] {
        for sides in [Sides::One, Sides::Apart, Sides::Middle, Sides::Lean, Sides::MiddleLean] {
            for (checked, varies) in [(false, false), (true, true)] {
                let kind = Mp3 { rate, sides, checked, varies };
                all.push((format!("{kind:?}"), mp3(kind, quiet, loud, skipped)));
            }
        }
        // (one that says it stops before its last frame does)
        let mut short = mp3(Mp3 { rate, ..Mp3::PLAIN }, quiet, loud, skipped);
        short.samples -= 700;
        all.push((format!("{rate}, stopped early"), short));
    }
    all.push(("nellymoser".into(), nellymoser(40)));
    let names: Vec<String> = (0..all.len()).map(|n| format!("Heard{n}")).collect();
    let mut sources: Vec<as3c::Source> = names.iter().map(|c| as3c::Source { path: format!("{c}.as"),
        text: format!("package {{\n import flash.media.Sound;\n public class {c} extends Sound {{\n  public function {c}() {{ super(); }}\n }}\n}}\n") }).collect();
    let mut text = String::from("package {\n import flash.media.Sound;\n import flash.utils.ByteArray;\n public class Seen {\n");
    for n in 0..all.len() { text += &format!("  public var p{n}:String;\n"); }
    text += "  public function Seen() {\n";
    for n in 0..all.len() { text += &format!("   p{n} = hear(new Heard{n}());\n"); }
    text += r#"  }
  private function hear(what:Sound):String {
   var b:ByteArray = new ByteArray();
   // (a sound below 44100 comes a part at a time, whatever is asked for)
   var n:Number = 0; var got:Number = what.extract(b, 4096, 0);
   while (got > 0) { n += got; got = what.extract(b, 4096); }
   b.position = 0;
   var first:int = -1; var l:Number = 0; var r:Number = 0;
   for (var i:int = 0; i < n; i++) {
    var x:Number = b.readFloat(); var y:Number = b.readFloat();
    if (first < 0 && (x > 0.005 || x < -0.005 || y > 0.005 || y < -0.005)) { first = i; }
    l += x * x; r += y * y;
   }
   return [n, first, Math.sqrt(l / n), Math.sqrt(r / n)].join(" ");
  }
 }
}
"#;
    sources.push(as3c::Source { path: "Seen.as".into(), text });
    let tags = all.iter().enumerate().map(|(n, (_, s))| Tag::DefineSound(Sound { id: n as u16 + 1, num_samples: s.samples, data: kept(s.data.clone()),
        format: SoundFormat { compression: s.how, sample_rate: s.rate, is_stereo: s.stereo, is_16_bit: true } })).collect();
    let links: Vec<(u16, &str)> = names.iter().enumerate().map(|(n, c)| (n as u16 + 1, c.as_str())).collect();
    let swf = crate::pictures::movie(&sources, tags, &links);
    let said = told(swf.clone());
    let buf = decompress_swf(&swf[..]).unwrap();
    let sounds = parse_sounds(&parse_swf(&buf).unwrap());
    let mut wrong = vec![];
    for (n, ((what, _), name)) in all.iter().zip(&names).enumerate() {
        // (at 44100 a second: how many samples, the first that is heard, the strength of each side)
        let theirs: Vec<f64> = said.split(';').find_map(|f| f.strip_prefix(&format!("p{n}="))).unwrap().split(' ').map(|v| v.parse().unwrap()).collect();
        let pcm = decode(sounds.iter().find(|s| s.name == *name).unwrap()).unwrap();
        let (channels, k) = (pcm.channels as usize, 44100.0 / pcm.sample_rate as f64);
        let samples = (pcm.samples.len() / channels) as f64 * k;
        let side = |n: usize| pcm.samples.iter().skip(n % channels).step_by(channels).take((theirs[0] / k) as usize).map(|s| *s as f64 / 32768.0);
        let strength = |n: usize| (side(n).map(|s| s * s).sum::<f64>() / side(n).count() as f64).sqrt();
        let first = (0..2).filter_map(|n| side(n).position(|s| s.abs() > 0.005)).min().unwrap() as f64 * k;
        // (below 44100 the player gives no more once less than what it is asked for is left)
        let whole = if k == 1.0 { samples == theirs[0] } else { (0.0..4096.0).contains(&(samples - theirs[0])) };
        if !whole || first != theirs[1] || (0..2).any(|n| (strength(n) - theirs[2 + n]).abs() > 0.0005) {
            wrong.push(format!("{what}: {samples} samples from {first}, {:.5} and {:.5}, not {theirs:?}", strength(0), strength(1)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

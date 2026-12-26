//! a sound comes across at its own rate and length, and as the sound it is, from the formats SSF2
//! packages keep theirs in. the bytes are made by hand (`test_content::media`)

use crate::common::Project;
use std::f64::consts::TAU;
use test_content::media::{mp3, nellymoser, sounds_as, Coded, Mp3, Sides};
use test_content::Fighter;

/// a wav file's rate, channels and samples
fn wav(b: &[u8]) -> (u32, u16, Vec<i16>) {
    let long = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    assert_eq!((&b[..4], &b[36..40], long(40) as usize), (&b"RIFF"[..], &b"data"[..], b.len() - 44));
    (long(24), u16::from_le_bytes([b[22], b[23]]), b[44..].as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s)).collect())
}

/// how much of a sound's strength is within `around` of a frequency, 0 to 1
fn share(samples: &[i16], rate: f64, hz: f64, around: f64) -> f64 {
    let n = samples.len();
    let all: f64 = samples.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() * n as f64 / 2.0;
    let of = |k: usize| {
        let (c, s) = samples.iter().enumerate().fold((0.0, 0.0), |(c, s), (i, v)| { let at = TAU * (k * i % n) as f64 / n as f64; (c + *v as f64 * at.cos(), s + *v as f64 * at.sin()) });
        c * c + s * s
    };
    (1..n / 2).filter(|k| (*k as f64 * rate / n as f64 - hz).abs() <= around).map(of).sum::<f64>() / all
}

fn loudest(samples: &[i16]) -> i32 { samples.iter().map(|s| (*s as i32).abs()).max().unwrap() }

/// a fighter's sounds, one of each kind, as the files its project has
#[test]
fn a_fighters_sounds_come_across_from_the_formats_packages_use() {
    let names = ["rival_nelly", "rival_nelly8", "rival_nelly16", "rival_mp3"];
    let package = Fighter::rival().edit(|f| f.sounds = names.iter().map(|n| (n.to_string(), test_content::tone(200.0, 0.01))).collect()).package();
    let of = |how| { let mut s = nellymoser(8); (s.how, s.rate) = (how, 5512); s };
    let (quiet, loud, skipped) = (4, 8, 1105);
    let p = Project::convert(&[("rival", &sounds_as(&package, vec![(names[0], nellymoser(8)), (names[1], of(swf::AudioCompression::Nellymoser8Khz)), (names[2], of(swf::AudioCompression::Nellymoser16Khz)), (names[3], mp3(Mp3::PLAIN, quiet, loud, skipped))]))], |_| {});
    let read = |name: &str| wav(p.files.iter().find(|(f, _)| f.ends_with(&format!("/{name}.wav"))).unwrap_or_else(|| panic!("no {name}")).1);

    // (two of the formats have a rate of their own, whatever the tag says)
    for (name, want) in [(names[0], 22050), (names[1], 8000), (names[2], 16000)] {
        let (rate, channels, samples) = read(name);
        assert_eq!((rate, channels, samples.len()), (want, 1, 8 * 256), "{name}");
        // (the first half block only builds up, and nothing comes before it)
        assert!(loudest(&samples[128..256]) > 8000, "{name} starts with its first block");
        let steady = &samples[256..];
        let (hz, step) = (rate as f64 * 5.0 / 256.0, rate as f64 / 256.0);
        assert!(share(steady, rate as f64, hz, step / 2.0) > 0.95, "{name}: {}", share(steady, rate as f64, hz, step / 2.0));
        assert!((8000..32768).contains(&loudest(steady)), "{name}: {}", loudest(steady));
    }

    // the samples the sound says to leave out are gone from its start
    let (rate, channels, samples) = read(names[3]);
    assert_eq!((rate, channels, samples.len()), (44100, 1, (quiet + loud) * 1152 - skipped as usize));
    let starts = quiet * 1152 - skipped as usize;
    assert_eq!(loudest(&samples[..starts]), 0);
    let tone = &samples[starts + 1152..];
    // (line 11 of 576 between nothing and 22050: 440 Hz, moving by up to half the lines' own rate)
    assert!(share(tone, 44100.0, 440.2, 45.0) > 0.95, "{}", share(tone, 44100.0, 440.2, 45.0));
    assert!((1000..32768).contains(&loudest(tone)), "{}", loudest(tone));
    assert!(loudest(&samples[starts..starts + 1152]) > 1000, "it starts where the quiet ends");
}

/// MP3 of each version of the format, for one side and for two in each way it keeps two, checked
/// or not, at one bitrate or several
#[test]
fn an_mp3_comes_across_whichever_kind_it_is() {
    let mut kinds: Vec<Mp3> = [44100, 22050, 11025].into_iter().flat_map(|rate| [Sides::One, Sides::Apart, Sides::Middle, Sides::Lean, Sides::MiddleLean].map(|sides| Mp3 { rate, sides, ..Mp3::PLAIN })).collect();
    kinds.extend([(44100, Sides::Middle), (22050, Sides::One)].into_iter().flat_map(|(rate, sides)| [(true, false), (false, true), (true, true)].map(|(checked, varies)| Mp3 { rate, sides, checked, varies })));
    let (quiet, loud, skipped) = (4, 9, 1105);
    let names: Vec<String> = (0..kinds.len()).map(|n| format!("rival_mp3_{n}")).collect();
    let package = Fighter::rival().edit(|f| f.sounds = names.iter().map(|n| (n.clone(), test_content::tone(200.0, 0.01))).collect()).package();
    let sounds: Vec<(&str, Coded)> = names.iter().zip(&kinds).map(|(n, k)| (n.as_str(), mp3(*k, quiet, loud, skipped))).collect();
    let p = Project::convert(&[("rival", &sounds_as(&package, sounds))], |_| {});
    for (name, kind) in names.iter().zip(kinds) {
        let (rate, channels, samples) = wav(p.files.iter().find(|(f, _)| f.ends_with(&format!("/{name}.wav"))).unwrap_or_else(|| panic!("no {kind:?}")).1);
        let two = kind.sides != Sides::One;
        assert_eq!((rate, channels), (kind.rate as u32, 1 + two as u16), "{kind:?}");
        let side = |n: usize| samples.iter().skip(n).step_by(channels as usize).copied().collect::<Vec<i16>>();
        let sides = if two { vec![side(0), side(1)] } else { vec![side(0)] };
        let starts = quiet * kind.frame() - skipped as usize;
        let mut loudness = vec![];
        for s in &sides {
            assert_eq!(s.len(), (quiet + loud) * kind.frame() - skipped as usize, "{kind:?}");
            assert_eq!(loudest(&s[..starts]), 0, "{kind:?}");
            let tone = &s[starts + 1152..];
            loudness.push((tone.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / tone.len() as f64).sqrt());
            if loudness.last() == Some(&0.0) { continue }
            let hz = kind.rate as f64 / 2.0 / 576.0;
            assert!(share(tone, kind.rate as f64, 11.5 * hz, 1.2 * hz) > 0.95, "{kind:?}: {}", share(tone, kind.rate as f64, 11.5 * hz, 1.2 * hz));
        }
        let loud = loudness.iter().copied().fold(0.0, f64::max);
        assert!(loud > 700.0, "{kind:?}: {loudness:?}");
        // (the left's strength for the right's)
        match kind.sides {
            Sides::One => {}
            Sides::Apart => assert_eq!(loudness[1], 0.0, "{kind:?}"),
            Sides::Middle => assert_eq!(loudness[0], 0.0, "{kind:?}"),
            Sides::Lean | Sides::MiddleLean => assert!((loudness[0] / loudness[1] - kind.lean()).abs() < 0.01, "{kind:?}: {loudness:?}"),
        }
    }
}

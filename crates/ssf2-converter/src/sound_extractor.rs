/// Sound extraction from SSF2 .ssf files.
///
/// A package keeps its sounds as DefineSound tags, most of them Nellymoser, music as MP3.
/// Fraymakers plays WAV (and Ogg Vorbis for music), named by content id: we emit
/// `library/audio/<name>.wav` + `.wav.meta`.
///
/// Every codec is decoded here and music is encoded here, so converting runs no other program.

use anyhow::{Result, bail, Context};
use std::collections::BTreeMap;
use std::path::Path;

// ─── Sound format constants ───────────────────────────────────────────────────

const FMT_UNCOMPRESSED: u8 = 0;  // raw PCM, native (big) endian
const FMT_ADPCM:       u8 = 1;
const FMT_MP3:         u8 = 2;
const FMT_UNCOMPRESSED_LE: u8 = 3;  // raw PCM, little endian (WAV-native)
const FMT_NELLYMOSER16: u8 = 4;  // 16kHz mono only
const FMT_NELLYMOSER8: u8 = 5;  // 8kHz mono only
const FMT_NELLYMOSER:  u8 = 6;  // variable rate

// Nellymoser frame = 64 bytes, decodes to 256 samples regardless of sample rate
const NELLY_FRAME_BYTES:   usize = 64;
const NELLY_SAMPLES_FRAME: u32   = 256;
/// what the Nellymoser decoder's samples are multiplied by to be 16-bit ones
const NELLY_FULL_SCALE: f32 = 1.0;
/// a 16-bit sample as the encoder wants it, -1 to 1
const OGG_FULL_SCALE: f32 = 32768.0;
/// the encoder's quality, -0.1 to 1: 0.5 is about 160 kbit/s for two channels
const OGG_QUALITY: f32 = 0.5;
/// frames handed to the encoder at a time
const OGG_BLOCK_FRAMES: usize = 4096;

// ─── Parsed sound ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct SoundEntry {
    /// SWF character id (matches SymbolClass mapping)
    pub char_id:      u16,
    /// Human-readable name from SymbolClass (e.g. "mario_jumpsfx")
    pub name:         String,
    /// SWF format code
    pub fmt:          u8,
    /// Sample rate in Hz (5512, 8000, 11025, 16000, 22050, 44100)
    pub sample_rate:  u32,
    /// True for 16-bit samples, false for 8-bit (uncompressed formats only)
    pub bits16:       bool,
    /// True for stereo, false for mono
    pub stereo:       bool,
    /// Total sample count
    pub sample_count: u32,
    /// Raw codec bytes (no SWF header)
    pub data:         Vec<u8>,
}

impl SoundEntry {
    pub fn duration_secs(&self) -> f32 {
        if self.sample_rate == 0 { return 0.0; }
        self.sample_count as f32 / self.sample_rate as f32
    }
}

// ─── Parse all DefineSound tags from an already-parsed SWF ───────────────────

pub fn parse_sounds(swf: &swf::Swf) -> Vec<SoundEntry> {
    let mut sounds:  BTreeMap<u16, SoundEntry> = BTreeMap::new();
    let mut symbols: BTreeMap<u16, String>     = BTreeMap::new();

    for tag in &swf.tags {
        match tag {
            swf::Tag::DefineSound(sound) => {
                // `AudioCompression as u8` is the raw SWF format nibble
                // (Uncompressed=3, Adpcm=1, Mp3=2, Nellymoser=6, …), which is
                // exactly what `convert_to_wav` matches on below. The crate has
                // already decoded `sample_rate` to Hz.
                sounds.insert(sound.id, SoundEntry {
                    char_id:      sound.id,
                    name:         String::new(),
                    fmt:          sound.format.compression as u8,
                    // (two of the formats have a rate of their own, which the tag has no way to say)
                    sample_rate:  match sound.format.compression as u8 { FMT_NELLYMOSER16 => 16000, FMT_NELLYMOSER8 => 8000, _ => sound.format.sample_rate as u32 },
                    bits16:       sound.format.is_16_bit,
                    stereo:       sound.format.is_stereo,
                    sample_count: sound.num_samples,
                    data:         sound.data.to_vec(),
                });
            }
            // SymbolClass — maps char ids to AS3 class names
            swf::Tag::SymbolClass(links) => {
                for link in links {
                    symbols.insert(
                        link.id,
                        String::from_utf8_lossy(link.class_name.as_bytes()).to_string(),
                    );
                }
            }
            _ => {}
        }
    }

    // Attach names from SymbolClass
    for (id, entry) in &mut sounds {
        if let Some(name) = symbols.get(id) {
            entry.name = name.clone();
        }
        if entry.name.is_empty() {
            entry.name = format!("sound_{}", id);
        }
    }

    sounds.into_values().collect()
}

// ─── Decode one SoundEntry ───────────────────────────────────────────────────

/// A sound decoded: 16-bit samples, the channels interleaved.
#[derive(Clone)]
pub struct Pcm {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

pub fn convert_to_wav(entry: &SoundEntry, out_path: &Path) -> Result<()> {
    match entry.fmt {
        // already what a WAV holds: copied across as it is, 8-bit included
        FMT_UNCOMPRESSED | FMT_UNCOMPRESSED_LE => convert_pcm_to_wav(entry, out_path),
        _ => write_wav(&decode(entry)?, out_path).with_context(|| format!("write WAV '{}'", entry.name)),
    }
}

/// Decode a sound, whichever codec its package keeps it in.
pub fn decode(entry: &SoundEntry) -> Result<Pcm> {
    match entry.fmt {
        FMT_NELLYMOSER | FMT_NELLYMOSER16 | FMT_NELLYMOSER8 => Ok(decode_nellymoser(entry)),
        FMT_MP3 => decode_mp3(entry),
        FMT_ADPCM => decode_adpcm(entry),
        FMT_UNCOMPRESSED | FMT_UNCOMPRESSED_LE => Ok(decode_pcm(entry)),
        other => bail!("Unsupported sound format {} for '{}'", other, entry.name),
    }
}

fn wav_header(sample_rate: u32, channels: u16, bits_per_sample: u16, data_len: u32) -> Vec<u8> {
    let byte_rate = sample_rate * channels as u32 * bits_per_sample as u32 / 8;
    let block_align = channels * bits_per_sample / 8;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());      // PCM fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes());        // audioFormat = PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits_per_sample.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav
}

/// A decoded sound written as a 16-bit WAV.
pub fn write_wav(pcm: &Pcm, out_path: &Path) -> Result<()> {
    let mut wav = wav_header(pcm.sample_rate, pcm.channels, 16, pcm.samples.len() as u32 * 2);
    for sample in &pcm.samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(out_path, &wav)?;
    Ok(())
}

/// Write raw uncompressed PCM (SWF format 0 = big-endian, format 3 = little-endian)
/// directly to a WAV file. WAV is little-endian PCM, so format 3 copies verbatim;
/// format 0 16-bit samples are byte-swapped to LE.
fn convert_pcm_to_wav(entry: &SoundEntry, out_path: &Path) -> Result<()> {
    let channels: u16 = if entry.stereo { 2 } else { 1 };
    let bits_per_sample: u16 = if entry.bits16 { 16 } else { 8 };

    // Normalise sample bytes to little-endian for WAV.
    let mut pcm = entry.data.clone();
    if entry.fmt == FMT_UNCOMPRESSED && entry.bits16 {
        // Native-endian Flash PCM is big-endian; swap 16-bit sample byte pairs.
        for pair in pcm.as_chunks_mut::<2>().0 {
            pair.swap(0, 1);
        }
    }

    let mut wav = wav_header(entry.sample_rate, channels, bits_per_sample, pcm.len() as u32);
    wav.extend_from_slice(&pcm);

    std::fs::write(out_path, &wav)
        .with_context(|| format!("write PCM WAV '{}'", entry.name))?;
    Ok(())
}

/// Uncompressed samples as 16-bit ones: an 8-bit sample is unsigned around 128.
fn decode_pcm(entry: &SoundEntry) -> Pcm {
    let samples = if entry.bits16 {
        let big_endian = entry.fmt == FMT_UNCOMPRESSED;
        entry.data.as_chunks::<2>().0.iter()
            .map(|pair| if big_endian { i16::from_be_bytes(*pair) } else { i16::from_le_bytes(*pair) })
            .collect()
    } else {
        entry.data.iter().map(|byte| (*byte as i16 - 128) << 8).collect()
    };
    Pcm { sample_rate: entry.sample_rate, channels: if entry.stereo { 2 } else { 1 }, samples }
}

/// Nellymoser is always one channel, at the rate the sound's own header gives.
fn decode_nellymoser(entry: &SoundEntry) -> Pcm {
    let decoder = nellymoser_rs::Decoder::new(std::io::Cursor::new(&entry.data[..]), entry.sample_rate);
    // whole frames only: a tail shorter than a frame holds no sound
    let whole = entry.data.len() / NELLY_FRAME_BYTES * NELLY_SAMPLES_FRAME as usize;
    // the decoder hands out one silent frame before the first it decodes
    let samples = decoder.skip(NELLY_SAMPLES_FRAME as usize).take(whole)
        .map(|sample| (sample * NELLY_FULL_SCALE).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16)
        .collect();
    Pcm { sample_rate: entry.sample_rate, channels: 1, samples }
}

/// An MP3 sound starts with how many samples of the decoder's lead-in to leave out (two bytes),
/// then the MP3 frames themselves.
fn decode_mp3(entry: &SoundEntry) -> Result<Pcm> {
    if entry.data.len() < 2 {
        bail!("MP3 sound '{}' is empty", entry.name);
    }
    let lead_in = i16::from_le_bytes([entry.data[0], entry.data[1]]).max(0) as usize;
    let mut pcm = decode_stream(entry.data[2..].to_vec(), "mp3", &entry.name)?;
    let skip = (lead_in * pcm.channels as usize).min(pcm.samples.len());
    pcm.samples.drain(..skip);
    Ok(pcm)
}

/// A sound file as it sits on disk (`.wav`, `.ogg`, `.mp3`), decoded.
pub fn decode_file(file: &Path) -> Result<Pcm> {
    let kind = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("sound").to_string();
    let bytes = std::fs::read(file).with_context(|| format!("{name} could not be read"))?;
    decode_stream(bytes, &kind, &name)
}

/// The bytes of a sound file of the given kind, decoded.
fn decode_stream(bytes: Vec<u8>, kind: &str, name: &str) -> Result<Pcm> {
    use symphonia::core::errors::Error;
    use symphonia::core::formats::TrackType;
    use symphonia::core::io::MediaSourceStream;

    let source = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = symphonia::core::formats::probe::Hint::new();
    hint.with_extension(kind);
    let mut format = symphonia::default::get_probe()
        .probe(&hint, source, Default::default(), Default::default())
        .with_context(|| format!("sound '{name}' does not read"))?;
    let track = format.default_track(TrackType::Audio).with_context(|| format!("sound '{name}' holds no audio"))?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).with_context(|| format!("sound '{name}' holds no audio"))?;
    // (nothing is trimmed here: a caller that knows the silence before a sound drops it itself)
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &symphonia::core::codecs::audio::AudioDecoderOptions::default().gapless(false))
        .with_context(|| format!("sound '{name}' does not decode"))?;

    let mut pcm = Pcm { sample_rate: 0, channels: 1, samples: Vec::new() };
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            // the end of the sound
            Ok(None) | Err(Error::IoError(_)) | Err(Error::ResetRequired) => break,
            Err(e) => return Err(e).with_context(|| format!("sound '{name}' stops reading")),
        };
        if packet.track_id != track_id { continue }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                pcm.sample_rate = decoded.spec().rate();
                pcm.channels = decoded.spec().channels().count() as u16;
                let at = pcm.samples.len();
                pcm.samples.resize(at + decoded.samples_interleaved(), 0);
                decoded.copy_to_slice_interleaved(&mut pcm.samples[at..]);
            }
            // a frame that does not decode is left out, as a player would
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e).with_context(|| format!("sound '{name}' stops decoding")),
        }
    }
    if pcm.sample_rate == 0 {
        bail!("sound '{name}' holds no audio");
    }
    Ok(pcm)
}

/// The rate and layout of a sound written by [`write_float_pcm`].
pub const FLOAT_PCM_RATE: u32 = 44100;
pub const FLOAT_PCM_CHANNELS: usize = 2;

/// A sound as bare samples with no header: 32-bit floats from -1 to 1, little-endian, two
/// channels interleaved, 44100 a second. A sound at another rate is stretched to that one, each
/// new sample a mix of the two old ones it falls between.
pub fn write_float_pcm(pcm: &Pcm, out_path: &Path) -> Result<()> {
    let channels = pcm.channels.max(1) as usize;
    let frames = pcm.samples.len() / channels;
    let at = |frame: usize, side: usize| -> f32 {
        if frames == 0 { return 0.0 }
        pcm.samples[frame.min(frames - 1) * channels + side.min(channels - 1)] as f32 / OGG_FULL_SCALE
    };
    let out_frames = (frames as u64 * FLOAT_PCM_RATE as u64 / pcm.sample_rate.max(1) as u64) as usize;
    let mut bytes = Vec::with_capacity(out_frames * FLOAT_PCM_CHANNELS * 4);
    for frame in 0..out_frames {
        let place = frame as f64 * pcm.sample_rate as f64 / FLOAT_PCM_RATE as f64;
        let (before, share) = (place.floor() as usize, place.fract() as f32);
        for side in 0..FLOAT_PCM_CHANNELS {
            let sample = at(before, side) * (1.0 - share) + at(before + 1, side) * share;
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
    }
    std::fs::write(out_path, bytes)?;
    Ok(())
}

/// How far the step index moves for each code, by how many bits a code is (2 to 5).
const ADPCM_INDEX_MOVES: [&[i32]; 4] = [
    &[-1, 2],
    &[-1, -1, 2, 4],
    &[-1, -1, -1, -1, 2, 4, 6, 8],
    &[-1, -1, -1, -1, -1, -1, -1, -1, 1, 2, 4, 6, 8, 10, 13, 16],
];
const ADPCM_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118,
    130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060,
    1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484,
    7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
/// Samples in one ADPCM block: a whole first sample for each channel, then codes for the rest.
const ADPCM_BLOCK_SAMPLES: usize = 4096;

/// Bits read off a byte string, most significant first.
struct BitReader<'a> {
    data: &'a [u8],
    at: usize,
}

impl BitReader<'_> {
    fn read(&mut self, bits: usize) -> Option<u32> {
        if self.at + bits > self.data.len() * 8 { return None }
        let mut value = 0;
        for _ in 0..bits {
            let bit = (self.data[self.at / 8] >> (7 - self.at % 8)) & 1;
            value = (value << 1) | bit as u32;
            self.at += 1;
        }
        Some(value)
    }
}

/// Flash's ADPCM: codes of 2 to 5 bits, in blocks that each start from a whole sample.
fn decode_adpcm(entry: &SoundEntry) -> Result<Pcm> {
    let channels = if entry.stereo { 2 } else { 1 };
    let mut bits = BitReader { data: &entry.data, at: 0 };
    let code_bits = bits.read(2).with_context(|| format!("ADPCM sound '{}' is empty", entry.name))? as usize + 2;
    let moves = ADPCM_INDEX_MOVES[code_bits - 2];
    let sign = 1u32 << (code_bits - 1);
    // the sound says how many samples it holds; one that does not is read to its end
    let wanted = if entry.sample_count > 0 { entry.sample_count as usize } else { usize::MAX };

    let mut samples: Vec<i16> = Vec::new();
    let mut value = [0i32; 2];
    let mut step_index = [0i32; 2];
    let mut in_block = 0;
    'sound: while samples.len() / channels < wanted {
        if in_block == 0 {
            for channel in 0..channels {
                let (Some(first), Some(index)) = (bits.read(16), bits.read(6)) else { break 'sound };
                value[channel] = first as u16 as i16 as i32;
                step_index[channel] = (index as i32).min(ADPCM_STEPS.len() as i32 - 1);
                samples.push(value[channel] as i16);
            }
        } else {
            for channel in 0..channels {
                let Some(code) = bits.read(code_bits) else { break 'sound };
                let magnitude = code & !sign;
                let step = ADPCM_STEPS[step_index[channel] as usize];
                // (magnitude + a half) steps, scaled to the code's width. each bit of the code adds
                // its own share of the step, rounded down by itself: the sum the format's encoder
                // counted on, which one multiply and one shift does not always match
                let mut change = step >> (code_bits - 1);
                for bit in 0..code_bits - 1 {
                    if magnitude & (1 << bit) != 0 { change += step >> (code_bits - 2 - bit); }
                }
                value[channel] += if code & sign != 0 { -change } else { change };
                value[channel] = value[channel].clamp(i16::MIN as i32, i16::MAX as i32);
                step_index[channel] = (step_index[channel] + moves[magnitude as usize]).clamp(0, ADPCM_STEPS.len() as i32 - 1);
                samples.push(value[channel] as i16);
            }
        }
        in_block = (in_block + 1) % ADPCM_BLOCK_SAMPLES;
    }
    Ok(Pcm { sample_rate: entry.sample_rate, channels: channels as u16, samples })
}

/// Samples (interleaved, `channels` of them) as Flash's ADPCM with 4-bit codes, the way
/// `decode_adpcm` reads it back: each code the one of the sixteen that lands nearest the sample.
pub(crate) fn encode_adpcm(samples: &[i16], channels: usize) -> Vec<u8> {
    const BITS: usize = 4;
    let moves = ADPCM_INDEX_MOVES[BITS - 2];
    let sign = 1i32 << (BITS - 1);
    let mut out: Vec<u8> = Vec::with_capacity(samples.len() / 2 + 16);
    let mut acc: u64 = 0;
    let mut held = 0usize;
    let mut put = |v: u32, n: usize, out: &mut Vec<u8>| {
        acc = (acc << n) | (v as u64 & ((1u64 << n) - 1));
        held += n;
        while held >= 8 { out.push((acc >> (held - 8)) as u8); held -= 8; }
    };
    put((BITS - 2) as u32, 2, &mut out);
    let frames = samples.len() / channels.max(1);
    let mut value = [0i32; 2];
    let mut index = [0i32; 2];
    for f in 0..frames {
        for c in 0..channels {
            let want = samples[f * channels + c] as i32;
            if f % ADPCM_BLOCK_SAMPLES == 0 {
                value[c] = want;
                put(want as u16 as u32, 16, &mut out);
                put(index[c] as u32, 6, &mut out);
                continue;
            }
            let step = ADPCM_STEPS[index[c] as usize];
            let change = |m: i32| { let mut ch = step >> (BITS - 1); for bit in 0..BITS - 1 { if m & (1 << bit) != 0 { ch += step >> (BITS - 2 - bit); } } ch };
            let (code, next) = (0..sign * 2).map(|code| {
                let ch = change(code & !sign);
                let v = (value[c] + if code & sign != 0 { -ch } else { ch }).clamp(i16::MIN as i32, i16::MAX as i32);
                (code, v)
            }).min_by_key(|(_, v)| (v - want).abs()).unwrap_or((0, value[c]));
            value[c] = next;
            index[c] = (index[c] + moves[(code & !sign) as usize]).clamp(0, ADPCM_STEPS.len() as i32 - 1);
            put(code as u32, BITS, &mut out);
        }
    }
    if held > 0 { out.push((acc << (8 - held)) as u8); }
    out
}

// ─── Bulk extract all sounds from a character ────────────────────────────────

/// each sound's id, and the name of its file: the id, numbered where another's differs from it only in capitals, which most
/// disks take as one name. after the ones there are already (`had`)
pub fn file_names<'a>(mut had: Vec<(String, String)>, names: impl IntoIterator<Item = &'a str>) -> Vec<(String, String)> {
    for name in names {
        let id: String = name.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        let file = had.iter().find(|h| h.0 == id).map(|h| h.1.clone()).unwrap_or_else(|| std::iter::once(id.clone()).chain((2..).map(|n| format!("{id}_{n}")))
            .find(|f| !had.iter().any(|h| h.1.to_lowercase() == f.to_lowercase())).unwrap_or_default());
        had.push((id, file));
    }
    had
}

pub fn names_of(sounds: &[SoundEntry]) -> impl Iterator<Item = &str> { sounds.iter().map(|s| s.name.as_str()) }

/// each of `sounds` as a file in `audio_dir` under a name none of `had` has, with its content entry: the ones written
pub fn put_beside(sounds: Vec<SoundEntry>, had: &mut Vec<(String, String)>, audio_dir: &Path, content_id: &str) -> Vec<SoundEntry> {
    let (mut mine, mut files) = (Vec::new(), Vec::new());
    for e in sounds {
        let Some((id, file)) = file_names(had.clone(), [e.name.as_str()]).pop() else { continue };
        if convert_to_wav(&e, &audio_dir.join(format!("{file}.wav"))).is_ok() {
            had.push((id.clone(), file.clone()));
            files.push((id, file));
            mine.push(e);
        }
    }
    if !files.is_empty() { let _ = crate::haxe_gen::generate_sound_entries(audio_dir, content_id, &files); }
    mine
}

pub fn extract_all_sounds(swf: &swf::Swf, out_dir: &Path, char_id: &str) -> Result<Vec<SoundEntry>> {
    let sounds = parse_sounds(swf);
    if sounds.is_empty() {
        log::info!("No sounds found in SWF");
        return Ok(sounds);
    }

    std::fs::create_dir_all(out_dir)?;

    let mut ok = 0usize;
    let mut skip = 0usize;

    for (entry, (_, safe_name)) in sounds.iter().zip(file_names(vec![], names_of(&sounds))) {
        let out_path = out_dir.join(format!("{}.wav", safe_name));

        if out_path.exists() {
            skip += 1;
            continue;
        }

        match convert_to_wav(entry, &out_path) {
            Ok(()) => {
                log::debug!("  {} → {}.wav ({:.2}s)", entry.name, safe_name, entry.duration_secs());
                ok += 1;
            }
            Err(e) if crate::convert::on_disk(&e) => return Err(e),
            Err(e) => {
                log::warn!("  sound '{}' conversion failed: {}", entry.name, e);
            }
        }
    }

    log::info!("sound_extractor: {} converted, {} skipped ({}→{} total)",
        ok, skip, sounds.len(), char_id);

    Ok(sounds)
}


/// Every sound a compressed package holds, by id. The caller supplies the DECOMPRESSED movie
/// bytes; this opens and reads them, so a tool can look through packages without depending on the
/// swf crate itself.
pub fn sound_names_in_movie(data: &[u8]) -> Vec<String> {
    let Ok(buf) = swf::decompress_swf(data) else { return Vec::new() };
    let Ok(parsed) = swf::parse_swf(&buf) else { return Vec::new() };
    parse_sounds(&parsed).into_iter().map(|s| s.name).collect()
}

/// Every SYMBOL a package exports by name, which is how a clip is asked for across packages.
pub fn symbol_names_in_movie(data: &[u8]) -> Vec<String> {
    let Ok(buf) = swf::decompress_swf(data) else { return Vec::new() };
    let Ok(parsed) = swf::parse_swf(&buf) else { return Vec::new() };
    let mut out = Vec::new();
    for tag in &parsed.tags {
        if let swf::Tag::SymbolClass(links) = tag {
            for l in links {
                out.push(l.class_name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string());
            }
        }
        if let swf::Tag::ExportAssets(assets) = tag {
            for a in assets {
                out.push(a.name.to_str_lossy(encoding_rs::WINDOWS_1252).to_string());
            }
        }
    }
    out
}

/// Every sound id a piece of source code NAMES, in either spelling the source uses.
pub fn sound_ids_named_in(code: &str) -> Vec<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r#"(?:(?:playSound|AudioClip\.play)\(|\b(?:effectSound|meteorSFX):)\s*"([^"]+)""#).expect("sound id regex")
    });
    re.captures_iter(code).map(|c| c[1].to_string()).collect()
}

/// Bring across the sounds a piece of content ASKS FOR that its own package does not carry.
///
/// The game keeps shared packages loaded, and a sound resolves out of them exactly as a class
/// does: mario names `jump_common` and the six `screw*` clips and carries none of them, so every
/// one of those plays fell back to silence. Only the named ones are taken, since a shared package
/// carries every borrowed sound at once.
///
/// Returns what it found, already written into `audio_dir`; `want` is left holding whatever no
/// package carries, and `had` is the sounds there already (each one's id and file).
pub fn pull_shared_sounds(
    want: &mut std::collections::BTreeSet<String>,
    mut had: Vec<(String, String)>,
    audio_dir: &Path,
    content_id: &str,
) -> Vec<SoundEntry> {
    if want.is_empty() { return Vec::new() }
    let _ = std::fs::create_dir_all(audio_dir);
    let mut got: Vec<SoundEntry> = Vec::new();
    let mut take = |found: Vec<SoundEntry>, from: &str, want: &mut std::collections::BTreeSet<String>| {
        let mine = put_beside(found, &mut had, audio_dir, content_id);
        want.retain(|w| !mine.iter().any(|e| wanted_as(w, &e.name)));
        if !mine.is_empty() {
            log::info!("{} sounds came across from {from}", mine.len());
            got.extend(mine);
        }
    };
    // (the files the user picked for it first, then the files beside the one being converted, then
    // the packages the game keeps loaded)
    // (a fighter in the game's own data has the game's packages for neighbours, searched below)
    let mut beside: Vec<std::path::PathBuf> = crate::shared_packages::input_dir()
        .filter(|d| !crate::shared_packages::is_data_dir(d))
        .map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ssf" || e == "swf")).collect())
        .unwrap_or_default();
    beside.sort();
    // (each read only once the search reaches it)
    let beside = beside.into_iter().filter_map(|f| {
        let raw = std::fs::read(&f).ok()?;
        Some((f.file_name()?.to_string_lossy().into_owned(), crate::ssf::decompress(&raw).unwrap_or(raw), "neighbouring", Some(f)))
    });
    for (id, swf, from, file) in crate::shared_packages::picked().into_iter().map(|(n, s)| (n, s, "picked", None))
        .chain(beside)
        .chain(crate::shared_packages::every_package().map(|(n, s)| (n, s, "shared", None))) {
        if want.is_empty() { break }
        let Ok(buf) = swf::decompress_swf(&swf[..]) else { continue };
        let Ok(parsed) = swf::parse_swf(&buf) else { continue };
        let found: Vec<_> = parse_sounds(&parsed).into_iter().filter(|e| want.iter().any(|w| wanted_as(w, &e.name))).collect();
        if found.is_empty() { continue }
        match (file, from) { (Some(f), _) => crate::shared_packages::note_neighbour(&f), (None, "shared") => crate::shared_packages::note_shared(&id), _ => {} }
        take(found, &format!("the {from} '{id}' package"), want);
    }
    // then every package beside the game, named by the manifest or not: a shared sound bank need
    // not be one of the packages the game keeps loaded
    if !want.is_empty() {
        for (id, swf) in crate::shared_packages::all_data_packages() {
            if want.is_empty() { break }
            let Ok(buf) = swf::decompress_swf(&swf[..]) else { continue };
            let Ok(parsed) = swf::parse_swf(&buf) else { continue };
            let found: Vec<_> = parse_sounds(&parsed).into_iter().filter(|e| want.iter().any(|w| wanted_as(w, &e.name))).collect();
            if found.is_empty() { continue }
            crate::shared_packages::note_shared(&id);
            take(found, &format!("the '{id}' package"), want);
        }
    }
    // and finally the game's own movie, where what its fighters share is kept
    if !want.is_empty() {
        if let Some(movie) = crate::shared_packages::game_movie() {
            if let Ok(found) = swf::decompress_swf(&movie[..]).and_then(|b| {
                let p = swf::parse_swf(&b)?;
                Ok(parse_sounds(&p))
            }) {
                let found: Vec<_> = found.into_iter().filter(|e| want.iter().any(|w| wanted_as(w, &e.name))).collect();
                if !found.is_empty() { crate::shared_packages::note_shared(""); }
                take(found, "the game's own movie", want);
            }
        }
    }
    got
}

/// One of the game's music tracks, as its own package declares it: the sound, its song name and
/// artist, and where it loops back to once it ends (milliseconds into it; 0 the start).
pub struct MusicTrack {
    pub sound: SoundEntry,
    pub title: String,
    pub artist: String,
    pub loop_ms: f64,
}

/// The track a stage names by id (`bgm_battlefield`), read out of the package the game keeps it
/// in: the longest sound there, and what the package registers of it (`musicLoop`, `id3`).
pub fn music_track(id: &str) -> Option<MusicTrack> {
    let (entry, movie) = crate::shared_packages::music_package(id)?;
    music_track_in(&movie, if entry.name.is_empty() { id } else { &entry.name }).map(|(t, _)| t)
}

/// the text a quoted string in code stands for
fn unescaped(quoted: &str) -> String {
    let mut out = String::new();
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c != '\\' { out.push(c); continue }
        match chars.next() { Some('n') => out.push('\n'), Some('r') => out.push('\r'), Some('t') => out.push('\t'), Some(c) => out.push(c), None => {} }
    }
    out
}

/// the track a package of music carries (`movie`, decompressed), and whether its code says it is
/// one: it registers a loop point or the song's details. `title` where it names none
pub fn music_track_in(movie: &[u8], title: &str) -> Option<(MusicTrack, bool)> {
    let buf = swf::decompress_swf(movie).ok()?;
    let parsed = swf::parse_swf(&buf).ok()?;
    let sound = parse_sounds(&parsed).into_iter().max_by(|a, b| a.duration_secs().total_cmp(&b.duration_secs()))?;
    // (what its own code registers, read off its methods as they decompile)
    let mut code = String::new();
    if let Ok(sp) = crate::swf_parser::parse(movie) {
        for b in &sp.abc_blocks {
            let Ok(abc) = crate::abc_parser::parse(b) else { continue };
            for body in &abc.method_bodies { code.push_str(&crate::decompiler::decompile_method(body, &abc, "m", &[])); }
        }
    }
    let looped = crate::re!(r#"register\("musicLoop",\s*(-?[\d.]+)\)"#).captures(&code).and_then(|c| c[1].parse::<f64>().ok());
    let field = |k: &str| crate::dyn_re(&format!(r#"{k}:\s*"((?:[^"\\]|\\.)*)""#)).captures(&code).map(|c| unescaped(&c[1]));
    let song = field("songName").filter(|s| !s.is_empty());
    let music = looped.is_some() || song.is_some();
    let title = song.unwrap_or_else(|| title.to_string());
    Some((MusicTrack { sound, title, artist: field("artist").unwrap_or_default(), loop_ms: looped.unwrap_or(0.0) }, music))
}

/// A sound written as Ogg Vorbis (a track is minutes long: as wav it would be tens of megabytes),
/// in two channels.
pub fn convert_to_ogg(entry: &SoundEntry, out_path: &Path) -> Result<()> {
    let pcm = decode(entry)?;
    write_ogg(&pcm, &entry.name, out_path)
}

/// Decoded samples written as Ogg Vorbis, in two channels, at the same quality as a converted sound.
pub fn write_ogg(pcm: &Pcm, name: &str, out_path: &Path) -> Result<()> {
    use std::num::{NonZeroU32, NonZeroU8};
    use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};
    let rate = NonZeroU32::new(pcm.sample_rate).with_context(|| format!("'{}' has no sample rate", name))?;
    let channels = pcm.channels.max(1) as usize;
    let frames = pcm.samples.len() / channels;
    let side = |channel: usize| -> Vec<f32> {
        // one channel is heard on both sides
        let from = channel.min(channels - 1);
        (0..frames).map(|frame| pcm.samples[frame * channels + from] as f32 / OGG_FULL_SCALE).collect()
    };
    let (left, right) = (side(0), side(1));

    let mut file = std::io::BufWriter::new(std::fs::File::create(out_path)?);
    let mut builder = VorbisEncoderBuilder::new(rate, NonZeroU8::new(2).unwrap(), &mut file)
        .map_err(|e| anyhow::anyhow!("'{}' cannot be written as Ogg Vorbis: {e}", name))?;
    builder.bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr { target_quality: OGG_QUALITY });
    // the stream's serial number is drawn at random unless given: the same sound always gets the
    // same one, so a conversion is the same bytes each time
    builder.stream_serial(serial_of(name));
    let mut encoder = builder.build()
        .map_err(|e| anyhow::anyhow!("'{}' cannot be written as Ogg Vorbis: {e}", name))?;
    for start in (0..frames).step_by(OGG_BLOCK_FRAMES) {
        let end = (start + OGG_BLOCK_FRAMES).min(frames);
        encoder.encode_audio_block([&left[start..end], &right[start..end]])
            .map_err(|e| anyhow::anyhow!("'{}' stopped encoding: {e}", name))?;
    }
    encoder.finish().map_err(|e| anyhow::anyhow!("'{}' did not finish encoding: {e}", name))?;
    Ok(())
}

/// A number for a name, the same each time.
fn serial_of(name: &str) -> i32 {
    name.bytes().fold(17u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte as u32)) as i32
}

/// whether a sound is one asked for: by its name, or by how its name starts (`voice_*`, where the
/// code that plays it works out the rest)
fn wanted_as(want: &str, name: &str) -> bool { want.strip_suffix('*').map_or(want == name, |head| name.starts_with(head)) }

/// Make sure a project carries each sound a script it ships plays by content id: one the project
/// has no file for, anywhere under its `library/audio`, is brought across from the game's
/// packages into `library/audio`. What none carries is returned.
pub fn ensure_project_sounds(project: &Path, ids: &[String], content_id: &str) -> Vec<String> {
    let audio = project.join("library/audio");
    // (each one's id is in its entry; its file can be called something else)
    let mut have: Vec<(String, String)> = Vec::new();
    let mut dirs = vec![audio.clone()];
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = f.path();
            if p.is_dir() { dirs.push(p); continue }
            if p.extension().and_then(|e| e.to_str()) == Some("wav") {
                let Some(s) = p.file_stem().and_then(|s| s.to_str()) else { continue };
                let id = std::fs::read(p.with_extension("wav.meta")).ok().and_then(|t| serde_json::from_slice::<serde_json::Value>(&t).ok()).and_then(|m| m["id"].as_str().map(str::to_string));
                have.push((id.unwrap_or_else(|| s.to_string()), s.to_string()));
            }
        }
    }
    let mut want: std::collections::BTreeSet<String> = ids.iter().filter(|i| !have.iter().any(|h| wanted_as(i, &h.0))).cloned().collect();
    if want.is_empty() { return Vec::new() }
    pull_shared_sounds(&mut want, have, &audio, content_id);
    want.into_iter().collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sound_is_wanted_by_its_name_or_by_how_it_starts() {
        assert!(super::wanted_as("land", "land") && !super::wanted_as("land", "land2"));
        assert!(super::wanted_as("charge_*", "charge_2") && !super::wanted_as("charge_*", "land"));
    }

    #[test]
    fn adpcm_written_reads_back_near_what_it_was() {
        // (two channels, a sweep and a quieter tone, across more than one block)
        let frames = super::ADPCM_BLOCK_SAMPLES * 2 + 100;
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f64 / 22050.0;
            pcm.push((12000.0 * (t * 440.0 * std::f64::consts::TAU * (1.0 + t)).sin()) as i16);
            pcm.push((3000.0 * (t * 220.0 * std::f64::consts::TAU).sin()) as i16);
        }
        let entry = super::SoundEntry { char_id: 1, name: "t".into(), fmt: super::FMT_ADPCM, sample_rate: 22050, bits16: true, stereo: true, sample_count: frames as u32, data: super::encode_adpcm(&pcm, 2) };
        let back = super::decode_adpcm(&entry).unwrap();
        assert_eq!(back.samples.len(), pcm.len());
        let err: f64 = pcm.iter().zip(&back.samples).map(|(a, b)| ((*a as f64) - (*b as f64)).powi(2)).sum::<f64>() / pcm.len() as f64;
        assert!(err.sqrt() < 600.0, "rms error {}", err.sqrt());
    }

    use super::*;

    fn sound(fmt: u8, stereo: bool, bits16: bool, sample_count: u32, data: Vec<u8>) -> SoundEntry {
        SoundEntry { char_id: 1, name: "test".into(), fmt, sample_rate: 22050, bits16, stereo, sample_count, data }
    }

    #[test]
    fn sounds_named_alike_but_for_capitals_each_have_a_file() {
        let want = [("hit", "hit"), ("Hit", "Hit_2"), ("hit", "hit"), ("hop", "hop")].map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(file_names(vec![], ["hit", "Hit", "hit", "hop"]), want);
        // (one brought in beside them too, and both files and entries are there)
        let dir = std::env::temp_dir().join(format!("peptide-sounds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut had = vec![("hop".to_string(), "hop".to_string())];
        let got = put_beside(["Hop", "HOP"].iter().map(|n| SoundEntry { name: n.to_string(), ..sound(0, false, true, 2, vec![0, 0, 0, 0]) }).collect(), &mut had, &dir, "hero");
        let id = |f: &str| serde_json::from_slice::<serde_json::Value>(&std::fs::read(dir.join(format!("{f}.wav.meta"))).unwrap()).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!((got.len(), id("Hop_2"), id("HOP_3"), dir.join("hop.wav").exists()), (2, "Hop".to_string(), "HOP".to_string(), false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// bits written most significant first, the way an ADPCM sound is laid out
    struct BitWriter { bytes: Vec<u8>, used: usize }
    impl BitWriter {
        fn write(&mut self, value: u32, bits: usize) {
            for at in (0..bits).rev() {
                if self.used.is_multiple_of(8) { self.bytes.push(0); }
                let last = self.bytes.len() - 1;
                self.bytes[last] |= (((value >> at) & 1) as u8) << (7 - self.used % 8);
                self.used += 1;
            }
        }
    }

    #[test]
    fn adpcm_starts_from_a_whole_sample_and_steps_by_its_codes() {
        let mut bits = BitWriter { bytes: Vec::new(), used: 0 };
        bits.write(2, 2);                       // codes are 4 bits
        bits.write(1000u16 as u32, 16);         // the first sample
        bits.write(0, 6);                       // step index 0: a step of 7
        bits.write(0b0011, 4);                  // up by 7>>3 + 7>>2 + 7>>1 = 4
        bits.write(0b1001, 4);                  // down by 7>>3 + 7>>2 = 1 (the index fell back to 0)
        let pcm = decode_adpcm(&sound(FMT_ADPCM, false, true, 3, bits.bytes)).unwrap();
        assert_eq!(pcm.samples, vec![1000, 1004, 1003]);
        assert_eq!(pcm.channels, 1);
    }

    #[test]
    fn adpcm_reads_two_channels_side_by_side() {
        let mut bits = BitWriter { bytes: Vec::new(), used: 0 };
        bits.write(0, 2);                       // codes are 2 bits
        bits.write(-5i16 as u16 as u32, 16);
        bits.write(0, 6);
        bits.write(40, 16);
        bits.write(0, 6);
        bits.write(0b00, 2);                    // left up by 7>>1 = 3
        bits.write(0b10, 2);                    // right down by 3
        let pcm = decode_adpcm(&sound(FMT_ADPCM, true, true, 2, bits.bytes)).unwrap();
        assert_eq!(pcm.samples, vec![-5, 40, -2, 37]);
    }

    #[test]
    fn eight_bit_sound_is_centred_on_128() {
        let pcm = decode_pcm(&sound(FMT_UNCOMPRESSED_LE, false, false, 3, vec![128, 255, 0]));
        assert_eq!(pcm.samples, vec![0, 127 << 8, -128 << 8]);
    }

    #[test]
    fn a_sound_written_as_bare_samples_is_two_channels_at_44100() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sound.pcm");
        // one channel at half the rate: each sample is heard on both sides, with one made between
        let pcm = Pcm { sample_rate: FLOAT_PCM_RATE / 2, channels: 1, samples: vec![0, 16384] };
        write_float_pcm(&pcm, &file).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let floats: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        assert_eq!(floats, vec![0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.5, 0.5]);
    }

    /// a package's bare samples go into a wav as they are, and its header says what they are: a player
    /// takes the rate, channels and size of a sample from there
    #[test]
    fn bare_samples_are_written_under_a_header_that_says_what_they_are() {
        let dir = tempfile::tempdir().unwrap();
        for (fmt, stereo, bits16, data, held) in [(FMT_UNCOMPRESSED, true, true, vec![1, 2, 3, 4], vec![2, 1, 4, 3]), (FMT_UNCOMPRESSED_LE, false, true, vec![1, 2, 3, 4], vec![1, 2, 3, 4]), (FMT_UNCOMPRESSED_LE, false, false, vec![128, 255, 0, 7], vec![128, 255, 0, 7])] {
            let file = dir.path().join("sound.wav");
            convert_to_wav(&sound(fmt, stereo, bits16, 1, data), &file).unwrap();
            let b = std::fs::read(&file).unwrap();
            let (short, long) = (|at: usize| u16::from_le_bytes([b[at], b[at + 1]]), |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()));
            assert_eq!([&b[0..4], &b[8..16], &b[36..40]], [&b"RIFF"[..], b"WAVEfmt ", b"data"]);
            // (by the format: the rest of the file, 16 of `fmt `, plain samples, and the samples' bytes)
            assert_eq!((long(4), long(16), short(20), long(40)), (b.len() as u32 - 8, 16, 1, 4));
            let (channels, bits) = (1 + stereo as u16, if bits16 { 16 } else { 8 });
            assert_eq!((short(22), long(24), short(34)), (channels, 22050, bits));
            // and what follows from them: the bytes of one moment, and of one second
            assert_eq!((short(32), long(28)), (channels * bits / 8, 22050 * (channels * bits / 8) as u32));
            assert_eq!(b[44..], held);
        }
    }

    #[test]
    fn a_wav_written_reads_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sound.wav");
        let pcm = Pcm { sample_rate: 22050, channels: 2, samples: vec![1, -2, 300, -400, 32767, -32768] };
        write_wav(&pcm, &file).unwrap();
        let back = decode_file(&file).unwrap();
        assert_eq!((back.sample_rate, back.channels), (22050, 2));
        assert_eq!(back.samples, pcm.samples);
    }

    #[test]
    fn music_written_as_ogg_reads_back_as_long_and_is_the_same_bytes_each_time() {
        let dir = tempfile::tempdir().unwrap();
        let tone: Vec<u8> = (0..22050).flat_map(|i| {
            let sample = ((i as f32 * 0.05).sin() * 12000.0) as i16;
            sample.to_le_bytes()
        }).collect();
        let entry = sound(FMT_UNCOMPRESSED_LE, false, true, 22050, tone);
        let (first, second) = (dir.path().join("a.ogg"), dir.path().join("b.ogg"));
        convert_to_ogg(&entry, &first).unwrap();
        convert_to_ogg(&entry, &second).unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), std::fs::read(&second).unwrap());
        let back = decode_file(&first).unwrap();
        assert_eq!((back.sample_rate, back.channels), (22050, 2));
        // a decoder that does not trim the last block's padding reads a little past the end
        let frames = back.samples.len() / 2;
        assert!((22050..22050 + 2048).contains(&frames), "{frames} frames");
    }
}

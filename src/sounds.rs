//! Sounds turned into other files: WAV and OGG Vorbis, other rates, one channel, even
//! loudness, no silence at the ends. No UI and no files.

use std::path::Path;

use crate::music::Frames;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Wav16,
    Wav24,
    Ogg,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Wav16, Kind::Wav24, Kind::Ogg];
    pub fn label(self) -> &'static str {
        match self { Kind::Wav16 => "WAV 16 bit", Kind::Wav24 => "WAV 24 bit", Kind::Ogg => "OGG Vorbis" }
    }
    pub fn ext(self) -> &'static str {
        if self == Kind::Ogg { "ogg" } else { "wav" }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Make {
    pub kind: Kind,
    /// Frames a second; none keeps those of the file.
    pub rate: Option<u32>,
    pub mono: bool,
    /// The loudest place comes to -1 dB.
    pub level: bool,
    /// Cuts the silence off both ends.
    pub trim: bool,
}

/// Below this (-60 dB) a sound is silence.
const SILENCE: f32 = 0.001;

pub fn convert(bytes: Vec<u8>, name: &Path, make: &Make) -> Result<Vec<u8>, String> {
    let (mut frames, rate, channels) = crate::audio::read_whole(bytes, name)?;
    let to = make.rate.unwrap_or(rate);
    if make.trim {
        let loud = |f: &[f32; 2]| f[0].abs().max(f[1].abs()) > SILENCE;
        let (Some(a), Some(b)) = (frames.iter().position(loud), frames.iter().rposition(loud)) else { return Err(format!("{} is silent from end to end", name.display())) };
        frames = frames[a..=b].to_vec();
    }
    if to != rate { frames = resample(&frames, rate, to); }
    if make.mono { for f in &mut frames { *f = [(f[0] + f[1]) / 2.0; 2]; } }
    let peak = frames.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    // A sound that would be cut at the top is made quieter even when no level is asked for.
    if peak > SILENCE && (make.level || peak > 1.0) {
        let k = 10f32.powf(if make.level { -1.0 } else { 0.0 } / 20.0) / peak;
        for v in frames.iter_mut().flatten() { *v *= k; }
    }
    let one = make.mono || channels == 1;
    match make.kind {
        Kind::Wav16 => Ok(wav(&frames, to, one, 2)),
        Kind::Wav24 => Ok(wav(&frames, to, one, 3)),
        Kind::Ogg => ogg(&frames, to, one).map_err(|e| format!("{}: {e}", name.display())),
    }
}

/// A WAV file of `wide` bytes a value, in one channel or two.
fn wav(frames: &[[f32; 2]], rate: u32, one: bool, wide: usize) -> Vec<u8> {
    let channels = if one { 1 } else { 2 };
    let step = channels * wide;
    let size = (frames.len() * step) as u32;
    let mut out = Vec::with_capacity(size as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, channels as u8, 0]);
    out.extend(rate.to_le_bytes());
    out.extend((rate * step as u32).to_le_bytes());
    out.extend([step as u8, 0, wide as u8 * 8, 0]);
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    let top = ((1i32 << (wide * 8 - 1)) - 1) as f32;
    for f in frames {
        for v in &f[..channels] { out.extend(&((v.clamp(-1.0, 1.0) * top).round() as i32).to_le_bytes()[..wide]); }
    }
    out
}

fn ogg(frames: &[[f32; 2]], rate: u32, one: bool) -> Result<Vec<u8>, String> {
    use std::num::{NonZeroU8, NonZeroU32};
    use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};
    let said = |e: vorbis_rs::VorbisError| e.to_string();
    let (rate, channels) = (NonZeroU32::new(rate).ok_or("no rate")?, if one { NonZeroU8::MIN } else { NonZeroU8::MIN.saturating_add(1) });
    let mut encoder = VorbisEncoderBuilder::new(rate, channels, Vec::new()).map_err(said)?
        .bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr { target_quality: 0.6 }).build().map_err(said)?;
    for block in frames.chunks(4096) {
        let side = |c: usize| block.iter().map(|f| f[c]).collect::<Vec<f32>>();
        let sides = if one { vec![side(0)] } else { vec![side(0), side(1)] };
        encoder.encode_audio_block(&sides).map_err(said)?;
    }
    encoder.finish().map_err(said)
}

/// The sound at another rate. Going down, what the new rate cannot hold is taken out first,
/// so it does not come back as a whistle.
fn resample(frames: &[[f32; 2]], from: u32, to: u32) -> Frames {
    const REACH: f64 = 24.0;
    let step = from as f64 / to as f64;
    let low = (1.0 / step).min(1.0) * 0.97;
    let half = REACH / low;
    (0..(frames.len() as f64 / step).round() as usize).map(|i| {
        let at = i as f64 * step;
        let (mut sum, mut all) = ([0.0f64; 2], 0.0);
        let first = (at - half).ceil().max(0.0) as usize;
        for (n, frame) in frames.iter().enumerate().take((at + half).floor() as usize + 1).skip(first) {
            let x = n as f64 - at;
            let turn = std::f64::consts::PI * x * low;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { turn.sin() / turn };
            let k = sinc * (0.5 + 0.5 * (std::f64::consts::PI * x / half).cos());
            all += k;
            for c in 0..2 { sum[c] += frame[c] as f64 * k; }
        }
        sum.map(|v| if all.abs() > 1e-9 { (v / all) as f32 } else { 0.0 })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32, long: usize, k: f32) -> Frames {
        (0..long).map(|i| [(i as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * k; 2]).collect()
    }
    fn loud(f: &[[f32; 2]]) -> f32 {
        (f.iter().map(|f| f[0] * f[0]).sum::<f32>() / f.len().max(1) as f32).sqrt()
    }

    #[test]
    fn a_sound_becomes_another_file_and_is_read_back() {
        let mut frames = vec![[0.0; 2]; 4410];
        frames.extend(tone(440.0, 44100, 22050, 0.25));
        frames.extend(vec![[0.0; 2]; 4410]);
        let file = wav(&frames, 44100, false, 3);
        for kind in Kind::ALL {
            let make = Make { kind, rate: Some(22050), mono: true, level: true, trim: true };
            let out = convert(file.clone(), Path::new("a.wav"), &make).unwrap();
            let (back, rate, channels) = crate::audio::read_whole(out, Path::new(&format!("b.{}", kind.ext()))).unwrap();
            assert_eq!((rate, channels), (22050, 1), "{kind:?}");
            assert!(back.len().abs_diff(11025) < 1200, "{kind:?} {}", back.len());
            assert!((loud(&back[2000..9000]) - 0.63).abs() < 0.03, "{kind:?} {}", loud(&back[2000..9000]));
        }
        let same = convert(file.clone(), Path::new("a.wav"), &Make { kind: Kind::Wav24, ..Make::default() }).unwrap();
        assert_eq!(same, file, "nothing asked for, nothing changed");
        assert!(convert(wav(&[[0.0; 2]; 100], 44100, false, 2), Path::new("a.wav"), &Make { trim: true, ..Make::default() }).is_err());
    }

    #[test]
    fn a_lower_rate_lets_no_whistle_in() {
        let high = resample(&tone(15000.0, 48000, 9600, 0.5), 48000, 16000);
        assert!(loud(&high[200..3000]) < 0.01, "{}", loud(&high[200..3000]));
        let low = resample(&tone(1000.0, 48000, 9600, 0.5), 48000, 16000);
        assert!((loud(&low[200..3000]) - 0.3535).abs() < 0.01);
    }
}

//! Clean voice for speech recorded on a phone. A high-pass takes away rumble from handling, traffic
//! and air conditioning, and mains hum at 50 or 60 Hz. RNNoise (the `nnnoiseless` port) says how much of
//! each frequency band is noise, and its answer counts only where the band is near the noise under it, so
//! speech well above the noise keeps its highs. A de-esser turns the harsh band of sharp s sounds down and
//! leaves the rest of the sound in them, and the syllable after them, alone.
//!
//! The result is a second PCM cache per file, made once in the background and played instead of the
//! raw cache by clips with Clean voice on. It has the raw cache's length and every sound on the same
//! sample, so cuts, crossfades, waveforms and word times do not move.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use nnnoiseless::DenoiseState;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::audio::{lock_cache, remove_older_versions, rewrite, with_blocks};
use crate::loudness::Biquad;
use crate::model::{Asset, CHANNELS, SAMPLE_RATE, Stem};
use crate::stems::{ensure_stem, sources, stem_path};

/// Raised whenever the processing changes its output, so voices cleaned before are cleaned again.
pub const VERSION: &str = "voice2";

/// RNNoise works on 10 ms frames and hands each one back a frame later.
const FRAME: usize = DenoiseState::FRAME_SIZE;
const LATENCY: usize = FRAME;
/// RNNoise takes 16-bit sample values in f32.
const I16: f32 = 32_768.0;
const HIGH_PASS_HZ: f64 = 80.0;
/// Quality factors of a 6th-order Butterworth as three biquads: 36 dB per octave, so 50 Hz hum
/// drops by 24 dB while a low male voice at 100 Hz loses 0.3 dB.
const BUTTERWORTH_Q: [f64; 3] = [0.517_638_090_205_041_5, std::f64::consts::FRAC_1_SQRT_2, 1.931_851_652_578_136_6];

/// The gains are found and applied in 21 ms frames every 5.3 ms.
const FFT: usize = 1024;
const HOP: usize = FFT / 4;
const BINS: usize = FFT / 2 + 1;
/// Frames worked on together, 16 s, and the frames around them their gains are found from, 7 s on each side.
const BLOCK: usize = 3000;
const CONTEXT: usize = 1300;

/// Bands of the noise reduction, evenly spaced on a logarithmic scale above 150 Hz.
const NOISE_BANDS: usize = 30;
/// The most a band is turned down: room tone gets quieter instead of cutting out.
const NOISE_MAX_DB: f32 = 18.0;
/// A band this far over the noise is turned down by all RNNoise asks for, and this far over it by nothing.
const NOISY_DB: f32 = 10.0;
const CLEAR_DB: f32 = 24.0;
/// The noise under a band is its level in the quietest tenth of the 5 s before and after, found anew every 1.25 s.
const FLOOR_FRAMES: usize = 937;
const FLOOR_STEP: usize = 234;
/// A band quieter than this is a switched-off microphone or a gap in the file, not the noise of the room.
const SILENT_DB: f32 = -110.0;
/// What is left per frame of how clear a band was, so the end of a word dies away instead of stopping.
const CLEAR_RELEASE: f32 = 0.9;

/// Edges of the bands a sharp s is turned down in.
const HARSH_HZ: [f32; 12] = [3e3, 3.6e3, 4.3e3, 5.1e3, 6.1e3, 7.3e3, 8.7e3, 10.4e3, 12.4e3, 14.8e3, 17.6e3, 24e3];
const HARSH_BANDS: usize = HARSH_HZ.len() - 1;
/// Of a sibilant, a band louder than this against the voice is brought down to it at 8 to 1, by at most 14 dB.
/// Six recordings at a hand-held microphone had the loudest tenth of their sibilants 2 to 8 dB under the voice, and
/// this brings them to 11 dB; a phone across the table had 15 dB, which stays within 1 dB.
const HARSH_DB: f32 = -22.0;
const HARSH_RATIO: f32 = 8.0;
const HARSH_MAX_DB: f32 = 14.0;
/// Share of a cut left a frame later and a frame earlier.
const HARSH_RELEASE: f32 = 0.55;
const HARSH_ATTACK: f32 = 0.25;
/// The level of the voice is that of its body, 200 to 3000 Hz, over 3 s, in which the loud parts count most.
const VOICE_FRAMES: usize = 281;
/// Quieter than -50 dBFS is room tone and no voice, so it has no sharp s either.
const VOICE_FLOOR: f32 = 1e-5;
/// Progress is reported (and a stop request seen) once per second of sound.
const PROGRESS_BLOCKS: usize = SAMPLE_RATE as usize / FRAME;
const _: () = assert!(CHANNELS == 2, "the caches are stereo");
/// Part of the progress bar the cache it reads takes when that is made first.
const SOURCE_SHARE: f32 = 0.3;

/// The cleaned cache made from the cache at `source`: the raw one, a part of it, or the one without reverb. Its name
/// has both versions, so a change of the source, the extraction or the processing makes a new one.
pub fn path_for(cache_dir: &Path, source: &Path) -> PathBuf {
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    cache_dir.join("voice").join(format!("{stem}.{VERSION}.f32"))
}

/// Cleans the voice of `stem` of `asset` unless that is done already, making the cache it is in first when needed.
/// Concurrent callers for the same file (the app's preparation and an export) wait for one of them. An
/// error from `progress` stops the work; the next call starts it again.
pub fn ensure_voice_pcm(
    cache_dir: &Path,
    asset: &Asset,
    stem: Stem,
    mut progress: impl FnMut(f32) -> Result<()>,
) -> Result<PathBuf> {
    let source_share = if stem_path(cache_dir, asset, stem).exists() { 0.0 } else { SOURCE_SHARE };
    let source = ensure_stem(cache_dir, asset, stem, |p| progress(p * source_share))?;
    ensure_cleaned(cache_dir, asset, &source, |p| progress(source_share + p * (1.0 - source_share)))
}

/// Cleans the voice in the cache at `source` of `asset` unless that is done already; concurrent callers
/// wait for one of them, still asking `progress`, so a cancelled export stops at once.
pub fn ensure_cleaned(
    cache_dir: &Path,
    asset: &Asset,
    source: &Path,
    mut progress: impl FnMut(f32) -> Result<()>,
) -> Result<PathBuf> {
    let path = path_for(cache_dir, source);
    let _lock = lock_cache(&path, &mut |_| progress(0.0))?;
    if !path.exists() {
        rewrite(source, &path, |samples, out| clean(samples, out, progress))?;
        let kinds = sources().map(|source| {
            let echo = with_blocks(format!("{source}.{}.{VERSION}", crate::dereverb::VERSION));
            [with_blocks(format!("{source}.{VERSION}")), echo].concat()
        });
        remove_older_versions(&path, asset, &kinds.concat());
    }
    Ok(path)
}

/// Cleans interleaved stereo `input`, handing the result to `out` in order. The output has exactly
/// the input's length and every sound on the same sample. `progress` gets the share done once per
/// second of sound; an error from it stops the work.
pub fn clean(
    input: &[f32],
    mut out: impl FnMut(&[f32]) -> Result<()>,
    mut progress: impl FnMut(f32) -> Result<()>,
) -> Result<()> {
    let frames = input.len() / CHANNELS;
    // Phone video is often mono stored as two equal channels; it is cleaned once.
    let mono = input.as_chunks::<CHANNELS>().0.iter().all(|f| f.iter().all(|&s| s == f[0]));
    let mut channels: Vec<Channel> = (0..if mono { 1 } else { CHANNELS }).map(|_| Channel::new()).collect();
    let bands = Bands::new();
    let mut interleaved = Vec::new();
    let total = frames.div_ceil(HOP);
    let mut read = 0;
    for first in (0..total).step_by(BLOCK) {
        let last = (first + BLOCK).min(total);
        let needed = (last + CONTEXT) * HOP + FFT;
        while read < needed {
            for (c, channel) in channels.iter_mut().enumerate() {
                channel.read(|i| input.get(i * CHANNELS + c).copied().filter(|_| i < frames), read);
            }
            read += FRAME;
            if read.is_multiple_of(FRAME * PROGRESS_BLOCKS) {
                progress((read as f32 / (frames + CONTEXT * HOP + FFT) as f32).min(1.0))?;
            }
        }
        let from = first.saturating_sub(CONTEXT);
        let sound: Vec<Vec<f32>> = channels
            .iter_mut()
            .map(|channel| {
                channel.forget_before(from * HOP);
                channel.block(&bands, from, first..last, total)
            })
            .collect();
        interleaved.clear();
        let length = (last * HOP).min(frames) - first * HOP;
        // A mono source has one cleaned channel, written to both sides.
        let (left, right) = (&sound[0][..length], &sound[sound.len() - 1][..length]);
        interleaved.extend(left.iter().zip(right).flat_map(|(&l, &r)| [l, r]));
        out(&interleaved)?;
    }
    Ok(())
}

/// How likely each 10 ms of interleaved stereo `input` is speech, 0 to 1, as RNNoise hears it.
pub fn speech_likelihood(input: &[f32]) -> Vec<f32> {
    let mut denoise = DenoiseState::new();
    let (mut frame, mut ignored) = ([0f32; FRAME], [0f32; FRAME]);
    input
        .as_chunks::<{ FRAME * CHANNELS }>()
        .0
        .iter()
        .map(|block| {
            for (mono, pair) in frame.iter_mut().zip(block.as_chunks::<CHANNELS>().0) {
                let sum: f32 = pair.iter().filter(|s| s.is_finite()).sum();
                *mono = sum / CHANNELS as f32 * I16;
            }
            denoise.process_frame(&mut ignored, &frame)
        })
        .collect()
}

/// One channel through the whole chain.
struct Channel {
    high_pass: [Biquad; 3],
    denoise: Box<DenoiseState<'static>>,
    /// The high-passed sound and what RNNoise makes of it, in step, from sample `start` on.
    dry: Vec<f32>,
    wet: Vec<f32>,
    start: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
}

impl Channel {
    fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        Self {
            high_pass: BUTTERWORTH_Q.map(|q| Biquad::high_pass(HIGH_PASS_HZ, q)),
            denoise: DenoiseState::new(),
            // Frame `t` starts `FFT - HOP` samples before sample `t * HOP`, and the first of them before the sound.
            dry: vec![0.0; FFT - HOP],
            wet: vec![0.0; FFT - HOP],
            start: 0,
            forward: planner.plan_fft_forward(FFT),
            inverse: planner.plan_fft_inverse(FFT),
            window: (0..FFT).map(|n| (std::f32::consts::PI * n as f32 / FFT as f32).sin()).collect(),
        }
    }

    /// Takes in the 10 ms from sample `from` on; `sample` answers None past the end of the sound.
    fn read(&mut self, sample: impl Fn(usize) -> Option<f32>, from: usize) {
        let mut filtered = [0f32; FRAME];
        for (i, f) in filtered.iter_mut().enumerate() {
            let x = sample(from + i).filter(|x| x.is_finite()).unwrap_or(0.0) as f64;
            *f = self.high_pass.iter_mut().fold(x, |s, stage| stage.run(s)) as f32;
        }
        let mut denoised = [0f32; FRAME];
        self.denoise.process_frame(&mut denoised, &filtered.map(|s| s * I16));
        self.dry.extend(filtered);
        // RNNoise hands each frame back a frame later, so its first is of the time before the sound.
        if from >= LATENCY {
            self.wet.extend(denoised.map(|s| s / I16));
        }
    }

    /// Lets go of the sound before frame `start`'s.
    fn forget_before(&mut self, start: usize) {
        let done = start - self.start;
        self.dry.drain(..done);
        self.wet.drain(..done);
        self.start = start;
    }

    /// The cleaned sound of the frames `wanted`, `HOP` samples each, found from the frames from `from` on, of `total`.
    fn block(&self, bands: &Bands, from: usize, wanted: std::ops::Range<usize>, total: usize) -> Vec<f32> {
        let to = wanted.end + CONTEXT;
        let mut buffer = self.forward.make_input_vec();
        let mut wet = self.forward.make_output_vec();
        let mut dry = vec![Complex32::ZERO; (to - from) * BINS];
        let mut levels = Vec::with_capacity(to - from);
        for (t, dry) in (from..to).zip(dry.chunks_mut(BINS)) {
            let at = t * HOP - self.start;
            for (sound, spectrum) in [(&self.dry, &mut *dry), (&self.wet, &mut wet[..])] {
                for ((x, s), w) in buffer.iter_mut().zip(&sound[at..at + FFT]).zip(&self.window) {
                    *x = s * w;
                }
                self.forward.process(&mut buffer, spectrum).expect("buffers of the planned size");
            }
            levels.push(Levels::new(bands, dry, &wet));
        }
        let with_sound = (total + FFT / HOP - 1).min(to) - from;
        let noise = noise_gains(&levels[..with_sound], from);
        let harsh = harsh_gains(&levels);

        let overlapping_windows = 2.0;
        let scale = 1.0 / (overlapping_windows * FFT as f32);
        let mut sound = vec![0f32; wanted.len() * HOP + 2 * (FFT - HOP)];
        for t in wanted.start..wanted.end + FFT / HOP - 1 {
            let spectrum = &mut dry[(t - from) * BINS..][..BINS];
            let quiet = noise.get(t - from).unwrap_or(&[0.0; NOISE_BANDS]);
            for (bin, value) in spectrum.iter_mut().enumerate() {
                let db = bands.noise[bin].of(quiet) + bands.harsh[bin].of(&harsh[t - from]);
                if db < 0.0 {
                    *value *= 10f32.powf(db / 20.0);
                }
            }
            // The inverse transform takes a real DC and Nyquist band.
            spectrum[0].im = 0.0;
            spectrum[BINS - 1].im = 0.0;
            self.inverse.process(spectrum, &mut buffer).expect("buffers of the planned size");
            let at = (t - wanted.start) * HOP;
            for ((s, b), w) in sound[at..at + FFT].iter_mut().zip(&buffer).zip(&self.window) {
                *s += b * w * scale;
            }
        }
        sound.drain(..FFT - HOP);
        sound
    }
}

/// What a bin takes of the gains of two neighbouring bands.
struct Between {
    band: usize,
    next: f32,
    /// 0 below the first harsh band.
    share: f32,
}

impl Between {
    /// Of `x` among the ascending `centers`.
    fn new(centers: &[f32], x: f32) -> Self {
        let band = centers.partition_point(|&c| c <= x).saturating_sub(1).min(centers.len() - 2);
        let next = ((x - centers[band]) / (centers[band + 1] - centers[band])).clamp(0.0, 1.0);
        Self { band, next, share: 1.0 }
    }

    fn of(&self, gains: &[f32]) -> f32 {
        (gains[self.band] * (1.0 - self.next) + gains[self.band + 1] * self.next) * self.share
    }
}

/// Which bins make a band, and which bands a bin is turned down by.
struct Bands {
    noise_edges: Vec<usize>,
    harsh_edges: Vec<usize>,
    noise: Vec<Between>,
    harsh: Vec<Between>,
}

impl Bands {
    fn new() -> Self {
        let bin = |hz: f32| hz * FFT as f32 / SAMPLE_RATE as f32;
        let (low, high) = (150f32, SAMPLE_RATE as f32 / 2.0);
        let edge = |i: usize| bin(low * (high / low).powf(i as f32 / (NOISE_BANDS - 1) as f32)).round() as usize;
        let noise_edges: Vec<usize> = std::iter::once(0).chain((0..NOISE_BANDS - 1).map(edge)).chain([BINS]).collect();
        let harsh_edges: Vec<usize> = HARSH_HZ.iter().map(|&hz| (bin(hz).ceil() as usize).min(BINS)).collect();
        let noise_centers: Vec<f32> = noise_edges.windows(2).map(|e| (e[0] + e[1] - 1) as f32 / 2.0).collect();
        let harsh_centers: Vec<f32> = HARSH_HZ.windows(2).map(|e| (e[0] * e[1]).sqrt().ln()).collect();
        // Turning down fades in over the third of an octave under the first harsh band's centre.
        let onset = (HARSH_HZ[0] * 0.85).ln();
        let harsh = (0..BINS).map(|i| {
            let hz = (i as f32 * SAMPLE_RATE as f32 / FFT as f32).max(1.0).ln();
            let share = ((hz - onset) / (harsh_centers[0] - onset)).clamp(0.0, 1.0);
            Between { share, ..Between::new(&harsh_centers, hz) }
        });
        Self {
            noise: (0..BINS).map(|i| Between::new(&noise_centers, i as f32)).collect(),
            harsh: harsh.collect(),
            noise_edges,
            harsh_edges,
        }
    }
}

fn decibels(power: f32) -> f32 {
    10.0 * (power + 1e-12).log10()
}

/// Levels of one frame, as the power of the sound in them.
struct Levels {
    /// dB in each band of the noise reduction, and the gain RNNoise has there.
    noise: [f32; NOISE_BANDS],
    denoised: [f32; NOISE_BANDS],
    harsh: [f32; HARSH_BANDS],
    /// 200 to 3000 Hz, and 4 to 16 kHz.
    body: f32,
    high: f32,
}

impl Levels {
    fn new(bands: &Bands, dry: &[Complex32], wet: &[Complex32]) -> Self {
        let power =
            |spectrum: &[Complex32]| spectrum.iter().map(|v| v.norm_sqr()).sum::<f32>() * 4.0 / (FFT * FFT) as f32;
        let hz = |from: f32, to: f32| {
            let bin = |hz: f32| (hz * FFT as f32 / SAMPLE_RATE as f32).ceil() as usize;
            power(&dry[bin(from)..bin(to)])
        };
        let noise = std::array::from_fn(|b| decibels(power(&dry[bands.noise_edges[b]..bands.noise_edges[b + 1]])));
        Self {
            noise,
            denoised: std::array::from_fn(|b| {
                let left = decibels(power(&wet[bands.noise_edges[b]..bands.noise_edges[b + 1]]));
                (left - noise[b]).clamp(-NOISE_MAX_DB, 0.0)
            }),
            harsh: std::array::from_fn(|b| power(&dry[bands.harsh_edges[b]..bands.harsh_edges[b + 1]])),
            body: hz(200.0, 3_000.0),
            high: hz(4_000.0, 16_000.0),
        }
    }
}

/// Gains in dB of each frame against noise; the first of `levels` is frame `from` of the sound.
fn noise_gains(levels: &[Levels], from: usize) -> Vec<[f32; NOISE_BANDS]> {
    let count = levels.len();
    let smooth: Vec<[f32; NOISE_BANDS]> = (0..count)
        .map(|t| {
            let near = &levels[t.saturating_sub(4)..(t + 5).min(count)];
            std::array::from_fn(|b| near.iter().map(|l| l.noise[b]).sum::<f32>() / near.len() as f32)
        })
        .collect();
    let mut floor = [0f32; NOISE_BANDS];
    let mut clear = [0f32; NOISE_BANDS];
    let mut sorted = Vec::new();
    (0..count)
        .map(|t| {
            // The same moments in every block, so blocks join without a step.
            if t == 0 || (from + t).is_multiple_of(FLOOR_STEP) {
                let around = &smooth[t.saturating_sub(FLOOR_FRAMES)..(t + FLOOR_FRAMES).min(count)];
                for (b, floor) in floor.iter_mut().enumerate() {
                    sorted.clear();
                    sorted.extend(around.iter().map(|s| s[b]).filter(|&level| level > SILENT_DB));
                    let quietest = sorted.len() / 10;
                    *floor = if sorted.is_empty() {
                        SILENT_DB
                    } else {
                        *sorted.select_nth_unstable_by(quietest, f32::total_cmp).1
                    };
                }
            }
            std::array::from_fn(|b| {
                let over = levels[t].noise[b].max(smooth[t][b] - 3.0) - floor[b];
                let now = ((over - NOISY_DB) / (CLEAR_DB - NOISY_DB)).clamp(0.0, 1.0);
                clear[b] = now.max(clear[b] * CLEAR_RELEASE);
                levels[t].denoised[b] * (1.0 - clear[b])
            })
        })
        .collect()
}

/// Gains in dB of each frame against sharp sibilants.
fn harsh_gains(levels: &[Levels]) -> Vec<[f32; HARSH_BANDS]> {
    let half = VOICE_FRAMES / 2;
    let weights: Vec<f32> = (0..VOICE_FRAMES)
        .map(|i| (std::f32::consts::PI * (i + 1) as f32 / (VOICE_FRAMES + 1) as f32).sin().powi(2))
        .collect();
    let mut gains: Vec<[f32; HARSH_BANDS]> = (0..levels.len())
        .map(|t| {
            let level = &levels[t];
            // From 0 where the highs are 6 dB under the body, as in a bright vowel, to 1 where they are as loud.
            let sibilant = ((decibels(level.high) - decibels(level.body) + 6.0) / 6.0).clamp(0.0, 1.0);
            if sibilant == 0.0 || level.high < VOICE_FLOOR {
                return [0.0; HARSH_BANDS];
            }
            let (mut sum, mut weight) = (0f32, 1e-20f32);
            for i in t.saturating_sub(half)..(t + half + 1).min(levels.len()) {
                let body = levels[i].body * weights[i + half - t];
                sum += body * levels[i].body;
                weight += body;
            }
            let voice = decibels((sum / weight).max(VOICE_FLOOR));
            let cut: [f32; HARSH_BANDS] = std::array::from_fn(|b| {
                let over = (decibels(level.harsh[b]) - voice - HARSH_DB).max(0.0);
                -(over * (1.0 - 1.0 / HARSH_RATIO)).min(HARSH_MAX_DB) * sibilant
            });
            // Neighbouring bands move together, so a sibilant keeps its shape.
            std::array::from_fn(|b| {
                0.25 * cut[b.saturating_sub(1)] + 0.5 * cut[b] + 0.25 * cut[(b + 1).min(HARSH_BANDS - 1)]
            })
        })
        .collect();
    for t in 1..gains.len() {
        let before = gains[t - 1];
        gains[t].iter_mut().zip(before).for_each(|(g, b)| *g = g.min(b * HARSH_RELEASE));
    }
    for t in (1..gains.len()).rev() {
        let after = gains[t];
        gains[t - 1].iter_mut().zip(after).for_each(|(g, a)| *g = g.min(a * HARSH_ATTACK));
    }
    gains
}

impl Biquad {
    /// RBJ cookbook high-pass.
    fn high_pass(hz: f64, q: f64) -> Self {
        let w = std::f64::consts::TAU * hz / SAMPLE_RATE as f64;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b = [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0].map(|v| v / a0);
        Self { b, a: [-2.0 * cos / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: f64 = SAMPLE_RATE as f64;

    /// Deterministic white noise in -1..1.
    struct Noise(u64);
    impl Noise {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 52) as f64 - 1.0
        }
    }

    /// A sung vowel: a glottal pulse train around 130 Hz with a slow vibrato through three formant
    /// resonators of an "a" (700, 1220, 2600 Hz), which RNNoise hears as a voice.
    fn vowel(n: usize) -> Vec<f64> {
        let formants = [(700.0, 80.0, 1.0), (1220.0, 90.0, 0.5), (2600.0, 120.0, 0.25)];
        let mut resonators: Vec<(f64, f64, f64, [f64; 2])> = formants
            .iter()
            .map(|&(hz, bandwidth, gain): &(f64, f64, f64)| {
                let r = (-std::f64::consts::PI * bandwidth / RATE).exp();
                (2.0 * r * (TAU * hz / RATE).cos(), -r * r, gain, [0.0; 2])
            })
            .collect();
        let mut phase = 0.0;
        (0..n)
            .map(|i| {
                let f0 = 130.0 + 6.0 * (TAU * 5.0 * i as f64 / RATE).sin();
                phase += f0 / RATE;
                let pulse = if phase >= 1.0 {
                    phase -= 1.0;
                    1.0
                } else {
                    0.0
                };
                resonators
                    .iter_mut()
                    .map(|(a1, a2, gain, y)| {
                        let out = pulse + *a1 * y[0] + *a2 * y[1];
                        *y = [out, y[0]];
                        out * *gain
                    })
                    .sum::<f64>()
            })
            .collect()
    }

    fn cleaned(input: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        let collect = |frames: &[f32]| {
            out.extend_from_slice(frames);
            Ok(())
        };
        clean(input, collect, |_| Ok(())).unwrap();
        out
    }

    /// Mono test signal as interleaved stereo, cleaned.
    fn run(signal: &[f64]) -> Vec<f64> {
        let input: Vec<f32> = signal.iter().flat_map(|&s| [s as f32; CHANNELS]).collect();
        let out = cleaned(&input);
        assert_eq!(out.len(), input.len());
        out.as_chunks::<CHANNELS>().0.iter().map(|f| f[0] as f64).collect()
    }

    fn rms_db(x: &[f64]) -> f64 {
        10.0 * (x.iter().map(|s| s * s).sum::<f64>() / x.len().max(1) as f64).log10()
    }

    /// Level of one frequency in dB.
    fn tone_db(x: &[f64], hz: f64) -> f64 {
        let (re, im) = x.iter().enumerate().fold((0.0, 0.0), |(re, im), (n, &s)| {
            let a = TAU * hz * n as f64 / RATE;
            (re + s * a.cos(), im + s * a.sin())
        });
        20.0 * ((re * re + im * im).sqrt() * 2.0 / x.len() as f64).log10()
    }

    fn sine(hz: f64, amplitude: f64, n: usize) -> impl Iterator<Item = f64> {
        (0..n).map(move |i| amplitude * (TAU * hz * i as f64 / RATE).sin())
    }

    /// Speech bursts in steady noise with mains hum under them: the noise between the bursts and the
    /// hum drop, the bursts keep their level, and nothing moves in time.
    #[test]
    fn chain_lowers_noise_and_hum_between_words_and_keeps_the_voice() {
        let second = SAMPLE_RATE as usize;
        let (word, pause) = (second * 3 / 10, second * 4 / 10);
        let voice = vowel(word);
        let peak = voice.iter().fold(0.0f64, |m, s| m.max(s.abs()));
        let mut noise = Noise(42);
        let mut speech = Vec::new();
        let mut words = Vec::new();
        for _ in 0..6 {
            speech.extend(std::iter::repeat_n(0.0, pause));
            words.push(speech.len());
            speech.extend(voice.iter().map(|s| s / peak * 0.3));
        }
        speech.extend(std::iter::repeat_n(0.0, pause));
        let n = speech.len();
        // White noise at -45 dBFS in one take, hum at -26 dBFS in another.
        let mut input: Vec<f64> = speech.iter().map(|s| s + noise.next() * 0.0097).collect();
        // The microphone is switched on a second late.
        input[..second].fill(0.0);
        let output = run(&input);
        let humming: Vec<f64> = speech.iter().zip(sine(50.0, 0.07, n)).map(|(s, h)| s + h).collect();
        let hum_drop = tone_db(&run(&humming)[second..], 50.0) - tone_db(&humming[second..], 50.0);
        // Pauses and words after the first second, when RNNoise has settled; their middles only.
        let pauses = words[2..].iter().map(|&w| (w - pause * 3 / 4, pause / 2));
        let level = |x: &[f64], parts: &mut dyn Iterator<Item = (usize, usize)>| {
            rms_db(&parts.flat_map(|(from, len)| x[from..from + len].iter().copied()).collect::<Vec<_>>())
        };
        let noise_drop = level(&output, &mut pauses.clone()) - level(&input, &mut pauses.clone());
        let spoken = || words[2..].iter().map(|&w| (w + word / 6, word * 2 / 3));
        let voice_change = level(&output, &mut spoken()) - level(&input, &mut spoken());
        eprintln!(
            "chain: noise between words {noise_drop:+.1} dB, voice {voice_change:+.2} dB, 50 Hz hum {hum_drop:+.1} dB"
        );
        assert!(noise_drop < -10.0, "noise between words only {noise_drop:.1} dB lower");
        assert!(voice_change.abs() < 3.0, "the voice changed by {voice_change:.2} dB");
        assert!(hum_drop < -20.0, "hum only {hum_drop:.1} dB lower");
        // In step: the voice lines up at lag 0, not a frame early or late. The reference is the
        // input through the same high-pass, whose phase moves a 700 Hz formant by 5 samples.
        let mut stages = BUTTERWORTH_Q.map(|q| Biquad::high_pass(HIGH_PASS_HZ, q));
        let reference: Vec<f64> = input.iter().map(|&x| stages.iter_mut().fold(x, |s, b| b.run(s))).collect();
        let a = &reference[words[3]..words[3] + word];
        let lag = (-600i64..=600)
            .max_by(|&x, &y| {
                let corr = |lag: i64| {
                    a.iter()
                        .enumerate()
                        .map(|(i, s)| s * output[(words[3] as i64 + i as i64 + lag) as usize])
                        .sum::<f64>()
                };
                corr(x).total_cmp(&corr(y))
            })
            .unwrap();
        assert_eq!(lag, 0, "the cleaned voice is {lag} samples off");
    }

    #[test]
    fn output_keeps_length_click_position_and_is_deterministic() {
        for frames in [0, 1, 479, 480, 481, 12_345, BLOCK * HOP, BLOCK * HOP + 1] {
            let input = vec![0.25f32; frames * CHANNELS];
            assert_eq!(cleaned(&input).len(), input.len(), "{frames} frames");
        }
        let mut click = vec![0.0; SAMPLE_RATE as usize];
        click[20_000] = 0.5;
        let output = run(&click);
        let loudest = (0..output.len()).max_by(|&a, &b| output[a].abs().total_cmp(&output[b].abs())).unwrap();
        assert_eq!(loudest, 20_000, "the click moved");
        // Real stereo: two channels cleaned apart, twice with the same result.
        let mut noise = Noise(3);
        let stereo: Vec<f32> = (0..SAMPLE_RATE as usize * 2).map(|_| (noise.next() * 0.1) as f32).collect();
        let first = cleaned(&stereo);
        assert!(
            first.iter().zip(cleaned(&stereo)).all(|(a, b)| a.to_bits() == b.to_bits()),
            "same input, other output"
        );
        assert!(first.iter().all(|s| s.is_finite()));
    }

    /// A sharp s between two vowels gets softer, and neither the vowel after it nor the highs of the vowels do.
    #[test]
    fn a_sharp_s_softens_and_the_vowels_around_it_stay() {
        let second = SAMPLE_RATE as usize;
        let voice = vowel(second * 3 / 10);
        let peak = voice.iter().fold(0.0f64, |m, s| m.max(s.abs()));
        let mut noise = Noise(11);
        let mut hiss = [0.541_196_100_146_197, 1.306_562_964_876_376_6].map(|q| Biquad::high_pass(5_500.0, q));
        let mut input = Vec::new();
        let mut sibilants = Vec::new();
        for _ in 0..6 {
            input.extend(std::iter::repeat_n(0.0, second * 3 / 10));
            input.extend(voice.iter().map(|s| s / peak * 0.3));
            sibilants.push(input.len());
            input.extend((0..second / 10).map(|_| hiss.iter_mut().fold(noise.next() * 0.2, |s, b| b.run(s))));
            input.extend(voice.iter().map(|s| s / peak * 0.3));
        }
        let output = run(&input);
        let mut stages = BUTTERWORTH_Q.map(|q| Biquad::high_pass(HIGH_PASS_HZ, q));
        let before: Vec<f64> = input.iter().map(|&x| stages.iter_mut().fold(x, |s, b| b.run(s))).collect();
        let change = |x: &[f64], y: &[f64], from: usize, to: usize| {
            let level = |x: &[f64]| {
                rms_db(&sibilants[2..].iter().flat_map(|&s| x[s + from..s + to].iter().copied()).collect::<Vec<_>>())
            };
            level(y) - level(x)
        };
        let highs = |x: &[f64]| {
            let mut stage = Biquad::high_pass(3_000.0, std::f64::consts::FRAC_1_SQRT_2);
            x.iter().map(|&s| stage.run(s)).collect::<Vec<_>>()
        };
        let (s_end, ms) = (second / 10, second / 1000);
        let sharp = change(&before, &output, 20 * ms, s_end - 20 * ms);
        let after = change(&before, &output, s_end + 10 * ms, s_end + 60 * ms);
        let bright = change(&highs(&before), &highs(&output), s_end + 60 * ms, s_end + 250 * ms);
        eprintln!("de-esser: s {sharp:+.1} dB, vowel after it {after:+.2} dB, highs of the vowel {bright:+.2} dB");
        assert!(sharp < -4.0, "the sharp s only went down by {sharp:.1} dB");
        assert!(after.abs() < 0.5, "the vowel after the s changed by {after:.2} dB");
        assert!(bright.abs() < 1.0, "the highs of the vowel changed by {bright:.2} dB");
    }

    #[test]
    fn a_stop_request_ends_cleaning_within_a_second_of_sound() {
        let input = vec![0.1f32; SAMPLE_RATE as usize * 10 * CHANNELS];
        let mut written = 0;
        let count = |frames: &[f32]| {
            written += frames.len() / CHANNELS;
            Ok(())
        };
        let error = clean(&input, count, |_| anyhow::bail!("CANCELLED: stop")).unwrap_err();
        assert!(error.to_string().starts_with("CANCELLED"));
        assert!(written <= SAMPLE_RATE as usize, "{written} frames cleaned after the stop");
    }
}

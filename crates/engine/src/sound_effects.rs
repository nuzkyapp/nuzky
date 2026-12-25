//! The voice changer, the equalizer and the rooms a clip's sound plays in, worked out while it plays.
//!
//! The sound goes through in this order: the voice changer, the equalizer, the clip's fades, the room, then a gain that
//! keeps the clip as loud as it was and a limiter that holds its peaks. The room comes after the fades and hears only
//! what the clip plays, so its tail rings on past the clip's end and never carries sound that was cut away.
//!
//! Everything is a function of the file and the timeline alone: the sound is made in blocks on a fixed grid, each from
//! the sound around it, with filters of finite length. Whatever order or size of buffer asks for them, the blocks come
//! out the same to the bit, so playback from any place, playback backwards and the export sound the same.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::audio::PEAK_FRAMES;
use crate::level;
use crate::loudness::db_to_gain;
use crate::model::{Clip, ClipContent, Equalizer, Room, RoomKind, SAMPLE_RATE, VoiceEffect, VoiceEffectKind};

pub(crate) type Frame = [f32; 2];
const RATE: f64 = SAMPLE_RATE as f64;

/// Frames per block of the grid, 85 ms.
pub(crate) const GRID: usize = 4096;
/// The voice changer and the equalizer read a block and its neighbours; their filters reach less far than one block.
const AROUND: usize = 3 * GRID;
const SHAPE_FFT: usize = 4 * GRID;
/// How far the filters of a voice and those of the equalizer reach, each side.
const VOICE_REACH: usize = 512;
const EQUALIZER_REACH: usize = 1024;

/// The corners of the equalizer's shelves and the middle of its bell, in Hz.
const BASS_HZ: f64 = 200.0;
const MID_HZ: f64 = 1_000.0;
const TREBLE_HZ: f64 = 4_000.0;

/// How far Higher and Lower move a voice at full strength, in semitones.
const HIGHER: f64 = 8.0;
const LOWER: f64 = -7.0;
/// The strength from which a voice has all of its character; more only drives it harder.
const FULL_FROM: f32 = 0.7;

/// A robot speaks at one pitch: every period of it is a pulse with the sound's spectrum at that moment.
const ROBOT_PERIOD: i64 = 400;
const ROBOT_FRAME: usize = 768;
/// Above this the pulses keep the voice's own phase, so s and t stay crisp.
const ROBOT_CRISP_HZ: f64 = 4_500.0;

/// The limiter holds peaks here, over this many frames each side.
const CEILING_DB: f64 = -1.0;
const HOLD: usize = 480;

/// The loudness an effect changes is measured on this many half seconds of a file where it is loud.
const LOUD_LOOKS: usize = 6;
const LOOK: usize = 6 * GRID;
/// Peaks this near the word they are in make it a word, 60 ms of it; stored peaks all under this one are too coarse to
/// tell, and without stored ones at most this many are read, 10 min of them.
const WORD_PEAKS: usize = 3;
const COARSE_PEAK: u8 = 16;
const PEAKS_READ: usize = 30_000;
const MAKEUP_DB: (f64, f64) = (-18.0, 18.0);

/// What a clip's sound goes through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Effects {
    pub voice: VoiceEffect,
    pub equalizer: Equalizer,
    pub room: Room,
}

impl Effects {
    /// `None` for a clip without any, which plays as it always did.
    pub(crate) fn of(clip: &Clip) -> Option<Self> {
        let ClipContent::Media { voice_effect, equalizer, room, .. } = &clip.content else { return None };
        let effects = Self { voice: *voice_effect, equalizer: *equalizer, room: *room };
        (!voice_effect.is_none() || !equalizer.is_flat() || !room.is_none()).then_some(effects)
    }

    /// How much higher the voice plays, as a ratio of frequencies.
    pub(crate) fn pitch(&self) -> f64 {
        let semitones = match self.voice.kind {
            VoiceEffectKind::Higher => HIGHER,
            VoiceEffectKind::Lower => LOWER,
            _ => return 1.0,
        };
        2f64.powf(semitones * f64::from(self.voice.strength) / 12.0)
    }

    /// Frames the room rings on after the sound.
    pub(crate) fn tail(&self) -> i64 {
        crate::audio::us_to_samples(self.room.tail_us())
    }
}

/// How loud a file's sound is where it is loud, and the gain that keeps it so through its effects.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Calibration {
    reference: f32,
    gain: f32,
}

/// Measures `effects` on a file of `frames` frames that `read` reads, once for each `file`, which names the file and all
/// that changes how it sounds before its effects. `peaks` are those of the sound `read` reads, when they are stored, and
/// `rate` is how fast it is read, as a pitch does.
pub(crate) fn calibrate(
    file: &str,
    effects: &Effects,
    rate: f64,
    frames: usize,
    peaks: impl FnOnce() -> Option<Vec<u8>>,
    read: impl Fn(usize) -> Frame,
) -> Calibration {
    static KNOWN: Mutex<Option<HashMap<String, Calibration>>> = Mutex::new(None);
    static HEARD: Mutex<Vec<(String, Arc<Vec<Frame>>)>> = Mutex::new(Vec::new());
    let known = || KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let heard = || HEARD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let key = format!("{file} {effects:?}");
    if let Some(found) = known().get_or_insert_default().get(&key) {
        return *found;
    }
    let before = heard().iter().find(|(known, _)| known == file).map(|(_, sound)| sound.clone());
    let sound = before.unwrap_or_else(|| {
        let sound = Arc::new(loud_parts(frames, peaks(), read));
        let mut heard = heard();
        heard.insert(0, (file.to_owned(), sound.clone()));
        heard.truncate(8);
        sound
    });
    let reference = level_of(&sound);
    let mut found = Calibration { reference: reference.max(1e-4), gain: 1.0 };
    if reference > 1e-4 {
        let mut rack = Rack::new(*effects, found);
        let length = sound.len();
        let mut plain = |from: i64, out: &mut [Frame]| {
            for (i, frame) in (from..).zip(out) {
                let at = (i as f64 * rate).rem_euclid(length as f64);
                let (index, t) = (at as usize, at.fract() as f32);
                let (a, b) = (sound[index], sound[(index + 1) % length]);
                *frame = std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t);
            }
        };
        let blocks = (length / GRID).max(1) as i64;
        let settled = effects.tail() / GRID as i64;
        let processed: Vec<Frame> =
            (settled..settled + blocks).flat_map(|n| rack.block(n, &mut plain, &|_| 1.0).to_vec()).collect();
        let loudness = |part: &[Frame]| level::integrated_lufs(&level::blocks_of(part.as_flattened()));
        if let (Some(before), Some(after)) = (loudness(&sound), loudness(&processed)) {
            found.gain = db_to_gain((before - after).clamp(MAKEUP_DB.0, MAKEUP_DB.1));
        }
    }
    let mut known = known();
    let known = known.get_or_insert_default();
    if known.len() >= 1024 {
        known.clear();
    }
    known.insert(key, found);
    found
}

fn power_of(part: &[Frame]) -> f64 {
    part.iter().flatten().map(|s| f64::from(s * s)).sum::<f64>() / (2 * part.len()).max(1) as f64
}

/// The level of a sound without its pauses: of its 10 ms that are at most 10 dB under the mean.
fn level_of(sound: &[Frame]) -> f32 {
    let parts: Vec<f64> = sound.chunks(level::BLOCK).map(power_of).collect();
    let mean = |of: &[f64]| of.iter().sum::<f64>() / of.len().max(1) as f64;
    let gate = mean(&parts) * 0.1;
    let loud: Vec<f64> = parts.into_iter().filter(|&p| p >= gate).collect();
    mean(&loud).sqrt() as f32
}

/// Up to `LOUD_LOOKS` parts of a file where it is loud, one after another: its speech, however little of it there is, and
/// of all of it rather than its loudest shout. `peaks` are the file's peaks over 20 ms, all of them, so not even one word
/// is missed; without them they are read here. A clap is over sooner than any word and is no measure of a voice.
fn loud_parts(frames: usize, peaks: Option<Vec<u8>>, read: impl Fn(usize) -> Frame) -> Vec<Frame> {
    let all = frames.div_ceil(PEAK_FRAMES);
    let stored = peaks.filter(|peaks| peaks.len() == all && peaks.iter().any(|&peak| peak >= COARSE_PEAK));
    let apart = if stored.is_some() { 1 } else { all.div_ceil(PEAKS_READ).max(1) };
    let peaks: Vec<f32> = match stored {
        Some(peaks) => peaks.into_iter().map(f32::from).collect(),
        None => (0..all)
            .step_by(apart)
            .map(|index| index * PEAK_FRAMES..((index + 1) * PEAK_FRAMES).min(frames))
            .map(|part| part.step_by(4).flat_map(&read).fold(0f32, |most, s| most.max(s.abs())))
            .collect(),
    };
    let lasts = |index: usize| {
        let near = &peaks[index.saturating_sub(5)..(index + 6).min(peaks.len())];
        apart > 1 || near.iter().filter(|&&peak| peak >= peaks[index] / 4.0).count() >= WORD_PEAKS.min(peaks.len())
    };
    let mut loud: Vec<usize> = (0..peaks.len()).filter(|&index| peaks[index] > 0.0).collect();
    if loud.iter().any(|&index| lasts(index)) {
        loud.retain(|&index| lasts(index));
    }
    loud.sort_by(|&a, &b| peaks[b].total_cmp(&peaks[a]));
    let Some(loudest) = loud.first().map(|&index| peaks[index]) else { return Vec::new() };
    let mut ranked = peaks.clone();
    ranked.sort_by(f32::total_cmp);
    let room = ranked[ranked.len() / 10];
    let bar = if loudest >= room * 4.0 { (loudest / 10.0).max(room * 3.16) } else { loudest / 4.0 };
    loud.retain(|&index| peaks[index] >= bar);

    let look = LOOK.min(frames);
    let step = (loud.len() / LOUD_LOOKS).max(1);
    let mut chosen: Vec<usize> = Vec::new();
    for rank in (step / 2..step).chain(0..step / 2).flat_map(|first| (first..loud.len()).step_by(step)) {
        let middle = loud[rank] * apart * PEAK_FRAMES + PEAK_FRAMES / 2;
        let from = middle.saturating_sub(look / 2).min(frames - look);
        if chosen.iter().all(|&other| from.abs_diff(other) >= look) {
            chosen.push(from);
        }
        if chosen.len() == LOUD_LOOKS {
            break;
        }
    }
    let fade = 240.min(look / 2).max(1);
    let edge = |i: usize| (i.min(look - 1 - i) as f32 / fade as f32).min(1.0);
    chosen
        .into_iter()
        .flat_map(|from| (0..look).map(move |i| (from + i, i)))
        .map(|(at, i)| read(at).map(|s| s * edge(i)))
        .collect()
}

/// A real FFT of one length, both ways.
struct Fft {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
}

impl Fft {
    fn new(length: usize) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        Self { forward: planner.plan_fft_forward(length), inverse: planner.plan_fft_inverse(length) }
    }

    fn spectrum(&self, mut signal: Vec<f32>) -> Vec<Complex32> {
        let mut out = self.forward.make_output_vec();
        self.forward.process(&mut signal, &mut out).expect("the lengths are the plan's");
        out
    }

    /// The signal of `spectrum`, back at its own level.
    fn signal(&self, mut spectrum: Vec<Complex32>) -> Vec<f32> {
        let mut out = self.inverse.make_output_vec();
        for end in [0, spectrum.len() - 1] {
            spectrum[end].im = 0.0;
        }
        self.inverse.process(&mut spectrum, &mut out).expect("the lengths are the plan's");
        let scale = 1.0 / out.len() as f32;
        out.iter_mut().for_each(|s| *s *= scale);
        out
    }
}

static SHAPE: LazyLock<Fft> = LazyLock::new(|| Fft::new(SHAPE_FFT));
static ROOM: LazyLock<Fft> = LazyLock::new(|| Fft::new(2 * GRID));
static ROBOT: LazyLock<Fft> = LazyLock::new(|| Fft::new(ROBOT_FRAME));

fn hann(n: usize, length: usize) -> f64 {
    0.5 - 0.5 * (TAU * n as f64 / length as f64).cos()
}

/// The response, for `SHAPE`, of a filter that changes levels by `curve` of the frequency and moves nothing in time, so
/// a filtered sound mixes with its original without a hole. It reaches `reach` frames each side.
fn filter(reach: usize, curve: impl Fn(f64) -> f64) -> Vec<f32> {
    let bins = SHAPE_FFT / 2 + 1;
    let ideal = (0..bins).map(|b| Complex32::new(curve(b as f64 * RATE / SHAPE_FFT as f64) as f32, 0.0)).collect();
    let mut taps = SHAPE.signal(ideal);
    for (n, tap) in taps.iter_mut().enumerate() {
        let away = n.min(SHAPE_FFT - n);
        *tap *= if away < reach { hann(reach + away, 2 * reach) as f32 } else { 0.0 };
    }
    SHAPE.spectrum(taps).into_iter().map(|c| c.re).collect()
}

/// 0 below `from`, 1 above `to`, on the scale of octaves.
fn rise(hz: f64, from: f64, to: f64) -> f64 {
    let t = ((hz.max(1.0) / from).log2() / (to / from).log2()).clamp(0.0, 1.0);
    0.5 - 0.5 * (PI * t).cos()
}

/// A hill of `db` at `at` Hz, about `octaves` wide.
fn hill(hz: f64, at: f64, octaves: f64, db: f64) -> f64 {
    let away = (hz.max(1.0) / at).log2() / octaves;
    10f64.powf(db * (-away * away).exp() / 20.0)
}

/// What the equalizer does at `hz`: shelves that are halfway at their corner, and a bell between them.
fn equalizer_curve(equalizer: &Equalizer, hz: f64) -> f64 {
    let shelf = |away: f64| 1.0 / (1.0 + away * away);
    let hz = hz.max(1.0);
    let db =
        f64::from(equalizer.bass_db) * shelf(hz / BASS_HZ) + f64::from(equalizer.treble_db) * shelf(TREBLE_HZ / hz);
    10f64.powf(db / 20.0) * hill(hz, MID_HZ, 1.3, f64::from(equalizer.mid_db))
}

/// A small loudspeaker with a voice squeezed into it.
struct Speaker {
    before: Vec<f32>,
    after: Vec<f32>,
    /// How far quiet and loud words come together, 0 to 1.
    squeeze: f32,
    /// How hard it is driven, where it starts to distort.
    drive: f32,
    /// Noise of the air under the voice, relative to it.
    hiss: f32,
}

impl Speaker {
    fn new(kind: VoiceEffectKind, strength: f32) -> Option<Self> {
        let band =
            |hz: f64, low: f64, high: f64| rise(hz, low * 0.8, low * 1.2) * (1.0 - rise(hz, high * 0.9, high * 1.15));
        let harder = strength / FULL_FROM;
        let (low, high, squeeze, drive, hiss) = match kind {
            VoiceEffectKind::Telephone => (300.0, 3_400.0, 0.3, 0.3, 0.0),
            VoiceEffectKind::Megaphone => (480.0, 4_600.0, 0.5, 1.1, 0.0),
            VoiceEffectKind::Radio => (190.0, 4_300.0, 0.55, 0.45, 0.02),
            _ => return None,
        };
        let voicing = |hz: f64| match kind {
            VoiceEffectKind::Telephone => hill(hz, 1_900.0, 0.8, 3.0),
            VoiceEffectKind::Megaphone => hill(hz, 1_500.0, 0.55, 10.0) * hill(hz, 2_900.0, 0.35, 5.0),
            _ => hill(hz, 1_100.0, 1.0, 4.0),
        };
        Some(Self {
            before: filter(VOICE_REACH, |hz| band(hz, low, high) * voicing(hz)),
            after: filter(VOICE_REACH, |hz| band(hz, low, high)),
            squeeze,
            drive: drive * harder,
            hiss: hiss * harder,
        })
    }

    /// Plays `sound`, whose first frame is `first` on the timeline, for a voice whose level is `reference`.
    fn play(&self, sound: &[Vec<f32>; 2], first: i64, reference: f32) -> [Vec<f32>; 2] {
        const REACH: usize = 1200;
        let mut heard = both(sound, |channel| filtered(channel, &self.before));
        let mut sums = Vec::with_capacity(SHAPE_FFT + 1);
        sums.push(0.0f64);
        for n in 0..SHAPE_FFT {
            sums.push(sums[n] + f64::from(heard[0][n].powi(2) + heard[1][n].powi(2)) / 2.0);
        }
        const QUIET: f32 = 0.1;
        let gain = |n: usize| {
            let (from, to) = (n.saturating_sub(REACH), (n + REACH).min(SHAPE_FFT));
            let level = (((sums[to] - sums[from]) / (to - from) as f64).max(0.0).sqrt() as f32 / reference).max(1e-5);
            level.max(QUIET).powf(-self.squeeze) * (level / QUIET).min(1.0)
        };
        let gains: Vec<f32> = (0..SHAPE_FFT).map(gain).collect();
        let level = self.drive / (1.0 + self.drive * self.drive).sqrt();
        for channel in &mut heard {
            for (n, sample) in channel.iter_mut().enumerate() {
                let driven = (*sample / reference * gains[n] * self.drive).tanh() / level;
                *sample = (driven + noise(first + n as i64) * self.hiss) * reference;
            }
        }
        both(&heard, |channel| filtered(channel, &self.after))
    }
}

/// White noise that depends on the place on the timeline alone, -1 to 1.
fn noise(at: i64) -> f32 {
    let mut z = (at as u64).wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u32 << 23) as f32 - 1.0
}

/// `work` on both channels, once when they are the same, as in most speech.
fn both(sound: &[Vec<f32>; 2], work: impl Fn(&[f32]) -> Vec<f32>) -> [Vec<f32>; 2] {
    let left = work(&sound[0]);
    let right = if sound[0] == sound[1] { left.clone() } else { work(&sound[1]) };
    [left, right]
}

fn filtered(channel: &[f32], response: &[f32]) -> Vec<f32> {
    let mut spectrum = SHAPE.spectrum(channel.to_vec());
    for (bin, level) in spectrum.iter_mut().zip(response) {
        *bin *= level;
    }
    SHAPE.signal(spectrum)
}

/// A robot's voice: pulses at one pitch, each with the spectrum and the level the sound has around it.
fn robot(channel: &[f32], first: i64) -> Vec<f32> {
    static WINDOW: LazyLock<Vec<f32>> =
        LazyLock::new(|| (0..ROBOT_FRAME).map(|n| hann(n, ROBOT_FRAME) as f32).collect());
    let half = (ROBOT_FRAME / 2) as i64;
    let crisp = (ROBOT_CRISP_HZ * ROBOT_FRAME as f64 / RATE) as usize;
    let mut out = vec![0f32; channel.len()];
    let mut middle = (first + half).div_euclid(ROBOT_PERIOD) * ROBOT_PERIOD + ROBOT_PERIOD;
    while middle + half <= first + AROUND as i64 {
        let from = (middle - half - first) as usize;
        let part: Vec<f32> = channel[from..from + ROBOT_FRAME].iter().zip(&*WINDOW).map(|(s, w)| s * w).collect();
        let power: f32 = part.iter().map(|s| s * s).sum();
        if power > 1e-12 {
            let mut spectrum = ROBOT.spectrum(part);
            for (bin, value) in spectrum.iter_mut().enumerate().take(crisp) {
                *value = Complex32::new(if bin % 2 == 0 { value.norm() } else { -value.norm() }, 0.0);
            }
            let pulse: Vec<f32> = ROBOT.signal(spectrum).iter().zip(&*WINDOW).map(|(s, w)| s * w).collect();
            let pulsed: f32 = pulse.iter().map(|s| s * s).sum();
            let level = (power / (0.375 * ROBOT_FRAME as f32) * ROBOT_PERIOD as f32 / pulsed.max(1e-20)).sqrt();
            for (out, s) in out[from..].iter_mut().zip(&pulse) {
                *out += s * level;
            }
        }
        middle += ROBOT_PERIOD;
    }
    out
}

/// A room's answer to a click, cut in blocks and as spectra for `ROOM`, for each ear.
struct Answer {
    parts: Vec<[Vec<Complex32>; 2]>,
}

impl Answer {
    fn of(kind: RoomKind) -> Option<&'static Self> {
        static MADE: [OnceLock<Answer>; 4] = [const { OnceLock::new() }; 4];
        let place = match kind {
            RoomKind::None => return None,
            RoomKind::Echo => 0,
            RoomKind::SmallRoom => 1,
            RoomKind::LargeRoom => 2,
            RoomKind::Hall => 3,
        };
        Some(MADE[place].get_or_init(|| Self::cut(&answer(kind))))
    }

    fn cut(ears: &[Vec<f32>; 2]) -> Self {
        let blocks = ears[0].len().div_ceil(GRID);
        let part = |ear: &[f32], block: usize| {
            let mut part = vec![0f32; 2 * GRID];
            let from = &ear[block * GRID..ear.len().min((block + 1) * GRID)];
            part[..from.len()].copy_from_slice(from);
            ROOM.spectrum(part)
        };
        Self { parts: (0..blocks).map(|block| [part(&ears[0], block), part(&ears[1], block)]).collect() }
    }
}

/// How a room sounds: its size in metres, how long it takes to fall by 60 dB, how much its walls give back and how much
/// of it is the ring after the first reflections.
struct Walls {
    size: [f64; 3],
    fall_s: f64,
    returned: f64,
    ring: f64,
    /// The high frequencies the air and the walls leave.
    bright_hz: f64,
}

/// What each ear hears of a click in the room, without the click itself, as loud as the click.
fn answer(kind: RoomKind) -> [Vec<f32>; 2] {
    let length = (Room { kind, strength: 1.0 }.tail_us() as f64 / 1e6 * RATE) as usize;
    let mut ears = match kind {
        RoomKind::None => return [Vec::new(), Vec::new()],
        RoomKind::Echo => return echoes(length),
        RoomKind::SmallRoom => {
            walls(&Walls { size: [3.4, 4.1, 2.5], fall_s: 0.38, returned: 0.72, ring: 0.8, bright_hz: 7_000.0 }, length)
        }
        RoomKind::LargeRoom => walls(
            &Walls { size: [9.0, 13.0, 4.2], fall_s: 0.95, returned: 0.78, ring: 1.2, bright_hz: 6_000.0 },
            length,
        ),
        RoomKind::Hall => walls(
            &Walls { size: [24.0, 38.0, 13.0], fall_s: 2.3, returned: 0.82, ring: 2.0, bright_hz: 5_000.0 },
            length,
        ),
    };
    let power = ears.iter().flatten().map(|s| f64::from(s * s)).sum::<f64>() / 2.0;
    let scale = (1.0 / power.max(1e-12)).sqrt() as f32;
    ears.iter_mut().flatten().for_each(|s| *s *= scale);
    ears
}

/// Repeats of the sound, each quieter and darker than the one before, a little to one side and the other.
fn echoes(length: usize) -> [Vec<f32>; 2] {
    const APART: usize = SAMPLE_RATE as usize * 330 / 1000;
    const KEPT: f32 = 0.45;
    let mut ears = [vec![0f32; length], vec![0f32; length]];
    let mut level = 1.0;
    for (index, at) in (1..).map(|k| k * APART).take_while(|at| at + VOICE_REACH < length).enumerate() {
        let high = 6_500.0 * 0.78f64.powi(index as i32);
        let response = filter(VOICE_REACH, |hz| rise(hz, 120.0, 260.0) * (1.0 - rise(hz, high * 0.7, high * 1.4)));
        let taps = SHAPE.signal(response.into_iter().map(|level| Complex32::new(level, 0.0)).collect());
        let side = if index % 2 == 0 { 0.15 } else { -0.15 };
        for (ear, louder) in ears.iter_mut().zip([1.0 + side, 1.0 - side]) {
            for away in -(VOICE_REACH as i64)..VOICE_REACH as i64 {
                let tap = taps[away.rem_euclid(SHAPE_FFT as i64) as usize];
                ear[(at as i64 + away) as usize] += tap * level * louder;
            }
        }
        level *= KEPT;
    }
    ears
}

/// The first reflections of a box-shaped room, worked out from mirror images of the speaker, and its ring: noise that
/// falls off, sooner at high frequencies, different in each ear so the room is around the listener.
fn walls(room: &Walls, length: usize) -> [Vec<f32>; 2] {
    const SOUND_M_S: f64 = 343.0;
    let [listener, speaker]: [[f64; 3]; 2] = [[0.46, 0.34, 0.55], [0.56, 0.62, 0.6]]
        .map(|share: [f64; 3]| std::array::from_fn(|axis| share[axis] * room.size[axis]));
    let between = |at: &[f64; 3]| at.iter().zip(&listener).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
    let direct = between(&speaker);
    let mut early = [vec![0f32; length], vec![0f32; length]];
    let mut latest = 0f64;
    for image in 0..5i64.pow(3) {
        let order = [image % 5 - 2, image / 5 % 5 - 2, image / 25 - 2];
        let bounces: i64 = order.iter().map(|o| o.abs()).sum();
        if bounces == 0 || bounces > 3 {
            continue;
        }
        let at: [f64; 3] = std::array::from_fn(|axis| {
            let place = if order[axis] % 2 == 0 { speaker[axis] } else { room.size[axis] - speaker[axis] };
            order[axis] as f64 * room.size[axis] + place
        });
        let away = between(&at);
        let level = room.returned.powi(bounces as i32) * direct / away;
        let after = (away - direct) / SOUND_M_S * RATE;
        let aside = (at[0] - listener[0]) / away;
        for (ear, side) in early.iter_mut().zip([-1.0, 1.0]) {
            let place = (after + 14.0 * (1.0 - side * aside)) as usize;
            if place + 1 < length {
                ear[place] += (level * (1.0 + 0.5 * side * aside)) as f32;
            }
        }
        latest = latest.max(after);
    }
    let begins = latest * 0.3;
    let size = length.next_power_of_two();
    let fft = Fft::new(size);
    let hz = |bin: usize| bin as f64 * RATE / size as f64;
    let dull = |hz: f64| rise(hz, 90.0, 220.0) / (1.0 + (hz / room.bright_hz).powi(2));
    const BANDS: [(f64, f64); 7] =
        [(180.0, 1.1), (400.0, 1.05), (900.0, 1.0), (2_000.0, 0.9), (4_000.0, 0.7), (8_000.0, 0.45), (16_000.0, 0.25)];
    let share = |band: usize, hz: f64| {
        let up = if band == 0 { 1.0 } else { rise(hz, BANDS[band - 1].0, BANDS[band].0) };
        let down = if band + 1 == BANDS.len() { 1.0 } else { 1.0 - rise(hz, BANDS[band].0, BANDS[band + 1].0) };
        up * down
    };
    let ending = |n: usize| 1.0 - rise(n as f64 + 1.0, length as f64 * 0.8, length as f64);
    let mut ears = early;
    for (ear, own) in ears.iter_mut().zip([0i64, 1 << 32]) {
        let mut spectrum = fft.spectrum({
            let mut reflections = ear.clone();
            reflections.resize(size, 0.0);
            reflections
        });
        spectrum.iter_mut().enumerate().for_each(|(bin, value)| *value *= dull(hz(bin)) as f32);
        let mut first = fft.signal(spectrum);
        first.truncate(length);
        let white = fft.spectrum((0..size as i64).map(|n| noise(own + n)).collect());
        let mut ring = vec![0f64; length];
        for (band, (_, lasts)) in BANDS.iter().enumerate() {
            let part = white.iter().enumerate().map(|(bin, v)| v * (share(band, hz(bin)) * dull(hz(bin))) as f32);
            let falls = -(1000f64.ln()) / (room.fall_s * lasts * RATE);
            for (n, (out, s)) in ring.iter_mut().zip(fft.signal(part.collect())).enumerate() {
                let grown = ((n as f64 - begins * 0.3) / begins.max(1.0)).clamp(0.0, 1.0);
                *out += f64::from(s) * (falls * n as f64).exp() * grown;
            }
        }
        let power = |of: &mut dyn Iterator<Item = f64>| of.map(|s| s * s).sum::<f64>().max(1e-12);
        let balance =
            (room.ring * power(&mut first.iter().map(|&s| f64::from(s))) / power(&mut ring.iter().copied())).sqrt();
        for (n, out) in ear.iter_mut().enumerate() {
            *out = ((f64::from(first[n]) + ring[n] * balance) * ending(n)) as f32;
        }
    }
    ears
}

/// How loud the room is beside the sound itself.
fn room_level(room: &Room) -> f32 {
    let s = f64::from(room.strength);
    match room.kind {
        RoomKind::None => 0.0,
        RoomKind::Echo => (0.9 * s) as f32,
        RoomKind::SmallRoom => db_to_gain(-18.0 + 20.0 * s),
        RoomKind::LargeRoom => db_to_gain(-20.0 + 22.0 * s),
        RoomKind::Hall => db_to_gain(-20.0 + 20.0 * s),
    }
}

type Block = Arc<Vec<Frame>>;

/// The effects of one stretch of sound on the timeline, with the blocks it made last.
pub(crate) struct Rack {
    effects: Effects,
    calibration: Calibration,
    speaker: Option<Speaker>,
    equalizer: Option<Vec<f32>>,
    answer: Option<&'static Answer>,
    /// The sound before its effects; after the voice, the equalizer and the fades; with the room; and finished.
    plain: HashMap<i64, Block>,
    faded: HashMap<i64, Block>,
    roomy: HashMap<i64, Block>,
    finished: HashMap<i64, Block>,
    /// Spectra of the faded sound of a block and the one before it, both ears together.
    spectra: HashMap<i64, Arc<Vec<Complex32>>>,
}

impl Rack {
    pub(crate) fn new(effects: Effects, calibration: Calibration) -> Self {
        let equalizer = &effects.equalizer;
        Self {
            speaker: Speaker::new(effects.voice.kind, effects.voice.strength),
            equalizer: (!equalizer.is_flat()).then(|| filter(EQUALIZER_REACH, |hz| equalizer_curve(equalizer, hz))),
            answer: Answer::of(effects.room.kind),
            effects,
            calibration,
            plain: HashMap::new(),
            faded: HashMap::new(),
            roomy: HashMap::new(),
            finished: HashMap::new(),
            spectra: HashMap::new(),
        }
    }

    /// Block `n` of the finished sound, frames `n * GRID` of the timeline on. `plain` gives the sound before its effects
    /// from a frame of the timeline on, silence where there is none, and `fade` its level at a frame.
    pub(crate) fn block(
        &mut self,
        n: i64,
        plain: &mut impl FnMut(i64, &mut [Frame]),
        fade: &impl Fn(i64) -> f32,
    ) -> Block {
        if let Some(block) = self.finished.get(&n) {
            return block.clone();
        }
        let around = [n - 1, n, n + 1].map(|n| self.roomy(n, plain, fade));
        let block = Arc::new(limited(&around));
        let reach = self.answer.map_or(0, |a| a.parts.len()) as i64 + 4;
        for blocks in [&mut self.plain, &mut self.faded, &mut self.roomy, &mut self.finished] {
            blocks.retain(|k, _| (k - n).abs() <= reach);
        }
        self.spectra.retain(|k, _| (k - n).abs() <= reach);
        self.finished.insert(n, block.clone());
        block
    }

    fn roomy(&mut self, n: i64, plain: &mut impl FnMut(i64, &mut [Frame]), fade: &impl Fn(i64) -> f32) -> Block {
        if let Some(block) = self.roomy.get(&n) {
            return block.clone();
        }
        let gain = self.calibration.gain;
        let mut out: Vec<Frame> = self.faded(n, plain, fade).iter().map(|frame| frame.map(|s| s * gain)).collect();
        if let Some(answer) = self.answer {
            let level = room_level(&self.effects.room) * gain;
            let mut ears = [ROOM.forward.make_output_vec(), ROOM.forward.make_output_vec()];
            for (back, part) in (0..).zip(&answer.parts) {
                let heard = self.spectrum(n - back, plain, fade);
                for (ear, part) in ears.iter_mut().zip(part) {
                    for ((sum, a), b) in ear.iter_mut().zip(&*heard).zip(part) {
                        *sum += a * b;
                    }
                }
            }
            for (c, ear) in ears.into_iter().enumerate() {
                for (frame, s) in out.iter_mut().zip(&ROOM.signal(ear)[GRID..]) {
                    frame[c] += s * level;
                }
            }
        }
        let block = Arc::new(out);
        self.roomy.insert(n, block.clone());
        block
    }

    fn spectrum(
        &mut self,
        n: i64,
        plain: &mut impl FnMut(i64, &mut [Frame]),
        fade: &impl Fn(i64) -> f32,
    ) -> Arc<Vec<Complex32>> {
        if let Some(spectrum) = self.spectra.get(&n) {
            return spectrum.clone();
        }
        let two = [self.faded(n - 1, plain, fade), self.faded(n, plain, fade)];
        let spectrum =
            Arc::new(ROOM.spectrum(two.iter().flat_map(|b| b.iter().map(|f| (f[0] + f[1]) / 2.0)).collect()));
        self.spectra.insert(n, spectrum.clone());
        spectrum
    }

    fn faded(&mut self, n: i64, plain: &mut impl FnMut(i64, &mut [Frame]), fade: &impl Fn(i64) -> f32) -> Block {
        if let Some(block) = self.faded.get(&n) {
            return block.clone();
        }
        let first = n * GRID as i64;
        let fades: Vec<f32> = (first..first + GRID as i64).map(fade).collect();
        let block = if fades.iter().all(|&f| f == 0.0) {
            Arc::new(vec![[0.0; 2]; GRID])
        } else {
            let mut shaped = self.shaped(n, plain);
            for (frame, fade) in shaped.iter_mut().zip(fades) {
                *frame = frame.map(|s| s * fade);
            }
            Arc::new(shaped)
        };
        self.faded.insert(n, block.clone());
        block
    }

    /// Block `n` through the voice changer and the equalizer.
    fn shaped(&mut self, n: i64, plain: &mut impl FnMut(i64, &mut [Frame])) -> Vec<Frame> {
        let is_robot = self.effects.voice.kind == VoiceEffectKind::Robot;
        let mut get = |n: i64| {
            let make = || {
                let mut block = vec![[0.0; 2]; GRID];
                plain(n * GRID as i64, &mut block);
                Arc::new(block)
            };
            self.plain.entry(n).or_insert_with(make).clone()
        };
        if !is_robot && self.speaker.is_none() && self.equalizer.is_none() {
            return get(n).to_vec();
        }
        let first = (n - 1) * GRID as i64;
        let around = [get(n - 1), get(n), get(n + 1)];
        let mut sound: [Vec<f32>; 2] = std::array::from_fn(|c| {
            let mut channel: Vec<f32> = around.iter().flat_map(|b| b.iter().map(move |f| f[c])).collect();
            channel.resize(SHAPE_FFT, 0.0);
            channel
        });
        let voiced = match &self.speaker {
            Some(speaker) => Some(speaker.play(&sound, first, self.calibration.reference)),
            None => is_robot.then(|| both(&sound, |channel| robot(channel, first))),
        };
        if let Some(voiced) = voiced {
            let share = (self.effects.voice.strength / FULL_FROM).min(1.0);
            for (channel, voiced) in sound.iter_mut().zip(voiced) {
                for (s, v) in channel.iter_mut().zip(voiced) {
                    *s += (v - *s) * share;
                }
            }
        }
        if let Some(response) = &self.equalizer {
            sound = both(&sound, |channel| filtered(channel, response));
        }
        (GRID..2 * GRID).map(|i| [sound[0][i], sound[1][i]]).collect()
    }
}

/// The middle one of three blocks with its peaks held under the ceiling. The gain is an average of the lowest gain any
/// frame near needs, so it is down before a peak comes and never above what the peak needs.
fn limited(around: &[Block; 3]) -> Vec<Frame> {
    let ceiling = db_to_gain(CEILING_DB);
    let frame = |i: usize| around[i / GRID][i % GRID];
    let (from, to) = (GRID - 2 * HOLD, 2 * GRID + 2 * HOLD);
    let needed: Vec<f32> = (from..to)
        .map(|i| {
            let peak = frame(i).iter().fold(0f32, |m, s| m.max(s.abs()));
            if peak > ceiling { ceiling / peak } else { 1.0 }
        })
        .collect();
    if needed.iter().all(|&g| g == 1.0) {
        return around[1].to_vec();
    }
    static WEIGHTS: LazyLock<Vec<f32>> = LazyLock::new(|| {
        let window: Vec<f64> = (0..=2 * HOLD).map(|n| hann(n + 1, 2 * HOLD + 2)).collect();
        let sum: f64 = window.iter().sum();
        window.iter().map(|w| (w / sum) as f32).collect()
    });
    let lowest: Vec<f32> = lowest_within(&needed, 2 * HOLD + 1);
    (0..GRID)
        .map(|i| {
            let near = &lowest[i..i + 2 * HOLD + 1];
            let gain = match near.iter().all(|&g| g == 1.0) {
                true => 1.0,
                false => near.iter().zip(&*WEIGHTS).map(|(g, w)| g * w).sum::<f32>(),
            };
            frame(GRID + i).map(|s| (s * gain).clamp(-ceiling, ceiling))
        })
        .collect()
}

/// The lowest of every `width` values in a row.
fn lowest_within(values: &[f32], width: usize) -> Vec<f32> {
    let mut waiting: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut out = Vec::with_capacity(values.len() + 1 - width);
    for (i, value) in values.iter().enumerate() {
        while waiting.back().is_some_and(|&j| values[j] >= *value) {
            waiting.pop_back();
        }
        waiting.push_back(i);
        if waiting[0] + width <= i {
            waiting.pop_front();
        }
        if i + 1 >= width {
            out.push(values[waiting[0]]);
        }
    }
    out
}

/// Reads a sound `rate` times as fast, between its frames too, without the frequencies that would not fit.
pub(crate) struct Resample {
    rate: f64,
    reach: i64,
    taps: Vec<f32>,
}

impl Resample {
    const STEPS: usize = 256;

    pub(crate) fn new(rate: f64) -> Self {
        let cutoff = (1.0 / rate).min(1.0) * 0.95;
        let reach = (12.0 / cutoff).ceil() as i64;
        let width = 2 * reach as usize;
        let tap = |step: usize, k: usize| {
            let x = k as f64 - (reach - 1) as f64 - step as f64 / Self::STEPS as f64;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x * cutoff).sin() / (PI * x * cutoff) };
            let window = if x.abs() < reach as f64 { 0.5 + 0.5 * (PI * x / reach as f64).cos() } else { 0.0 };
            (sinc * window * cutoff) as f32
        };
        let taps =
            (0..=Self::STEPS).flat_map(|step| (0..width).map(move |k| (step, k))).map(|(s, k)| tap(s, k)).collect();
        Self { rate, reach, taps }
    }

    /// The frames of the sound that frames `from..to` of the result need.
    pub(crate) fn needs(&self, from: i64, to: i64) -> (i64, i64) {
        let at = |i: i64| (i as f64 * self.rate).floor() as i64;
        (at(from) - self.reach, at(to) + self.reach + 2)
    }

    /// Frame `i` of the result, from `sound`, which starts at its frame `first`.
    pub(crate) fn frame(&self, sound: &[Frame], first: i64, i: i64) -> Frame {
        let at = i as f64 * self.rate;
        let whole = at.floor();
        let step = (at - whole) * Self::STEPS as f64;
        let (row, t) = (step as usize, step.fract() as f32);
        let width = 2 * self.reach as usize;
        let near = &sound[(whole as i64 - self.reach + 1 - first) as usize..][..width];
        let (a, b) = (&self.taps[row * width..][..width], &self.taps[(row + 1) * width..][..width]);
        let mut out = [0f32; 2];
        for ((frame, a), b) in near.iter().zip(a).zip(b) {
            let tap = a + (b - a) * t;
            out[0] += frame[0] * tap;
            out[1] += frame[1] * tap;
        }
        out
    }
}

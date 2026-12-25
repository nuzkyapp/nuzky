//! What a recorded voice needs: how far the room's noise lies under it, mains hum and whine, how long the room
//! rings, how much the speaker drifts, clipping and a microphone on one side. Measured from the sound alone, so an
//! agent that cannot hear it reads what is wrong, and a clean recording is left as it is.
use nuzky_engine::dereverb::{decays, middle_decay};
use nuzky_engine::level::{Block, blocks_of, integrated_lufs};
use nuzky_engine::loudness::lufs;
use nuzky_engine::model::{CHANNELS, SAMPLE_RATE};

use crate::spectrum::{Spectrum, spectrum};

/// 10 ms, the step of the measured blocks and of RNNoise's judgement of speech.
const STEP: usize = SAMPLE_RATE as usize / 100;
/// A longer recording is judged by this many stretches of this length spread over it.
const STRETCHES: usize = 6;
const STRETCH: usize = 30 * SAMPLE_RATE as usize;
const SPEECH: f32 = 0.85;
/// A steady noise is a floor: the quietest fiftieth and twentieth of a recording lie this close together. Music under a
/// voice, a street and the short pauses of a clean recording go on getting quieter.
const FLOOR_LU: f64 = 1.2;
/// With fewer phrase ends to hear the room die away after, its reverberation is not known.
const PHRASE_ENDS: usize = 5;
/// The speaker's loudness is compared between windows of 3 s with a second of speech or more.
const PASSAGE: usize = 300;
const SPOKEN: usize = 100;
/// Samples in a row at the ceiling that a voice never makes by itself.
const FLAT: usize = 4;

#[derive(Clone, Debug)]
pub struct VoiceCheck {
    /// Loudness of the speech, LUFS.
    pub speech_lufs: f64,
    /// How far the steady noise of the room and the microphone lies under the speech, in LU; None when there is none.
    pub noise_under_lu: Option<f64>,
    /// The room's reverberation time in seconds, up to about 0.4 on close speech; None when too few phrases end in it.
    pub reverb_s: Option<f64>,
    /// How far apart the speaker's quiet and loud passages are, in LU.
    pub drift_lu: f64,
    /// Moments a minute where the recording hit its ceiling and was cut flat.
    pub clipped_per_min: f64,
    pub spectrum: Option<Spectrum>,
}

/// The parts of a recording of `frames` frames to listen to.
fn stretches(frames: usize) -> Vec<std::ops::Range<usize>> {
    if frames <= STRETCHES * STRETCH {
        return std::iter::once(0..frames).collect();
    }
    let room = frames - STRETCH;
    (0..STRETCHES).map(|i| i * room / (STRETCHES - 1)).map(|from| from..from + STRETCH).collect()
}

/// Listens to interleaved stereo `samples` at 48 kHz; None when nobody speaks for a second or more.
pub fn voice_check(samples: &[f32]) -> Option<VoiceCheck> {
    let (mut speech, mut every) = (Vec::new(), Vec::new());
    let (mut passages, mut reverb, mut flat) = (Vec::new(), Vec::new(), 0);
    let mut listened = 0;
    for part in stretches(samples.len() / CHANNELS) {
        let part = &samples[part.start * CHANNELS..part.end * CHANNELS];
        let likely = nuzky_engine::voice::speech_likelihood(part);
        let blocks = &blocks_of(part)[..likely.len()];
        listened += likely.len();
        speech.extend(likely.iter().zip(blocks).filter(|(p, _)| **p >= SPEECH).map(|(_, block)| *block));
        every.extend(blocks.iter().map(|block| block[0]));
        for (likely, blocks) in likely.chunks(PASSAGE).zip(blocks.chunks(PASSAGE)) {
            let spoken: Vec<f64> =
                likely.iter().zip(blocks).filter(|(p, _)| **p >= SPEECH).map(|(_, block)| block[0] as f64).collect();
            if spoken.len() >= SPOKEN {
                passages.push(lufs(spoken.iter().sum::<f64>() / spoken.len() as f64));
            }
        }
        reverb.extend(decays(part));
        flat += flats(part);
    }
    if speech.len() < 100 {
        return None;
    }
    let speech_lufs = loudness(&speech)?;
    every.sort_by(f32::total_cmp);
    let under = |share: f64| speech_lufs - lufs(every[((every.len() - 1) as f64 * share) as usize] as f64);
    let noise = Some(under(0.05)).filter(|noise| noise.is_finite() && under(0.02) - noise <= FLOOR_LU);
    let drift = if passages.len() >= 3 { spread(passages) } else { 0.0 };
    Some(VoiceCheck {
        speech_lufs,
        noise_under_lu: noise,
        reverb_s: Some(reverb).filter(|ends| ends.len() >= PHRASE_ENDS).and_then(middle_decay),
        drift_lu: drift,
        clipped_per_min: flat as f64 * 6_000.0 / listened.max(1) as f64,
        spectrum: spectrum(samples, CHANNELS),
    })
}

fn loudness(speech: &[Block]) -> Option<f64> {
    integrated_lufs(speech)
        .or_else(|| Some(lufs(speech.iter().map(|b| b[0] as f64).sum::<f64>() / speech.len() as f64)))
        .filter(|lufs| lufs.is_finite())
}

fn spread(mut lufs: Vec<f64>) -> f64 {
    lufs.sort_by(f64::total_cmp);
    let at = |share: f64| lufs[((lufs.len() - 1) as f64 * share).round() as usize];
    at(0.9) - at(0.1)
}

/// How many times the sound stays flat at its ceiling, counted once per 10 ms.
fn flats(samples: &[f32]) -> usize {
    let ceiling = samples.iter().fold(0f32, |most, s| most.max(s.abs())) * 0.998;
    if ceiling < 0.5 {
        return 0;
    }
    let clipped = |block: &[f32]| {
        (0..CHANNELS).any(|channel| {
            let mut run = 0;
            block.iter().skip(channel).step_by(CHANNELS).any(|s| {
                run = if s.abs() >= ceiling { run + 1 } else { 0 };
                run >= FLAT
            })
        })
    };
    samples.chunks(STEP * CHANNELS).filter(|block| clipped(block)).count()
}

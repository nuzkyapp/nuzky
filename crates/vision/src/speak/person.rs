//! A person's own voice by Ming 3.0. From a recording Nuzky keeps two things and never the recording: the 192 numbers the
//! model knows the voice by, and a few seconds the model itself said in that voice, which what it reads goes on from.
//! Said from the recording, one voice of four was lost altogether; said from the best of several such clips, none was
//! (docs/research/2026-12-24-voices-in-the-app.md).

use std::ops::Range;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};

use super::natural::{self, Sound, Speaker};
use super::voices::{MING, Person};
use crate::nets::check_cancel;

pub(super) const FAMILY: &str = "ming3_tts";
pub(super) const TASK: &str = "clon";
/// What the kept clip says, and its rate.
const CLIP_RATE: u32 = 44_100;
const CLIP_TEXT: &str = "This is how I sound when I talk about something I like. It's nothing special, just my everyday voice, a little slower than usual.";
/// How many clips it says to choose from.
const CLIPS: u32 = 5;
/// The sentence each clip is tried with.
const TRIED: &str = "It was a quiet morning, and nobody in the house was awake yet.";
/// Shorter than this a clip was not said, in seconds.
const SAID: f32 = 3.0;
/// What is less alike the person than this is not their voice: of the voices of two people, 99 of 100 are less alike.
const LEAST: f32 = 0.55;
/// What it reads that is less alike than this lost the voice, and is said again. Short sentences of the right voice were
/// 0.42 to 0.64 alike, and saying one again changed little.
const LOST: f32 = 0.35;

/// What speaks in the voice, with the clip in memory.
pub(super) struct Kept {
    numbers: Vec<f32>,
    written: String,
    clip: Sound,
}

impl Kept {
    pub fn open(person: &Person) -> Result<Self> {
        let bytes = std::fs::read(&person.clip).with_context(|| format!("Reading {}", person.clip.display()))?;
        let samples = bytes.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
        Ok(Self::of(&person.numbers, Sound { samples, rate: CLIP_RATE }))
    }

    fn of(numbers: &[f32], clip: Sound) -> Self {
        let written = numbers.iter().map(f32::to_string).collect::<Vec<_>>().join(",");
        Self { numbers: numbers.to_vec(), written, clip }
    }

    /// Says `text` once, with how alike the person it sounds.
    fn heard(
        &self,
        speaker: &mut Speaker,
        text: &str,
        language: &str,
        seed: &str,
        cancel: &AtomicBool,
    ) -> Result<(Sound, f32)> {
        let options = [
            ("reference_text", CLIP_TEXT),
            ("speaker_numbers", &self.written),
            ("return_speaker", "speech"),
            ("seed", seed),
        ];
        let said = speaker.say(text, language, &options, Some(&self.clip), cancel)?;
        let alike = alike(&self.numbers, &numbers(&said.text)?);
        Ok((said.sound, alike))
    }

    /// The same, and whether it no longer sounds like them.
    pub fn say(
        &self,
        speaker: &mut Speaker,
        text: &str,
        language: &str,
        seed: &str,
        cancel: &AtomicBool,
    ) -> Result<(Sound, bool)> {
        let (sound, alike) = self.heard(speaker, text, language, seed, cancel)?;
        Ok((sound, alike < LOST))
    }
}

/// A person reading the text of their consent and more, mono at `rate`.
pub struct Recording<'a> {
    pub sound: &'a [f32],
    pub rate: u32,
    /// Where they agree.
    pub agrees: Range<usize>,
    /// Where they read `text`.
    pub reads: Range<usize>,
    pub text: &'a str,
    /// How alike the two must sound to be one person.
    pub same: f32,
}

/// What is kept of it, a `Person` once the clip is in a file.
pub struct Made {
    pub numbers: Vec<f32>,
    pub clip: Vec<f32>,
}

/// Makes the voice of whoever is heard in `recording`; `models` is the folder with `MING`.
pub fn make(recording: &Recording, models: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<Made> {
    natural::own_or_again(|| made(recording, models, cancel, progress))
}

fn made(recording: &Recording, models: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<Made> {
    let part = |range: &Range<usize>| Sound { samples: recording.sound[range.clone()].to_vec(), rate: recording.rate };
    let read = part(&recording.reads);
    let mut speaker = Speaker::start(FAMILY, &MING.path(models), TASK, cancel)?;
    let mut whose = |sound: &Sound| {
        // It answers the numbers only with something said.
        let options = [("return_speaker", "reference"), ("max_tokens", "2"), ("seed", "1")];
        numbers(&speaker.say("Hi.", "en", &options, Some(sound), cancel)?.text)
    };
    let (first, person) = (whose(&part(&recording.agrees))?, whose(&read)?);
    ensure!(
        alike(&first, &person) >= recording.same,
        "OTHER_PERSON: The first sentence and the rest do not sound like the same person. One person has to read all of it, without other voices around."
    );
    let mut best: Option<(f32, Kept)> = None;
    for seed in 1..=CLIPS {
        check_cancel(cancel)?;
        let options = [("reference_text", recording.text), ("seed", &seed.to_string())];
        let said = speaker.say(CLIP_TEXT, "en", &options, Some(&read), cancel)?.sound;
        if said.samples.len() as f32 >= SAID * said.rate as f32 {
            ensure!(said.rate == CLIP_RATE, "The voice speaks at {} samples a second", said.rate);
            let kept = Kept::of(&person, said);
            let alike = kept.heard(&mut speaker, TRIED, "en", "7", cancel)?.1;
            if best.as_ref().is_none_or(|(most, _)| alike > *most) {
                best = Some((alike, kept));
            }
        }
        progress(seed as f32 / CLIPS as f32);
    }
    let (_, best) = best.filter(|(alike, _)| *alike >= LEAST).context(
        "NOT_ALIKE: The computer voice did not come out like you. Read the text again, close to the microphone and in a quiet room.",
    )?;
    Ok(Made { numbers: person, clip: best.clip.samples })
}

fn numbers(text: &str) -> Result<Vec<f32>> {
    let numbers: Vec<f32> = text.split(',').filter_map(|number| number.parse().ok()).collect();
    ensure!(numbers.len() == 192, "The voice was not heard");
    Ok(numbers)
}

/// How alike two voices are, 1 at the most.
fn alike(a: &[f32], b: &[f32]) -> f32 {
    let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    product(a, b) / (product(a, a) * product(b, b)).sqrt()
}

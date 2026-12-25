//! A person's own voice for reading English text aloud, made at the microphone of the app and nowhere else: they read a
//! text that starts with a sentence in which they agree, Nuzky checks that they said it, and Ming 3.0 makes a computer
//! voice of the sound (`nuzky_vision::speak::make_person`). The rest of the text is drawn anew, so an older recording of a
//! reading seldom fits. The sound is never written to a file; once the voice is there, it is gone.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use anyhow::ensure;
use nuzky_analysis::models_dir;
use nuzky_engine::edit::new_id;
use nuzky_engine::model::OWN_VOICE;
use nuzky_engine::speech::Word;
use nuzky_mcp::read_aloud::Reading;
use nuzky_mcp::transcript::{self, VAD_INTEGRITY, missing_model_bytes, model_path};
use nuzky_mcp::{own_voices, read_aloud, speech_models, vision_models};
use nuzky_vision::models::Model;
use nuzky_vision::speak::{self, MING, Recording, Voice};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::jobs::{Report, check_cancelled};
use crate::voiceover::Sample;

/// What recognises speech takes sound of this rate.
const RATE: u32 = 16_000;
/// The job that downloads what making a voice needs, beside those that download a voice.
pub const DOWNLOAD_JOB: &str = "voice-model:own";
/// How alike the sentence that agrees and the rest must sound (docs/research/2026-12-24-voices-in-the-app.md).
const SAME_PERSON: f32 = 0.6;

/// The only language Ming 3.0 speaks well that Nuzky reads.
const LANGUAGE: &str = "en";
const AGREES: &str = "I agree that this app makes a computer voice from my recording, and this is my own voice.";
/// The words of it that nothing else makes up for, and the letters that say the opposite.
const MUST: [&str; 2] = ["iagree", "myown"];
const NEVER: [&str; 7] = ["notagree", "ntagree", "disagree", "neveragree", "refus", "notmy", "ntmy"];
const READS: [&str; 8] = [
    "Early this morning I walked along the river, before the city was awake.",
    "A baker carried warm bread across the street, and somewhere above me a window opened.",
    "What would you do with a quiet hour like that, and who would you call first?",
    "The train was late again, so we shared an orange and talked about the summer.",
    "My neighbour grows tomatoes on the roof, and every August she brings us a whole basket.",
    "Have you ever tried to fold a paper boat while somebody was telling you a joke?",
    "On Friday we painted the kitchen yellow, and by Sunday everybody had got used to it.",
    "The old camera still works, although its strap is held together by a piece of string.",
];
/// How many sentences follow the one that agrees.
const READ: usize = 3;

/// The text a person reads to make their voice.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnVoiceText {
    /// The sentence in which they agree, which comes first.
    pub agrees: &'static str,
    pub reads: String,
}

/// What making a voice and reading with it needs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnVoiceSetup {
    pub size_mb: u32,
    pub download_mb: u32,
    /// What of its model alone is here, which Settings removes.
    pub model_mb: u32,
    /// The memory it takes while it reads.
    pub memory_mb: u32,
    /// Why it cannot be made on this computer.
    pub not_here: Option<String>,
}

/// The text shown to the person now; only a recording of it becomes a voice.
#[derive(Default)]
pub struct OwnVoices(Mutex<Option<OwnVoiceText>>);

impl OwnVoices {
    /// Another text to read.
    pub fn text(&self) -> OwnVoiceText {
        let mut order: Vec<(String, &str)> = READS.iter().map(|sentence| (new_id(), *sentence)).collect();
        order.sort_unstable();
        let reads: Vec<&str> = order.iter().take(READ).map(|(_, sentence)| *sentence).collect();
        let text = OwnVoiceText { agrees: AGREES, reads: reads.join(" ") };
        *self.0.lock().unwrap() = Some(text.clone());
        text
    }

    pub fn shown(&self) -> Result<OwnVoiceText, String> {
        self.0
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "TEXT_MISSING: Open your voice again to get a text to read.".into())
    }
}

/// The files a voice speaks with: its model, and what hears whether it said every word and when.
fn speaks() -> Vec<Model> {
    let timing = nuzky_analysis::align_model(LANGUAGE).map(|model| Model {
        file: model.file,
        label: "word timing model",
        url: model.url,
        size: model.size,
        sha256: model.sha256,
    });
    [MING].into_iter().chain(timing).collect()
}

/// The size of them and of what recognises the text that is read, and what of it is still to come, in bytes.
fn sizes() -> [u64; 2] {
    let (dir, hears) = (models_dir(), speech_models::trusted(LANGUAGE));
    let recognises = transcript::MODELS.iter().find(|(id, ..)| *id == hears).map_or(0, |(.., file)| file.size);
    let mut files: Vec<_> = speaks().iter().map(|model| (model.path(&dir), model.size)).collect();
    files.push((model_path(hears), recognises));
    files.push((dir.join(nuzky_analysis::VAD_MODEL), VAD_INTEGRITY.size));
    [files.iter().map(|(_, size)| size).sum(), files.iter().map(|(path, size)| missing_model_bytes(path, *size)).sum()]
}

pub fn setup() -> OwnVoiceSetup {
    let [size, left] = sizes().map(|bytes| bytes.div_ceil(1_000_000) as u32);
    let here = MING.size - missing_model_bytes(&MING.path(&models_dir()), MING.size);
    OwnVoiceSetup {
        size_mb: size,
        download_mb: left,
        model_mb: here.div_ceil(1_000_000) as u32,
        memory_mb: speak::OWN_MEMORY_MB,
        not_here: speak::unavailable(true),
    }
}

/// Downloads what a voice speaks with and, when none good in English is here, the model that recognises speech, going on
/// where it stopped.
pub fn download(cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    nuzky_vision::runtime::require()?;
    if let Some(why) = speak::unavailable(true) {
        anyhow::bail!("VOICE_NOT_HERE: {why}");
    }
    let [size, left] = sizes();
    nuzky_mcp::model_download::check_room(left)?;
    let models = speaks();
    let part = models.iter().map(|model| model.size).sum::<u64>() as f32 / size as f32;
    let phase = "Downloading what your voice needs";
    vision_models::download_models(&models, false, phase, cancel, |value, phase| report(value * part, Some(phase)))
        .map_err(|error| transcript::download_failed(error, "voice"))?;
    transcript::download_speech(speech_models::trusted(LANGUAGE), cancel, |value, phase| {
        report(part + value * (1.0 - part), Some(phase));
    })?;
    Ok(())
}

/// Makes the voice of whoever said `text` in `sample` and answers it.
pub fn make(
    sample: Sample,
    text: &OwnVoiceText,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Voice> {
    nuzky_vision::runtime::require()?;
    let report = std::cell::RefCell::new(report);
    let show = |part: f32, phase: &'static str| report.borrow_mut()(part, Some(phase));
    const CHECKING: &str = "Checking what you said";
    const OTHER_VOICE: &str = "Waiting for another natural voice to finish";
    show(0.0, CHECKING);
    let sound = speak::resampled(&sample.sound, sample.rate, RATE);
    ensure!(
        sound.len() > 3 * RATE as usize && sound.iter().any(|value| value.abs() > 0.01),
        "NOTHING_HEARD: Nuzky did not hear you read. Check the microphone and read the text again."
    );
    let words = transcript::words_said(speech_models::trusted(LANGUAGE), &sound, LANGUAGE, cancel, |waiting| {
        show(0.0, if waiting { "Waiting for another transcription" } else { CHECKING });
    })?;
    drop(sound);
    let (start, agreed) = said(text, &words)?;
    check_cancelled(cancel)?;
    show(0.2, "Making your voice");
    let at = |us: i64| ((us.max(0) as u64 * u64::from(sample.rate) / 1_000_000) as usize).min(sample.sound.len());
    let (from, to) = (at(start), at(words.last().map_or(0, |word| word.end_us) + 200_000));
    let middle = at(agreed).clamp(from, to);
    let recording = Recording {
        sound: &sample.sound,
        rate: sample.rate,
        agrees: from..middle,
        reads: middle..to,
        text: &text.reads,
        same: SAME_PERSON,
    };
    let made = own_voices::one_speaks(
        cancel,
        || show(0.2, OTHER_VOICE),
        || {
            speak::make_person(&recording, &models_dir(), cancel, &mut |part| {
                show(0.2 + 0.6 * part, "Making your voice")
            })
        },
    )?;
    drop(sample);
    check_cancelled(cancel)?;
    const TRYING: &str = "Trying it out";
    show(0.8, TRYING);
    // Its sample is there at once, and a voice that cannot speak does not stay.
    let id = format!("{OWN_VOICE}{}", new_id());
    let tried = own_voices::keep(id.clone(), name(), made).and_then(|voice| {
        read_aloud::make(voice.sample_text(), &voice, cache, cancel, &mut |now| match now {
            Reading::Waiting => show(0.8, OTHER_VOICE),
            Reading::At(part) => show(0.8 + 0.2 * part, TRYING),
        })?;
        check_cancelled(cancel)?;
        Ok(voice)
    });
    tried.inspect_err(|_| {
        own_voices::remove(&id, cache).ok();
    })
}

/// My voice, then My voice 2 and on.
fn name() -> String {
    let taken: Vec<String> = own_voices::all().into_iter().map(|voice| voice.name.into_owned()).collect();
    let names = std::iter::once("My voice".to_owned()).chain((2..).map(|n| format!("My voice {n}")));
    names.into_iter().find(|name| !taken.contains(name)).unwrap_or_default()
}

/// How much of the letters may be heard otherwise: of the sentence that agrees, and of the rest. Of 192 readings heard by
/// the three models that recognise speech at most 0.21 were otherwise, and of texts without that sentence 0.66 at the least.
const MISHEARD: [f32; 2] = [0.25, 0.35];
/// The same of each word the sentence must have: 0.22 at the most in those readings, and "his own" for
/// "my own" is 0.4.
const MISHEARD_WORD: f32 = 0.34;

/// Checks that the words heard are the text, the sentence that agrees above all, and answers where that starts and ends.
/// It compares letters, as a recogniser parts words otherwise than they are written.
fn said(text: &OwnVoiceText, heard: &[Word]) -> anyhow::Result<(i64, i64)> {
    let letters: Vec<(char, &Word)> = heard.iter().flat_map(|word| plain(&word.text).map(move |c| (c, word))).collect();
    let spoken: Vec<char> = letters.iter().map(|(letter, _)| *letter).collect();
    ensure!(
        !spoken.is_empty(),
        "NOTHING_HEARD: Nuzky did not hear you read. Check the microphone and read the text again."
    );
    let agrees = nearest(&plain(text.agrees).collect::<Vec<_>>(), &spoken);
    // "Not" may come right before what is nearest to the sentence.
    let sentence = &spoken[agrees.from.saturating_sub(8)..agrees.to];
    let has = |word: &str| nearest(&word.chars().collect::<Vec<_>>(), sentence).otherwise <= MISHEARD_WORD;
    let letters_said: String = sentence.iter().collect();
    ensure!(
        agrees.otherwise <= MISHEARD[0]
            && MUST.iter().all(|word| has(word))
            && !NEVER.iter().any(|never| letters_said.contains(never)),
        "NOT_AGREED: Nuzky did not hear the first sentence, in which you agree. Read the whole text again as it is written."
    );
    let (reads, rest) = (plain(&text.reads).collect::<Vec<_>>(), &spoken[agrees.to..]);
    ensure!(
        nearest(&reads, rest).otherwise <= MISHEARD[1] && rest.len() * 10 <= reads.len() * 17,
        "OTHER_TEXT: What Nuzky heard is not the text on the screen. Read all of it again as it is written."
    );
    Ok((letters[agrees.from].1.start_us, letters[agrees.to - 1].1.end_us))
}

/// Letters and digits alone, without case and accents.
fn plain(text: &str) -> impl Iterator<Item = char> + '_ {
    text.nfd().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase)
}

/// The part of a text nearest to another, and the share of letters that are other, missing or more in it.
struct Nearest {
    from: usize,
    to: usize,
    otherwise: f32,
}

fn nearest(wanted: &[char], text: &[char]) -> Nearest {
    // How many letters differ up to each place of the text, and where the part that ends there starts.
    let mut ends: Vec<(usize, usize)> = (0..=text.len()).map(|at| (0, at)).collect();
    for (i, letter) in wanted.iter().enumerate() {
        let mut before = std::mem::replace(&mut ends[0], (i + 1, 0));
        for (at, other) in text.iter().enumerate() {
            let changed = (before.0 + usize::from(letter != other), before.1);
            let missing = (ends[at + 1].0 + 1, ends[at + 1].1);
            let more = (ends[at].0 + 1, ends[at].1);
            before = std::mem::replace(&mut ends[at + 1], changed.min(missing).min(more));
        }
    }
    let (to, (differ, from)) = ends.into_iter().enumerate().min_by_key(|(_, end)| end.0).unwrap_or_default();
    Nearest { from, to, otherwise: differ as f32 / wanted.len().max(1) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever did not agree in the recording itself must never get a voice made of it.
    #[test]
    fn only_a_recording_of_the_whole_text_with_its_consent_becomes_a_voice() {
        // The sentences are drawn, so many draws are tried.
        for text in (0..20).map(|_| OwnVoices::default().text()) {
            let hears = |spoken: &str| {
                let words = spoken.split(' ').enumerate().map(|(i, word)| Word {
                    start_us: i as i64 * 400_000,
                    end_us: i as i64 * 400_000 + 300_000,
                    text: word.into(),
                    probability: 1.0,
                });
                said(&text, &words.collect::<Vec<_>>())
            };
            let whole = format!("{} {}", text.agrees, text.reads);
            assert_eq!(hears(&whole).unwrap().0, 0);
            assert_eq!(hears(&format!("Ehm {}", whole.to_lowercase().replace(',', ""))).unwrap().0, 400_000);
            assert!(hears(&whole.replace("this app", "the sap")).is_ok(), "misheard");
            let twice = format!("{whole} {}", text.reads.split_inclusive(['.', '?']).next().unwrap_or_default());
            assert!(hears(twice.trim()).is_ok(), "a sentence read again after a slip: {twice}");
            for other in [
                &whole.replace("I agree", "I do not agree"),
                &whole.replace("I agree that this", "This"),
                &whole.replace("my own voice.", "his own voice."),
                text.agrees,
                &text.reads,
                &format!("{} {}", text.agrees, text.agrees),
            ] {
                assert!(hears(other).is_err(), "{other}");
            }
        }
    }
}

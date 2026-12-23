//! A person's own voice for reading text aloud, made at the microphone of the app and nowhere else: they read a text
//! that starts with a sentence in which they agree, Nuzky checks that they said it, and ZONOS3 Mini turns the sound into
//! the numbers it speaks with. The rest of the text is drawn anew, so an older recording of a reading seldom fits.
//! The sound is never written to a file; once the numbers are there, it is gone.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use anyhow::ensure;
use nuzky_analysis::models_dir;
use nuzky_engine::edit::new_id;
use nuzky_engine::model::OWN_VOICE;
use nuzky_engine::speech::Word;
use nuzky_mcp::transcript::{self, VAD_INTEGRITY, missing_model_bytes, model_path};
use nuzky_mcp::{own_voices, read_aloud, speech_models, vision_models};
use nuzky_vision::models::Model;
use nuzky_vision::speak::{self, Engine, Numbers, Voice, ZONOS_PERSON};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::jobs::{Report, check_cancelled};
use crate::voiceover::Sample;

const RATE: usize = 16_000;
/// The job that downloads what making a voice needs, beside those that download a voice.
pub const DOWNLOAD_JOB: &str = "voice-model:own";
/// How alike the sentence that agrees and the rest must sound. Of 23 recordings the two parts of one were 0.81 or more
/// alike, and parts of two people's 0.70 at the most, 0.13 in the middle (docs/research/2026-12-23-own-voice.md).
const SAME_PERSON: f32 = 0.75;

/// A language a voice can be recorded in: the sentence that agrees, the words of it that nothing else makes up for, the
/// letters that say the opposite, and sentences for the rest of the text.
struct Language {
    code: &'static str,
    agrees: &'static str,
    must: [&'static str; 2],
    never: &'static [&'static str],
    reads: [&'static str; 8],
}

const LANGUAGES: [Language; 2] = [
    Language {
        code: "en",
        agrees: "I agree that this app makes a computer voice from my recording, and this is my own voice.",
        must: ["iagree", "myown"],
        never: &["notagree", "ntagree", "disagree", "neveragree", "refus", "notmy", "ntmy"],
        reads: [
            "Early this morning I walked along the river, before the city was awake.",
            "A baker carried warm bread across the street, and somewhere above me a window opened.",
            "What would you do with a quiet hour like that, and who would you call first?",
            "The train was late again, so we shared an orange and talked about the summer.",
            "My neighbour grows tomatoes on the roof, and every August she brings us a whole basket.",
            "Have you ever tried to fold a paper boat while somebody was telling you a joke?",
            "On Friday we painted the kitchen yellow, and by Sunday everybody had got used to it.",
            "The old camera still works, although its strap is held together by a piece of string.",
        ],
    },
    Language {
        code: "cs",
        agrees: "Souhlasím, aby tahle aplikace z mé nahrávky vytvořila počítačový hlas, a tohle je můj vlastní hlas.",
        must: ["souhlasim", "mujvl"],
        never: &["neso", "nesa", "odmit", "nenimuj"],
        reads: [
            "Dnes brzy ráno jsem se prošel podél řeky, ještě než se město probudilo.",
            "Pekař nesl přes ulici teplý chléb a někde nade mnou se otevřelo okno.",
            "Co byste dělali s takovou tichou hodinou a komu byste zavolali jako prvnímu?",
            "Vlak měl zase zpoždění, tak jsme si rozdělili pomeranč a povídali si o létě.",
            "Sousedka pěstuje na střeše rajčata a každý srpen nám jich přinese plný košík.",
            "Zkoušeli jste někdy složit papírovou loďku, když vám někdo vyprávěl vtip?",
            "V pátek jsme vymalovali kuchyň na žluto a do neděle si na to všichni zvykli.",
            "Starý fotoaparát pořád funguje, i když jeho popruh drží pohromadě jen kus provázku.",
        ],
    },
];
/// How many sentences follow the one that agrees.
const READS: usize = 3;

/// The text a person reads to make their voice.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnVoiceText {
    pub language: &'static str,
    /// The sentence in which they agree, which comes first.
    pub agrees: &'static str,
    pub reads: String,
}

/// What making a voice still downloads.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnVoiceSetup {
    pub size_mb: u32,
    pub download_mb: u32,
}

/// The text shown to the person now; only a recording of it becomes a voice.
#[derive(Default)]
pub struct OwnVoices(Mutex<Option<OwnVoiceText>>);

impl OwnVoices {
    /// Another text in `language`, English for one there is no text in.
    pub fn text(&self, language: &str) -> OwnVoiceText {
        let language = LANGUAGES.iter().find(|known| known.code == language).unwrap_or(&LANGUAGES[0]);
        let mut order: Vec<(String, &str)> = language.reads.iter().map(|sentence| (new_id(), *sentence)).collect();
        order.sort_unstable();
        let reads: Vec<&str> = order.iter().take(READS).map(|(_, sentence)| *sentence).collect();
        let text = OwnVoiceText { language: language.code, agrees: language.agrees, reads: reads.join(" ") };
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

/// The parts of the voice model, and with what recognising `language` needs beside them, how much of it all is still to
/// come.
fn needed(language: &str) -> (Vec<Model>, OwnVoiceSetup) {
    let models = [
        speak::VOICES
            .iter()
            .find(|voice| matches!(voice.engine, Engine::Zonos { .. }))
            .map_or_else(Vec::new, Voice::models),
        vec![ZONOS_PERSON],
    ]
    .concat();
    let dir = models_dir();
    let hears = transcript::MODELS
        .iter()
        .find(|(id, ..)| *id == speech_models::trusted(language))
        .map_or(0, |(.., file)| file.size);
    let left = models.iter().map(|model| missing_model_bytes(&model.path(&dir), model.size)).sum::<u64>()
        + missing_model_bytes(&model_path(speech_models::trusted(language)), hears)
        + missing_model_bytes(&dir.join(nuzky_analysis::VAD_MODEL), VAD_INTEGRITY.size);
    let whole = models.iter().map(|model| model.size).sum::<u64>() + hears + VAD_INTEGRITY.size;
    let mb = |bytes: u64| bytes.div_ceil(1_000_000) as u32;
    (models, OwnVoiceSetup { size_mb: mb(whole), download_mb: mb(left) })
}

pub fn setup(language: &str) -> OwnVoiceSetup {
    needed(language).1
}

/// Downloads the voice model and, when none good in `language` is here, the model that recognises it, going on where it
/// stopped.
pub fn download(language: &str, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    nuzky_vision::runtime::require()?;
    let (models, setup) = needed(language);
    nuzky_mcp::model_download::check_room(u64::from(setup.download_mb) * 1_000_000)?;
    let speaks = models.iter().map(|model| model.size).sum::<u64>() as f32 / (f64::from(setup.size_mb) * 1e6) as f32;
    vision_models::download_models(&models, false, "Downloading the voice model", cancel, |value, phase| {
        report(value * speaks, Some(phase));
    })
    .map_err(|error| transcript::download_failed(error, "voice"))?;
    transcript::download_speech(speech_models::trusted(language), cancel, |value, phase| {
        report(speaks + value * (1.0 - speaks), Some(phase));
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
    report(0.0, Some("Checking what you said"));
    let sound = resampled(&sample.sound, sample.rate as usize);
    drop(sample);
    ensure!(
        sound.len() > 3 * RATE && sound.iter().any(|value| value.abs() > 0.01),
        "NOTHING_HEARD: Nuzky did not hear you read. Check the microphone and read the text again."
    );
    let words = transcript::words_said(speech_models::trusted(text.language), &sound, text.language, cancel)?;
    let (start, agreed) = said(text, &words)?;
    check_cancelled(cancel)?;
    report(0.4, Some("Making your voice"));
    let at = |us: i64| ((us.max(0) as u64 * RATE as u64 / 1_000_000) as usize).min(sound.len());
    let (from, to) = (at(start), at(words.last().map_or(0, |word| word.end_us) + 200_000));
    let middle = at(agreed).clamp(from, to);
    let hears = |part: std::ops::Range<usize>| speak::numbers_of(&sound[part], &models_dir(), cancel);
    ensure!(
        alike(&hears(from..middle)?, &hears(middle..to)?) >= SAME_PERSON,
        "OTHER_PERSON: The first sentence and the rest do not sound like the same person. One person has to read all of it, without other voices around."
    );
    check_cancelled(cancel)?;
    let numbers = hears(from..to)?;
    let voice = Voice::own(format!("{OWN_VOICE}{}", new_id()), name(), text.language, numbers);
    report(0.6, Some("Trying it out"));
    // Its sample is there at once, and a voice that cannot speak does not stay.
    let tried = own_voices::keep(&voice)
        .and_then(|()| read_aloud::sample(&voice, cache, cancel))
        .and_then(|_| check_cancelled(cancel));
    if let Err(error) = tried {
        own_voices::remove(&voice, &cache.join("speech")).ok();
        return Err(error);
    }
    Ok(voice)
}

/// How alike two voices are, 1 at the most.
fn alike(a: &Numbers, b: &Numbers) -> f32 {
    let values =
        |numbers: &Numbers| numbers.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect::<Vec<_>>();
    let (a, b) = (values(a), values(b));
    let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    product(&a, &b) / (product(&a, &a) * product(&b, &b)).sqrt()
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
/// It compares letters, as a recogniser hears "aby tahle" as "ab tahle" and parts words otherwise than they are written.
fn said(text: &OwnVoiceText, heard: &[Word]) -> anyhow::Result<(i64, i64)> {
    let language = LANGUAGES.iter().find(|known| known.code == text.language).unwrap_or(&LANGUAGES[0]);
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
            && language.must.iter().all(|word| has(word))
            && !language.never.iter().any(|never| letters_said.contains(never)),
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

/// `sound` at `RATE`, through a windowed sinc that takes out what the slower rate cannot hold.
fn resampled(sound: &[f32], rate: usize) -> Vec<f32> {
    const REACH: f64 = 16.0;
    if rate == RATE {
        return sound.to_vec();
    }
    let step = rate as f64 / RATE as f64;
    let wide = step.max(1.0);
    let filter = |x: f64| {
        let x = x / wide * 0.95;
        let sinc = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
        sinc * (0.5 + 0.5 * (std::f64::consts::PI * x / (REACH * 0.95)).cos())
    };
    (0..(sound.len() as f64 / step) as usize)
        .map(|i| {
            let at = i as f64 * step;
            let near =
                (at - REACH * wide).ceil().max(0.0) as usize..=((at + REACH * wide) as usize).min(sound.len() - 1);
            let (sum, weight) = near.fold((0.0, 0.0), |(sum, weight), k| {
                let share = filter(k as f64 - at);
                (sum + share * f64::from(sound[k]), weight + share)
            });
            (sum / weight) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever did not agree in the recording itself must never get a voice made of it.
    #[test]
    fn only_a_recording_of_the_whole_text_with_its_consent_becomes_a_voice() {
        for language in ["en", "cs"] {
            // The sentences are drawn, so many draws are tried.
            for text in (0..20).map(|_| OwnVoices::default().text(language)) {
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
                let misheard =
                    whole.replace("this app", "the sap").replace("aby tahle", "abdáhle").replace("z mé nah", "zména h");
                assert!(hears(&misheard).is_ok(), "{misheard}");
                let twice = format!("{whole} {}", text.reads.split_inclusive(['.', '?']).next().unwrap_or_default());
                assert!(hears(twice.trim()).is_ok(), "a sentence read again after a slip: {twice}");
                let refused = whole.replace("I agree", "I do not agree").replace("Souhlasím", "Nesouhlasím");
                let silent = whole.replace("I agree that this", "This").replace("Souhlasím, aby tahle", "Tahle");
                let of_another =
                    whole.replace("my own voice.", "his own voice.").replace("můj vlastní", "jeho vlastní");
                for other in [
                    &refused,
                    &silent,
                    &of_another,
                    text.agrees,
                    &text.reads,
                    &format!("{} {}", text.agrees, text.agrees),
                ] {
                    assert!(hears(other).is_err(), "{other}");
                }
                let another = OwnVoices::default().text(if language == "en" { "cs" } else { "en" });
                assert!(hears(&format!("{} {}", another.agrees, another.reads)).is_err());
            }
        }
    }
}

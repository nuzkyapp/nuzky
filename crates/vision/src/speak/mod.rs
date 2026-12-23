//! Reads written text aloud on this computer: Kokoro, one model with many voices, on ONNX Runtime from the phonemes of
//! eSpeak NG's rules (`words`). It decides how long every phoneme takes before it makes its sound, so the times of the
//! words come from the voice itself, not from listening to it.

mod language;
mod voices;
mod words;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use ort::session::Session;
use ort::value::TensorRef;

use crate::nets::{cancellable, check_cancel, ort_error};
use kokoro::Kokoro;
pub use language::unspoken;
pub use voices::{KOKORO, SAMPLE, VOICES, Voice, is_part_of_a_voice, voice};
use words::{Reader, Sound, pieces};

/// Raised whenever the same text and voice sound different, so what was made before is made again.
pub const VERSION: u32 = 1;

/// Speech made from text.
#[derive(Debug)]
pub struct Spoken {
    /// Mono, at most 1.0 loud.
    pub samples: Vec<f32>,
    pub rate: u32,
    pub words: Vec<SpokenWord>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpokenWord {
    /// As it is written, with its punctuation.
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
}

const BETWEEN_SENTENCES: f64 = 0.22;
const BETWEEN_PARAGRAPHS: f64 = 0.6;
/// What stays of the quiet before the first word and after the last one of a piece.
const BEFORE: f64 = 0.04;
const AFTER: f64 = 0.12;
/// The level of the speaking voice, about that of a voice recorded well, and the loudest a sample gets.
const LEVEL: f32 = 0.125;
const PEAK: f32 = 0.84;

/// Reads `text` aloud with `voice`, whose models are in the folder `models`; `data` keeps the pronunciation rules.
/// `progress` hears the share done after every sentence.
pub fn speak(
    text: &str,
    voice: &Voice,
    models: &Path,
    data: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Spoken> {
    crate::models::require(&voice.models(), models)?;
    let reader = Reader::new(voice.reads, data)?;
    let pieces = pieces(text);
    let mut kokoro = Kokoro::load(voice, models)?;
    let mut spoken = Spoken { samples: Vec::new(), rate: kokoro::RATE, words: Vec::new() };
    let total = pieces.iter().map(|p| p.text.len()).sum::<usize>().max(1);
    let (mut done, mut pause) = (0, 0.0);
    for piece in &pieces {
        check_cancel(cancel)?;
        let (written, sounds) = reader.read(piece.text)?;
        done += piece.text.len();
        if sounds.is_empty() {
            continue;
        }
        let said = kokoro.say(&sounds, cancel)?;
        spoken.samples.resize(spoken.samples.len() + (pause * f64::from(spoken.rate)) as usize, 0.0);
        spoken.add(written, &sounds, said);
        pause = if piece.ends_paragraph { BETWEEN_PARAGRAPHS } else { BETWEEN_SENTENCES };
        progress(done as f32 / total as f32);
    }
    ensure!(!spoken.words.is_empty(), "NOTHING_TO_SAY: There is nothing in this text to read aloud.");
    spoken.level();
    Ok(spoken)
}

/// The sound of a piece and how many samples each of its `Sound`s takes, after `lead` samples before the first.
struct Said {
    samples: Vec<f32>,
    lead: usize,
    lengths: Vec<usize>,
}

impl Spoken {
    /// Puts a piece at the end, without the quiet around it, with the times of its words.
    fn add(&mut self, written: Vec<String>, sounds: &[Sound], said: Said) {
        let mut spans: Vec<Option<(usize, usize)>> = vec![None; written.len()];
        let mut at = said.lead;
        for (sound, length) in sounds.iter().zip(&said.lengths) {
            if let Some(span) = sound.word.and_then(|word| spans.get_mut(word)) {
                *span = Some((span.map_or(at, |(start, _)| start), at + length));
            }
            at += length;
        }
        share_out(&mut spans, &written);
        let ends = spans.iter().flatten();
        let (Some(first), Some(last)) = (ends.clone().map(|s| s.0).min(), ends.map(|s| s.1).max()) else { return };
        let samples = |seconds: f64| (seconds * f64::from(self.rate)) as usize;
        let from = first.saturating_sub(samples(BEFORE)).min(said.samples.len());
        let to = (last + samples(AFTER)).clamp(from, said.samples.len());
        let start = self.samples.len();
        self.samples.extend_from_slice(&said.samples[from..to]);
        let end = self.samples.len();
        let fade = samples(0.01).min((to - from) / 2);
        for i in 0..fade {
            let share = i as f32 / fade as f32;
            self.samples[start + i] *= share;
            self.samples[end - 1 - i] *= share;
        }
        let time = |sample: usize| {
            ((start + sample.max(from) - from).min(end) as f64 / f64::from(self.rate) * 1e6).round() as i64
        };
        self.words.extend(written.into_iter().zip(spans).filter_map(|(text, span)| {
            let (first, last) = span?;
            Some(SpokenWord { text, start_us: time(first), end_us: time(last) })
        }));
    }

    /// Brings the voice to `LEVEL`, as the voices differ by several decibels, without a sample over `PEAK`.
    fn level(&mut self) {
        let peak = self.samples.iter().fold(0f32, |peak, s| peak.max(s.abs()));
        let heard = || self.samples.iter().filter(|s| s.abs() > peak / 50.0);
        let count = heard().count();
        if count == 0 {
            return;
        }
        let rms = (heard().map(|s| f64::from(s * s)).sum::<f64>() / count as f64).sqrt() as f32;
        let gain = (LEVEL / rms).min(PEAK / peak);
        for sample in &mut self.samples {
            *sample *= gain;
        }
    }
}

/// Words said as one, such as "of the", have the sound with the first of them; they share its span by their letters.
fn share_out(spans: &mut [Option<(usize, usize)>], written: &[String]) {
    let mut from = 0;
    while let Some(owner) = spans[from..].iter().position(Option::is_some).map(|i| from + i) {
        let to = spans[owner + 1..].iter().position(Option::is_some).map_or(spans.len(), |i| owner + 1 + i);
        let Some((start, end)) = spans[owner] else { return };
        let letters: Vec<usize> = written[from..to].iter().map(|w| w.chars().count().max(1)).collect();
        let total: usize = letters.iter().sum();
        let mut said = 0;
        for (span, count) in spans[from..to].iter_mut().zip(&letters) {
            let at = |letters: usize| start + (end - start) * letters / total;
            *span = Some((at(said), at(said + count)));
            said += count;
        }
        from = to;
    }
}

/// Adds up the samples of the symbols of each sound; `symbols` says how many symbols each one has.
fn lengths(symbols: &[usize], each: &[usize]) -> Vec<usize> {
    let mut at = 0;
    symbols
        .iter()
        .map(|&count| {
            let length = each.iter().skip(at).take(count).sum();
            at += count;
            length
        })
        .collect()
}

mod kokoro {
    //! Kokoro (StyleTTS 2): letters of its own phoneme alphabet in, with the voice as a style vector, sound out.
    use super::*;

    pub const RATE: u32 = 24_000;
    /// The samples of one step of the lengths.
    const STEP: usize = 600;
    const STYLE: usize = 256;
    const LONGEST: usize = 509;
    /// Its letters, each at its number; a zero stands where no letter has the number.
    const SYMBOLS: &str = "$;:,.!?\0\0—…\"()“” \u{303}ʣʥʦʨᵝꭧAI\0\0\0\0\0O\0Q\0ST\0\0W\0Yᵊabcdef\0hijklmnopqrstuvwxyzɑɐɒæ\0\0βɔɕç\0ɖðʤə\0ɚɛɜ\0\0ɟ\0ɡ\0\0\0\0\0\0ɥ\0ɨɪʝ\0\0\0\0\0\0ɯɰŋɳɲɴø\0ɸθœ\0\0ɹ\0ɾɻ\0ʁɽʂʃʈʧ\0ʊʋ\0ʌɣɤ\0χʎ\0\0\0ʒʔ\0\0\0\0\0\0\0ˈˌː\0\0\0ʰ\0ʲ\0\0\0\0↓\0→↗↘\0\0\0ᵻ";
    /// How it writes what eSpeak NG writes with two letters, and the sounds it has no letter for.
    const LETTERS: [(&str, &str); 11] = [
        ("a^ɪ", "I"),
        ("a^ʊ", "W"),
        ("d^z", "ʣ"),
        ("d^ʒ", "ʤ"),
        ("e^ɪ", "A"),
        ("o^ʊ", "O"),
        ("ə^ʊ", "Q"),
        ("s^s", "S"),
        ("t^s", "ʦ"),
        ("t^ʃ", "ʧ"),
        ("ɔ^ɪ", "Y"),
    ];
    /// And how it writes what eSpeak NG writes otherwise, as it learned English from a dictionary of its own.
    const ENGLISH: [(&str, &str); 14] = [
        ("e^ə", "ɛː"),
        ("ə^l", "ᵊl"),
        ("ʲo", "jo"),
        ("ʲə", "jə"),
        ("ʲ", ""),
        ("ɚ", "əɹ"),
        ("r", "ɹ"),
        ("x", "k"),
        ("ç", "k"),
        ("ɐ", "ə"),
        ("ɬ", "l"),
        ("\u{303}", ""),
        ("ɾ", "T"),
        ("ʔ", "t"),
    ];
    const BRITISH: [(&str, &str); 2] = [("iə", "ɪə"), ("o", "ɔ")];
    const AMERICAN: [(&str, &str); 5] = [("ɜːɹ", "ɜɹ"), ("ɜː", "ɜɹ"), ("ɪə", "iə"), ("ː", ""), ("o", "ɔ")];

    /// eSpeak NG's `phonemes` of `reads` in the letters of the model.
    fn letters(phonemes: &str, reads: &str) -> String {
        let replaced = |text: String, table: &[(&str, &str)]| table.iter().fold(text, |t, (a, b)| t.replace(a, b));
        let mut text = replaced(phonemes.to_owned(), &LETTERS);
        text = replaced(text, &ENGLISH);
        text = replaced(text, if reads == "en-us" { &AMERICAN } else { &BRITISH });
        text.replace(['^', '-', '\u{329}'], "")
    }

    fn style(path: &Path) -> Result<Vec<f32>> {
        let bytes = std::fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
        ensure!(bytes.len().is_multiple_of(STYLE * 4) && !bytes.is_empty(), "{} is damaged", path.display());
        Ok(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
    }

    pub struct Kokoro {
        session: Session,
        style: Vec<f32>,
        reads: &'static str,
    }

    impl Kokoro {
        pub fn load(voice: &Voice, models: &Path) -> Result<Self> {
            Ok(Self {
                session: crate::nets::session(&voices::KOKORO.path(models), 0)?,
                style: style(&voice.style.path(models))?,
                reads: voice.reads,
            })
        }

        pub fn say(&mut self, sounds: &[Sound], cancel: &AtomicBool) -> Result<Said> {
            let number = |letter| SYMBOLS.chars().position(|s| s == letter && s != '\0').map(|n| n as i64);
            let mut input = vec![0];
            let mut symbols = Vec::new();
            for sound in sounds {
                let left = LONGEST + 1 - input.len();
                let numbers: Vec<i64> =
                    letters(&sound.phonemes, self.reads).chars().filter_map(number).take(left).collect();
                symbols.push(numbers.len());
                input.extend(numbers);
            }
            let spoken = input.len() - 1;
            input.push(0);
            // The voice sounds a little different for each length of what it says.
            let at = spoken.min(self.style.len() / STYLE - 1) * STYLE;
            let style = &self.style[at..at + STYLE];
            let (samples, each) = cancellable(cancel, |options| {
                let inputs = ort::inputs![
                    "input_ids" => TensorRef::from_array_view(([1, input.len()], &input[..])).map_err(ort_error)?,
                    "style" => TensorRef::from_array_view(([1, STYLE], style)).map_err(ort_error)?,
                    "speed" => TensorRef::from_array_view(([1usize], &[1f32][..])).map_err(ort_error)?,
                ];
                let outputs = self.session.run_with_options(inputs, options).map_err(ort_error)?;
                let samples = outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec();
                // It rounds the lengths this way before it makes the sound, each at least one step.
                let steps = outputs[1].try_extract_tensor::<f32>().map_err(ort_error)?.1;
                Ok((samples, steps.iter().map(|s| s.round_ties_even().max(1.0) as usize * STEP).collect::<Vec<_>>()))
            })?;
            ensure!(each.len() == input.len(), "The voice gave {} lengths for {} letters", each.len(), input.len());
            Ok(Said { samples, lead: each[0], lengths: lengths(&symbols, &each[1..]) })
        }
    }
}

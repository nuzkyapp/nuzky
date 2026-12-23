//! Reads written text aloud on this computer: Piper's voices, one file a voice, and Kokoro, one model with many voices,
//! both on ONNX Runtime from the phonemes of eSpeak NG's rules (`words`). Both models decide how long every phoneme
//! takes before they make its sound, so the times of the words come from the voice itself, not from listening to it.

mod voices;
mod words;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use ort::session::Session;
use ort::value::TensorRef;
use unicode_normalization::UnicodeNormalization;

use crate::nets::{cancellable, check_cancel, ort_error};
pub use voices::{ESPEAK_LANGUAGES, Engine, KOKORO, VOICES, Voice, is_part_of_a_voice, voice};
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
    let (tie, fill) = match voice.engine {
        Engine::Piper { .. } => (None, 0),
        Engine::Kokoro { .. } => (Some(kokoro::TIE), kokoro::FILL),
    };
    let reader = Reader::new(voice.reads, data, tie)?;
    let pieces = pieces(text, fill);
    let mut speaker = Speaker::load(voice, models)?;
    let rate = speaker.rate();
    let mut spoken = Spoken { samples: Vec::new(), rate, words: Vec::new() };
    let total = pieces.iter().map(|p| p.text.len()).sum::<usize>().max(1);
    let (mut done, mut pause) = (0, 0.0);
    for piece in &pieces {
        check_cancel(cancel)?;
        let (written, sounds) = reader.read(piece.text)?;
        done += piece.text.len();
        if sounds.is_empty() {
            continue;
        }
        let said = speaker.say(&sounds, cancel)?;
        spoken.samples.resize(spoken.samples.len() + (pause * f64::from(rate)) as usize, 0.0);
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

    /// Brings the voice to `LEVEL`, as the models differ by several decibels, without a sample over `PEAK`.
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

enum Speaker {
    Piper(Session),
    Kokoro { session: Session, style: Vec<f32>, reads: &'static str },
}

impl Speaker {
    fn load(voice: &Voice, models: &Path) -> Result<Self> {
        Ok(match &voice.engine {
            Engine::Piper { model } => Self::Piper(piper::load(&model.path(models))?),
            Engine::Kokoro { style } => Self::Kokoro {
                session: crate::nets::session(&voices::KOKORO.path(models), 0)?,
                style: kokoro::style(&style.path(models))?,
                reads: voice.reads,
            },
        })
    }

    fn rate(&self) -> u32 {
        match self {
            Self::Piper(_) => piper::RATE,
            Self::Kokoro { .. } => kokoro::RATE,
        }
    }

    fn say(&mut self, sounds: &[Sound], cancel: &AtomicBool) -> Result<Said> {
        match self {
            Self::Piper(session) => piper::say(session, sounds, cancel),
            Self::Kokoro { session, style, reads } => kokoro::say(session, style, reads, sounds, cancel),
        }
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

mod piper {
    //! Piper's voices (VITS): phoneme numbers in, sound out.
    use super::*;

    pub const RATE: u32 = 22_050;
    const HOP: usize = 256;
    /// How much the voice varies in sound and in timing, and how slowly it speaks, as Piper's own settings of these
    /// voices have them: noise, length and noise of the lengths.
    const SCALES: [f32; 3] = [0.5, 1.0, 0.333];
    const PAD: i64 = 0;
    const START: i64 = 1;
    const END: i64 = 2;
    /// The tensor with the length of every phoneme inside the voices' graphs.
    const LENGTHS: &str = "/Ceil_output_0";
    /// The numbers of the phonemes, from 3 on, the same in every voice listed.
    const SYMBOLS: &str = " !'(),-.:;?abcdefhijklmnopqrstuvwxyzæçðøħŋœǀǁǂǃɐɑɒɓɔɕɖɗɘəɚɛɜɞɟɠɡɢɣɤɥɦɧɨɪɫɬɭɮɯɰɱɲɳɴɵɶɸɹɺɻɽɾʀʁʂʃʄʈʉʊʋʌʍʎʏʐʑʒʔʕʘʙʛʜʝʟʡʢʲˈˌːˑ˞βθχᵻⱱ0123456789\u{327}\u{303}\u{32a}\u{32f}\u{329}ʰˤε↓#\"↑\u{33a}\u{33b}gʦX\u{31d}\u{30a}ɝʷ";
    /// Two vowels said as one.
    const PAIRS: [(char, char, i64); 5] =
        [('a', 'ɪ', 161), ('a', 'ʊ', 162), ('ɔ', 'ɪ', 163), ('e', 'ɪ', 164), ('o', 'ʊ', 165)];

    /// The voice as it is on disk, with the lengths as a second output: a protobuf message goes on in the bytes after
    /// it, so the downloaded file stays as it was checked.
    pub fn load(path: &Path) -> Result<Session> {
        let mut model = std::fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
        let field = |number: u8, bytes: &[u8]| [&[number << 3 | 2, bytes.len() as u8], bytes].concat();
        const GRAPH: u8 = 7;
        const OUTPUT: u8 = 12;
        const NAME: u8 = 1;
        model.extend(field(GRAPH, &field(OUTPUT, &field(NAME, LENGTHS.as_bytes()))));
        Session::builder()
            .map_err(ort_error)?
            .with_intra_op_spinning(false)
            .map_err(ort_error)?
            .commit_from_memory(&model)
            .map_err(ort_error)
            .with_context(|| format!("Loading {}", path.display()))
    }

    pub fn numbers(phonemes: &str) -> Vec<i64> {
        let letters: Vec<char> = phonemes.nfd().collect();
        let mut numbers = Vec::new();
        let mut i = 0;
        while let Some(&letter) = letters.get(i) {
            let pair = PAIRS.iter().find(|(a, b, _)| *a == letter && letters.get(i + 1) == Some(b));
            if let Some((.., number)) = pair {
                numbers.push(*number);
                i += 2;
                continue;
            }
            numbers.extend(SYMBOLS.chars().position(|s| s == letter).map(|at| at as i64 + 3));
            i += 1;
        }
        numbers
    }

    pub fn say(session: &mut Session, sounds: &[Sound], cancel: &AtomicBool) -> Result<Said> {
        let mut input = vec![START, PAD];
        let mut symbols = Vec::new();
        for sound in sounds {
            let numbers = numbers(&sound.phonemes);
            symbols.push(numbers.len() * 2);
            input.extend(numbers.into_iter().flat_map(|n| [n, PAD]));
        }
        input.push(END);
        let (samples, each) = cancellable(cancel, |options| {
            let length = [input.len() as i64];
            let inputs = ort::inputs![
                "input" => TensorRef::from_array_view(([1, input.len()], &input[..])).map_err(ort_error)?,
                "input_lengths" => TensorRef::from_array_view(([1usize], &length[..])).map_err(ort_error)?,
                "scales" => TensorRef::from_array_view(([3usize], &SCALES[..])).map_err(ort_error)?,
            ];
            let outputs = session.run_with_options(inputs, options).map_err(ort_error)?;
            let read = |i: usize| {
                Ok::<_, anyhow::Error>(outputs[i].try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec())
            };
            Ok((read(0)?, read(1)?))
        })?;
        ensure!(each.len() == input.len(), "The voice gave {} lengths for {} phonemes", each.len(), input.len());
        let each: Vec<usize> = each.into_iter().map(|frames| frames as usize * HOP).collect();
        Ok(Said { samples, lead: each[0] + each[1], lengths: lengths(&symbols, &each[2..]) })
    }
}

mod kokoro {
    //! Kokoro (StyleTTS 2): letters of its own phoneme alphabet in, with the voice as a style vector, sound out.
    use super::*;

    pub const RATE: u32 = 24_000;
    pub const TIE: char = '^';
    /// It speaks best a few sentences at once, about this many characters.
    pub const FILL: usize = 90;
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
    /// The same for English, which it learned from a dictionary of its own.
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
    pub fn letters(phonemes: &str, reads: &str) -> String {
        let replaced = |text: String, table: &[(&str, &str)]| table.iter().fold(text, |t, (a, b)| t.replace(a, b));
        let mut text = replaced(phonemes.to_owned(), &LETTERS);
        if reads.starts_with("en") {
            text = replaced(text, &ENGLISH);
            text = replaced(text, if reads == "en-us" { &AMERICAN } else { &BRITISH });
        }
        text.replace(['^', '-', '\u{329}'], "")
    }

    pub fn style(path: &Path) -> Result<Vec<f32>> {
        let bytes = std::fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
        ensure!(bytes.len().is_multiple_of(STYLE * 4) && !bytes.is_empty(), "{} is damaged", path.display());
        Ok(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
    }

    pub fn say(
        session: &mut Session,
        style: &[f32],
        reads: &str,
        sounds: &[Sound],
        cancel: &AtomicBool,
    ) -> Result<Said> {
        let number = |letter| SYMBOLS.chars().position(|s| s == letter && s != '\0').map(|n| n as i64);
        let mut input = vec![0];
        let mut symbols = Vec::new();
        for sound in sounds {
            let left = LONGEST + 1 - input.len();
            let numbers: Vec<i64> = letters(&sound.phonemes, reads).chars().filter_map(number).take(left).collect();
            symbols.push(numbers.len());
            input.extend(numbers);
        }
        let spoken = input.len() - 1;
        input.push(0);
        // The voice sounds a little different for each length of what it says.
        let at = spoken.min(style.len() / STYLE - 1) * STYLE;
        let style = &style[at..at + STYLE];
        let (samples, each) = cancellable(cancel, |options| {
            let inputs = ort::inputs![
                "input_ids" => TensorRef::from_array_view(([1, input.len()], &input[..])).map_err(ort_error)?,
                "style" => TensorRef::from_array_view(([1, STYLE], style)).map_err(ort_error)?,
                "speed" => TensorRef::from_array_view(([1usize], &[1f32][..])).map_err(ort_error)?,
            ];
            let outputs = session.run_with_options(inputs, options).map_err(ort_error)?;
            let samples = outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec();
            // It rounds the lengths this way before it makes the sound, each at least one step.
            let steps = outputs[1].try_extract_tensor::<f32>().map_err(ort_error)?.1;
            Ok((samples, steps.iter().map(|s| s.round_ties_even().max(1.0) as usize * STEP).collect::<Vec<_>>()))
        })?;
        ensure!(each.len() == input.len(), "The voice gave {} lengths for {} letters", each.len(), input.len());
        Ok(Said { samples, lead: each[0], lengths: lengths(&symbols, &each[1..]) })
    }
}

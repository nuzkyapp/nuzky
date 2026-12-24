//! Reads written text aloud on this computer. The natural voices, English and Czech, come from one large model in a
//! program of its own (`natural`), and are listened to for their words' times and mistakes. The light ones run here:
//! English on Kokoro, one model with many voices, on ONNX Runtime from the phonemes of eSpeak NG's rules (`words`); it
//! decides how long every phoneme takes before it makes its sound. Czech on two models that read letters, `zonos` and
//! `supertonic`; when each word is said comes from where they look in the text (`follow`). Those that read letters get
//! a text whose numbers are written out (`letters`).

#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod chance;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod follow;
mod language;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod letters;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod natural;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod person;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod supertonic;
mod voices;
mod words;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod zonos;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use ort::session::Session;
use ort::value::TensorRef;

use crate::nets::{cancellable, check_cancel, ort_error};
use kokoro::Kokoro;
pub use language::unspoken;
pub use voices::{
    Engine, KOKORO, MING, OWN_MEMORY_MB, Person, SUPERTONIC_TERMS, Terms, VOICES, Voice, voice, voice_of,
};
use words::{Breath, Piece, Reader, Sound, pieces};

/// Raised whenever the same text and voice sound different, so what was made before is made again.
pub const VERSION: u32 = 3;

/// Speech made from text.
#[derive(Debug)]
pub struct Spoken {
    /// Mono, at most 1.0 loud.
    pub samples: Vec<f32>,
    pub rate: u32,
    pub words: Vec<SpokenWord>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpokenWord {
    /// As it is written, with its punctuation.
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
}

/// Where a word was heard in a sound, by whoever listens to it (`speak`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// From and to, in seconds.
    At(f64, f64),
    /// Not said, or not so that it can be understood.
    Lost,
    /// The listener cannot spell it.
    Unknown,
}

/// Listens to 16 kHz mono sound for the words that should be in it, in their order.
pub type Listen<'a> = dyn Fn(&[&str], &[f32]) -> Result<Vec<Heard>> + 'a;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use natural::{resampled, unavailable};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use person::{Made, Recording, make as make_person};

/// A phone has none of them in `VOICES`.
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn unavailable(_own: bool) -> Option<String> {
    Some("The natural voices do not run on a phone.".into())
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
/// `progress` hears the share done after every sentence. A natural voice needs `listen`, as its model does not say when it
/// says what, nor whether it said it all.
pub fn speak(
    text: &str,
    voice: &Voice,
    models: &Path,
    data: &Path,
    listen: Option<&Listen>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Spoken> {
    crate::models::require(&voice.models(), models)?;
    let breath = match &voice.engine {
        // Kokoro's authors give it as much as it takes at once: cut shorter, its melody was flatter
        // (docs/research/2026-12-23-natural-voices.md).
        Engine::Kokoro { .. } => Breath { fill: 400, longest: 400 },
        Engine::Moss { .. } => Breath { fill: 220, longest: 260 },
        // Given more than a sentence at once, it hurries, leaves out the pauses and hums
        // (docs/research/2026-12-24-voices-in-the-app.md).
        Engine::Ming(_) => Breath { fill: 12, longest: 160 },
        _ => Breath { fill: 90, longest: 280 },
    };
    let mut pieces = pieces(text, voice.language, breath);
    let (rate, said) = match &voice.engine {
        Engine::Kokoro { reads, style } => {
            let reader = Reader::new(reads, data)?;
            pieces = fitting(pieces, voice.language, |text| Ok(kokoro::length(&reader.read(text)?.1, reads)))?;
            (kokoro::RATE, read_english(&pieces, &reader, reads, &style.path(models), models, cancel, progress)?)
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        Engine::Zonos { voice } => (zonos::RATE as u32, read_with_zonos(&pieces, voice, models, cancel, progress)?),
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        Engine::Supertonic { style } => {
            (supertonic::RATE, read_with_supertonic(&pieces, &style.path(models), models, cancel, progress)?)
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        Engine::Moss { .. } | Engine::Ming(_) => {
            let listen = listen.context("This voice needs somebody to listen to it")?;
            natural::read(&pieces, voice, models, listen, cancel, progress)?
        }
        #[cfg(any(target_os = "ios", target_os = "android"))]
        _ => {
            let _ = listen;
            anyhow::bail!("VOICES_UNAVAILABLE: this voice does not run on a phone")
        }
    };
    let mut spoken = Spoken { samples: Vec::new(), rate, words: Vec::new() };
    let mut pause = 0.0;
    for (piece, said) in pieces.iter().zip(said) {
        let Some(said) = said else { continue };
        spoken.samples.resize(spoken.samples.len() + (pause * f64::from(rate)) as usize, 0.0);
        spoken.add(said);
        pause = if piece.ends_paragraph { BETWEEN_PARAGRAPHS } else { BETWEEN_SENTENCES };
    }
    ensure!(!spoken.words.is_empty(), "NOTHING_TO_SAY: There is nothing in this text to read aloud.");
    spoken.level();
    Ok(spoken)
}

/// A piece of the text as it was said: its words as they are written, with where each is in the sound; none for those
/// said together with the word before them.
struct Said {
    samples: Vec<f32>,
    written: Vec<String>,
    spans: Vec<Option<(usize, usize)>>,
}

/// Hears the share of the whole text done, from what each piece reports of itself.
struct Share<'a> {
    progress: &'a mut dyn FnMut(f32),
    sizes: Vec<usize>,
    from: f32,
    to: f32,
}

impl<'a> Share<'a> {
    fn new(pieces: &[Piece], from: f32, to: f32, progress: &'a mut dyn FnMut(f32)) -> Self {
        Self { progress, sizes: pieces.iter().map(|piece| piece.text.len()).collect(), from, to }
    }

    fn at(&mut self, piece: usize, part: f32) {
        let before: usize = self.sizes[..piece].iter().sum();
        let whole = self.sizes.iter().sum::<usize>().max(1) as f32;
        let done = (before as f32 + self.sizes[piece] as f32 * part) / whole;
        (self.progress)(self.from + done * (self.to - self.from));
    }
}

/// `pieces`, those too long for Kokoro in shorter ones: a price or a year is a few letters written and dozens said, and
/// what does not fit was once left out without a word.
fn fitting<'a>(
    pieces: Vec<Piece<'a>>,
    language: &str,
    length: impl Fn(&str) -> Result<usize>,
) -> Result<Vec<Piece<'a>>> {
    let mut fit = Vec::new();
    let mut rest: Vec<Piece> = pieces.into_iter().rev().collect();
    while let Some(piece) = rest.pop() {
        let halves = piece.halves(language);
        if halves.len() < 2 || length(piece.text)? <= kokoro::LONGEST {
            fit.push(piece);
        } else {
            rest.extend(halves.into_iter().rev());
        }
    }
    Ok(fit)
}

fn read_english(
    pieces: &[Piece],
    reader: &Reader,
    reads: &'static str,
    style: &Path,
    models: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Option<Said>>> {
    let mut kokoro = Kokoro::load(reads, style, models)?;
    let mut share = Share::new(pieces, 0.0, 1.0, progress);
    let read = |(i, piece): (usize, &Piece)| {
        check_cancel(cancel)?;
        let (written, sounds) = reader.read(piece.text)?;
        let said = if sounds.is_empty() { None } else { Some(kokoro.say(written, &sounds, cancel)?) };
        share.at(i, 1.0);
        Ok(said)
    };
    pieces.iter().enumerate().map(read).collect()
}

/// The same text in the same voice sounds the same; another number is another way to say it.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
const SEED: u64 = 1;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn read_with_supertonic(
    pieces: &[Piece],
    style: &Path,
    models: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Option<Said>>> {
    let czech = letters::Letters::new("cs");
    let [length, text, codes, sound, letters] = voices::SUPERTONIC.map(|model| model.path(models));
    let files =
        supertonic::Files { length: &length, text: &text, codes: &codes, sound: &sound, letters: &letters, style };
    let mut voice = supertonic::Supertonic::load(&files)?;
    let mut share = Share::new(pieces, 0.0, 1.0, progress);
    let read = |(i, piece): (usize, &Piece)| {
        check_cancel(cancel)?;
        let text = czech.read(piece.text);
        if text.places().is_empty() {
            return Ok(None);
        }
        let (samples, words) = voice.say(&text, SEED, cancel, &mut |part| share.at(i, part))?;
        Ok(Some(Said { samples, spans: written_spans(&text, &words), written: text.written }))
    };
    pieces.iter().enumerate().map(read).collect()
}

/// Codes of every piece first, then the sound of them all, so only one of the two networks is in memory at a time.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn read_with_zonos(
    pieces: &[Piece],
    voice: &[u8; 768],
    models: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Option<Said>>> {
    /// Of six tried on 37 texts, the start of the draw whose worst text sounded best.
    const FIRST: u64 = 5;
    /// Another try when the network lost its way in the text, which it does now and then.
    const TRIES: u64 = 4;
    /// The network babbles on after a text of fewer letters, so it says one with a sentence before it that is cut off.
    const SHORT: usize = 40;
    const LEAD: &str = "Tak dobře, poslouchejte, prosím, tohle.";
    /// Codes made into sound at once: more takes less time a second, but more memory.
    const AT_ONCE: usize = 40 * zonos::RATE / zonos::HOP;
    let czech = letters::Letters::new("cs");
    let voice = std::array::from_fn(|i| {
        f32::from_le_bytes([voice[4 * i], voice[4 * i + 1], voice[4 * i + 2], voice[4 * i + 3]])
    });
    let long = |text: letters::Said| {
        let letters = text.text.chars().filter(|c| c.is_alphanumeric()).count();
        if (1..SHORT).contains(&letters) { text.after(LEAD) } else { text }
    };
    let texts: Vec<letters::Said> = pieces.iter().map(|piece| long(czech.read(piece.text))).collect();
    let mut takes = Vec::new();
    {
        let zonos = zonos::Zonos::load(&voices::ZONOS.path(models))?;
        let mut share = Share::new(pieces, 0.0, 0.6, progress);
        for (i, text) in texts.iter().enumerate() {
            let places = text.places();
            if places.is_empty() {
                takes.push(None);
                continue;
            }
            let letters = letters(text, &places);
            let mut best: Option<(usize, zonos::Take, follow::Reading)> = None;
            for seed in FIRST..FIRST + TRIES {
                let take = zonos.say(&text.text, &voice, seed, cancel, &mut |part| share.at(i, part))?;
                let reading = follow::by_word(&take.reading, &take.tokens, &places);
                let lost =
                    follow::lost(&reading, &letters, zonos::HOP as f64 / zonos::RATE as f64) + usize::from(!take.ended);
                if best.as_ref().is_none_or(|(least, ..)| lost < *least) {
                    best = Some((lost, take, reading));
                }
                if lost == 0 {
                    break;
                }
                log::info!("The voice lost its way at {lost} places of a sentence; it reads it again");
            }
            takes.push(best.map(|(_, take, reading)| (take, reading, letters)));
            share.at(i, 1.0);
        }
    }
    let mut decoder = zonos::Decoder::open(&voices::ZONOS_SOUND.path(models))?;
    let whole = takes.iter().flatten().map(|(take, ..)| take.frames.len()).sum::<usize>().max(1);
    let (mut said, mut done) = (Vec::new(), 0);
    while said.len() < takes.len() {
        // At least one piece, then more while they are short enough together.
        let (first, mut frames) = (said.len(), Vec::new());
        let mut last = first;
        while let Some(take) = takes.get(last) {
            let more = take.as_ref().map_or(&[][..], |(take, ..)| &take.frames);
            if !frames.is_empty() && frames.len() + more.len() > AT_ONCE {
                break;
            }
            frames.extend_from_slice(more);
            last += 1;
        }
        let sound = if frames.is_empty() {
            Vec::new()
        } else {
            let part = frames.len() as f32 / whole as f32;
            let before = done as f32 / whole as f32;
            decoder.sound(&frames, cancel, &mut |now| progress(0.6 + 0.4 * (before + now * part)))?
        };
        done += frames.len();
        let mut at = 0;
        for (take, text) in takes[first..last].iter().zip(&texts[first..last]) {
            said.push(take.as_ref().map(|(take, reading, letters)| {
                let from = (at + zonos::QUIET) * zonos::HOP;
                at += take.frames.len();
                let to = (at * zonos::HOP).min(sound.len());
                let samples = sound[from.min(to)..to].to_vec();
                let frame = zonos::HOP as f64 / zonos::RATE as f64;
                let mut words = follow::spans(reading, frame, letters, &samples, zonos::RATE as u32);
                if let (Some(last), Some(letters)) = (words.last_mut(), letters.last()) {
                    last.1 = last.1.min(last.0 + (follow::longest_last(*letters) * zonos::RATE as f64) as usize);
                }
                let first = text.words.first().map_or(0, |word| word.start);
                if first > 0 && first < words.len() {
                    let lead = words[first - 1];
                    words[first].0 = follow::quietest(&samples, (lead.0 + lead.1) / 2..words[first].0, zonos::RATE);
                }
                Said { samples, spans: written_spans(text, &words), written: text.written.clone() }
            }));
        }
    }
    Ok(said)
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn letters(text: &letters::Said, places: &[std::ops::Range<usize>]) -> Vec<usize> {
    places.iter().map(|place| text.text[place.clone()].chars().count()).collect()
}

/// Where each written word is, from where the spoken ones are.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn written_spans(text: &letters::Said, words: &[(usize, usize)]) -> Vec<Option<(usize, usize)>> {
    let span = |range: &std::ops::Range<usize>| {
        let own = words.get(range.clone())?;
        Some((own.first()?.0, own.last()?.1))
    };
    text.words.iter().map(span).collect()
}

impl Spoken {
    /// Puts a piece at the end, without the quiet around it, with the times of its words.
    fn add(&mut self, said: Said) {
        let Said { samples: sound, written, mut spans } = said;
        share_out(&mut spans, &written);
        let ends = spans.iter().flatten();
        let (Some(first), Some(last)) = (ends.clone().map(|s| s.0).min(), ends.map(|s| s.1).max()) else { return };
        let samples = |seconds: f64| (seconds * f64::from(self.rate)) as usize;
        let from = first.saturating_sub(samples(BEFORE)).min(sound.len());
        let to = (last + samples(AFTER)).clamp(from, sound.len());
        let start = self.samples.len();
        self.samples.extend_from_slice(&sound[from..to]);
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
    pub const LONGEST: usize = 509;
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

    /// Its numbers of what a sound says.
    fn numbers(phonemes: &str, reads: &str) -> Vec<i64> {
        let said = letters(phonemes, reads);
        // eSpeak NG gives "I" no stress, and without one the voices swallow it at the start of a sentence.
        let said = if said == "I" { format!("ˌ{said}") } else { said };
        let number = |letter| SYMBOLS.chars().position(|s| s == letter && s != '\0').map(|n| n as i64);
        said.chars().filter_map(number).collect()
    }

    /// How many of the `LONGEST` it may say at once `sounds` take.
    pub fn length(sounds: &[Sound], reads: &str) -> usize {
        sounds.iter().map(|sound| numbers(&sound.phonemes, reads).len()).sum()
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
        pub fn load(reads: &'static str, voice: &Path, models: &Path) -> Result<Self> {
            Ok(Self { session: crate::nets::session(&KOKORO.path(models), 0)?, style: style(voice)?, reads })
        }

        /// Says `sounds`, those of the words `written`.
        pub fn say(&mut self, written: Vec<String>, sounds: &[Sound], cancel: &AtomicBool) -> Result<Said> {
            let mut input = vec![0];
            let mut symbols = Vec::new();
            for sound in sounds {
                let left = LONGEST + 1 - input.len();
                // `fitting` leaves only a single endless word longer than fits.
                let numbers: Vec<i64> = numbers(&sound.phonemes, self.reads).into_iter().take(left).collect();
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
            let mut spans: Vec<Option<(usize, usize)>> = vec![None; written.len()];
            let mut at = each[0];
            for (sound, length) in sounds.iter().zip(lengths(&symbols, &each[1..])) {
                if let Some(span) = sound.word.and_then(|word| spans.get_mut(word)) {
                    *span = Some((span.map_or(at, |(start, _)| start), at + length));
                }
                at += length;
            }
            Ok(Said { samples, written, spans })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prices, sizes and years are short on paper and long when said: the end of such a text was left out, while its
    /// captions stayed.
    #[test]
    fn an_english_voice_says_a_text_full_of_numbers_to_its_end() {
        let data = std::env::temp_dir().join(format!("nuzky-numbers-{}", std::process::id()));
        let reader = Reader::new("en-us", &data).unwrap();
        let text = "In 1987 it cost $1,299.99, in 1994 $2,349.50 and in 2026 $3,899.95. ".repeat(6);
        let length = |text: &str| Ok(kokoro::length(&reader.read(text)?.1, "en-us"));
        let whole = pieces(&text, "en", Breath { fill: 400, longest: 400 });
        assert!(whole.iter().any(|piece| length(piece.text).unwrap() > kokoro::LONGEST));
        let fit = fitting(whole, "en", length).unwrap();
        assert!(fit.iter().all(|piece| length(piece.text).unwrap() <= kokoro::LONGEST));
        let words = |text: &str| text.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(fit.iter().flat_map(|piece| words(piece.text)).collect::<Vec<_>>(), words(&text));
        assert!(fit.last().is_some_and(|piece| piece.ends_paragraph));
        std::fs::remove_dir_all(data).ok();
    }
}

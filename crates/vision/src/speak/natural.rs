//! The natural voices: MOSS-TTS Local, a model of 4.5 billion parameters, in nuzky-speaker, a program of its own
//! (packaging/speaker). It speaks with the voice whose codes it is given, so a voice stays the same from one sentence to
//! the next. Each time it says a text a little differently, and now and then it skips a word, says something else or
//! stops for seconds; so everything it says is listened to, said again when words are missing, and its long pauses are
//! shortened.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;

use super::letters::{Letters, Said as Text};
use super::voices::NATURAL_NEEDS;
use super::{Heard, LEVEL, Listen, PEAK, Piece, Said, Share, written_spans};
use crate::nets::check_cancel;

pub const RATE: u32 = 48_000;
/// What listens takes sound of this rate.
const HEARD_AT: usize = 16_000;
/// How many times it says a piece until every word is there.
const TRIES: u32 = 4;
/// Of the words of a piece, the share that may still be missing after that. With more it is no longer the text.
const MISSING: f32 = 0.34;
/// A text of fewer letters is said after a sentence that is cut off then: alone, "Dobrou chuť!" was lost four times of
/// four.
const SHORT: usize = 40;
const LEAD: [(&str, &str); 2] =
    [("cs", "Tak dobře, poslouchejte, prosím, tohle."), ("en", "All right, please listen to this now.")];
/// The longest pause that stays, in seconds, and what a longer one becomes: after a sentence, after another mark, and
/// between words with none.
const PAUSES: [(f64, f64); 3] = [(0.75, 0.5), (0.5, 0.3), (0.35, 0.15)];
/// Quieter than this share of the voice is a pause.
const QUIET: f32 = 0.06;

/// Why the natural voices do not run on this computer; nothing is downloaded for them then.
pub fn unavailable() -> Option<String> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Some("The natural voices run only on a Mac with Apple silicon so far.".into());
    }
    let memory = memory();
    if memory < NATURAL_NEEDS {
        let gb = memory.div_ceil(1 << 30);
        return Some(format!("The natural voices need a Mac with 16 GB of memory. This one has {gb} GB."));
    }
    program().err().map(|error| {
        log::error!("The natural voices cannot run: {error:#}");
        "The part of Nuzky that runs the natural voices is missing. Install Nuzky again to get it back.".into()
    })
}

#[cfg(target_os = "macos")]
fn memory() -> u64 {
    // For tests of a computer that has less.
    if cfg!(debug_assertions)
        && let Some(gb) = std::env::var("NUZKY_TEST_MEMORY_GB").ok().and_then(|gb| gb.parse::<u64>().ok())
    {
        return gb << 30;
    }
    let mut bytes = 0u64;
    let mut size = size_of::<u64>();
    // SAFETY: the name is NUL-terminated, and `bytes` has the size `size` says, which hw.memsize fills.
    let failed = unsafe {
        libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &mut size, std::ptr::null_mut(), 0)
    };
    if failed == 0 { bytes } else { 0 }
}

#[cfg(not(target_os = "macos"))]
fn memory() -> u64 {
    0
}

/// nuzky-speaker: the installed app's own copy, and for debug builds the one scripts/build-speaker.mjs keeps.
fn program() -> Result<PathBuf> {
    const NAME: &str = "nuzky-speaker";
    if let Some(path) = std::env::var_os("NUZKY_SPEAKER") {
        return Ok(path.into());
    }
    let exe = std::env::current_exe().and_then(dunce::canonicalize).context("finding Nuzky")?;
    let bundled = exe.parent().unwrap_or(Path::new(".")).join("../Frameworks").join(NAME);
    let dev = cfg!(debug_assertions).then(|| {
        let deps = option_env!("NUZKY_DEPS").map(PathBuf::from);
        deps.or_else(|| Some(PathBuf::from(option_env!("HOME")?).join(".cache/nuzky/deps")))
    });
    [Some(bundled), dev.flatten().map(|deps| deps.join("speaker").join(NAME))]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
        .context("nuzky-speaker is missing; a debug build finds it after `node scripts/build-speaker.mjs`")
}

/// Mono sound at `RATE`.
type Sound = Vec<f32>;

#[derive(Deserialize)]
struct Answer {
    error: Option<String>,
    #[serde(default)]
    channels: usize,
    #[serde(default)]
    frames: usize,
}

/// nuzky-speaker with the model in memory. It ends with this value, which gives the memory back.
struct Speaker {
    child: Child,
    requests: ChildStdin,
    answers: Receiver<Result<Sound>>,
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Speaker {
    fn start(model: &Path, cancel: &AtomicBool) -> Result<Self> {
        let mut child = Command::new(program()?)
            .args(["moss_tts_local".as_ref(), model.as_os_str(), "tts".as_ref()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Starting the voice")?;
        let requests = child.stdin.take().context("The voice takes no text")?;
        let mut output = BufReader::new(child.stdout.take().context("The voice gives no sound")?);
        let (send, answers) = channel();
        // Read on a thread of its own, so a stop is heard while the voice speaks.
        std::thread::Builder::new().name("natural-voice".into()).spawn(move || {
            loop {
                let answer = receive(&mut output);
                let over = answer.is_err();
                if send.send(answer).is_err() || over {
                    return;
                }
            }
        })?;
        let speaker = Self { child, requests, answers };
        // It says when the model is loaded, without a sound.
        speaker.answer(cancel)?;
        Ok(speaker)
    }

    fn answer(&self, cancel: &AtomicBool) -> Result<Sound> {
        loop {
            check_cancel(cancel)?;
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => bail!(STOPPED),
            }
        }
    }

    fn say(&mut self, text: &str, language: &str, codes: &str, seed: u32, cancel: &AtomicBool) -> Result<Sound> {
        // 12.5 frames a second, for a text said slowly and with pauses; it babbles on past that.
        let frames = text.chars().count() * 3 / 2 + 50;
        let request = serde_json::json!({"text": text, "language": language, "options": {
            "reference_codes": codes, "seed": seed.to_string(), "max_tokens": frames.to_string(),
        }});
        writeln!(self.requests, "{request}").and_then(|()| self.requests.flush()).map_err(|_| anyhow!(STOPPED))?;
        self.answer(cancel)
    }
}

const STOPPED: &str = "VOICE_STOPPED: The voice stopped before it was done. It needs about 7 GB of free memory: close what you do not need and try again.";

fn receive(output: &mut impl BufRead) -> Result<Sound> {
    let mut line = String::new();
    ensure!(output.read_line(&mut line).unwrap_or(0) > 0, STOPPED);
    let answer: Answer = serde_json::from_str(&line).context("The voice answered something else than sound")?;
    if let Some(error) = answer.error {
        bail!("The voice could not speak: {error}");
    }
    let mut bytes = vec![0; answer.frames * answer.channels * 4];
    output.read_exact(&mut bytes).map_err(|_| anyhow!(STOPPED))?;
    let samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    Ok(samples.chunks_exact(answer.channels.max(1)).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect())
}

/// Something it said, with where its words are.
struct Take {
    sound: Sound,
    words: Vec<Heard>,
    lost: usize,
}

pub(super) fn read(
    pieces: &[Piece],
    language: &'static str,
    codes: &str,
    model: &Path,
    listen: &Listen,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Option<Said>>> {
    let reader = Letters::new(language);
    let lead = LEAD.iter().find(|(known, _)| *known == language).map(|(_, lead)| *lead);
    let long = |text: Text| {
        let letters = text.text.chars().filter(|c| c.is_alphanumeric()).count();
        match lead {
            Some(lead) if (1..SHORT).contains(&letters) => text.after(lead),
            _ => text,
        }
    };
    let texts: Vec<Text> = pieces.iter().map(|piece| long(reader.read(piece.text))).collect();
    // Loading the model takes a while, and nothing says how far it is.
    let mut share = Share::new(pieces, 0.05, 1.0, progress);
    let mut speaker = Speaker::start(model, cancel)?;
    let mut said = Vec::new();
    for (i, text) in texts.into_iter().enumerate() {
        let places = text.places();
        if places.is_empty() {
            said.push(None);
            continue;
        }
        let words: Vec<&str> = places.iter().map(|place| &text.text[place.clone()]).collect();
        // Whether the words of a sentence before the text were said does not matter.
        let first = text.words.iter().find(|range| !range.is_empty()).map_or(0, |range| range.start);
        let mut best: Option<Take> = None;
        for seed in 1..=TRIES {
            let sound = speaker.say(&text.text, language, codes, seed, cancel)?;
            let heard = listen(&words, &slower(&sound))?;
            let own = &heard[first.min(heard.len())..];
            let lost = own.iter().filter(|word| **word == Heard::Lost).count() + more(&sound, own);
            if best.as_ref().is_none_or(|best| lost < best.lost) {
                best = Some(Take { sound, words: heard, lost });
            }
            if lost == 0 {
                break;
            }
            log::info!("The voice lost {lost} of {} words; it says them again", words.len());
        }
        let take = best.context("The voice said nothing")?;
        ensure!(
            take.lost as f32 <= (words.len() - first) as f32 * MISSING,
            "VOICE_LOST: The voice could not say “{}”. Write it in other words, or pick another voice.",
            pieces[i].text.chars().take(80).collect::<String>()
        );
        let ends: Vec<char> = places.iter().map(|place| mark_after(&text.text[place.end..])).collect();
        let (samples, spans) = finished(take, &ends);
        said.push(Some(Said { spans: written_spans(&text, &spans), samples, written: text.written }));
        share.at(i, 1.0);
    }
    Ok(said)
}

/// How many times the voice said something between two words of the text that is not in it.
fn more(sound: &[f32], words: &[Heard]) -> usize {
    /// Shorter than this it is the end of a word or a breath, in steps.
    const LONG: usize = 35;
    let loud = loudness(sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let step = |seconds: f64| (seconds * 100.0) as usize;
    let between = words.windows(2).filter_map(|pair| match pair {
        [Heard::At(_, from), Heard::At(to, _)] => loud.get(step(*from)..step(*to)),
        _ => None,
    });
    between.filter(|gap| gap.iter().filter(|level| **level > voice * QUIET * 2.0).count() > LONG).count()
}

/// The mark between a word and the next one, or a space.
fn mark_after(rest: &str) -> char {
    rest.chars().take_while(|c| !c.is_alphanumeric()).find(|c| !c.is_whitespace()).unwrap_or(' ')
}

/// The sound of `take` at the level of the other pieces with its long pauses shortened, and where each word is in it.
/// `marks` are those after each word.
fn finished(mut take: Take, marks: &[char]) -> (Sound, Vec<(usize, usize)>) {
    level(&mut take.sound);
    let mut spans = placed(&take);
    let loud = loudness(&take.sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let quiet = |step: usize| loud.get(step).is_none_or(|&level| level < voice * QUIET);
    let samples = |seconds: f64| (seconds * f64::from(RATE)) as usize;
    // What hears the words lets the last sound of one go early, so each lasts until the voice falls silent.
    for word in 0..spans.len() {
        let next = spans.get(word + 1).map_or(take.sound.len(), |next| next.0);
        let reach = (spans[word].1 + samples(0.3)).min(next);
        while spans[word].1 + STEP <= reach && !quiet(spans[word].1 / STEP) {
            spans[word].1 += STEP;
        }
    }
    let mut cuts = Vec::new();
    for word in 1..spans.len() {
        let (from, to) = (spans[word - 1].1, spans[word].0);
        let (most, stays) = match marks[word - 1] {
            '.' | '!' | '?' | '…' => PAUSES[0],
            ' ' => PAUSES[2],
            _ => PAUSES[1],
        };
        if to.saturating_sub(from) > samples(most) {
            let stays = samples(stays) / 2;
            cuts.push((from + stays, to - stays));
        }
    }
    let mut sound = Vec::with_capacity(take.sound.len());
    let mut at = 0;
    for &(from, to) in &cuts {
        sound.extend_from_slice(&take.sound[at..from]);
        // Both sides are quiet, and a short crossing keeps even their hiss from clicking.
        let cross = samples(0.01).min(sound.len()).min(from - at);
        let start = sound.len() - cross;
        for i in 0..cross {
            let share = i as f32 / cross as f32;
            sound[start + i] = sound[start + i] * (1.0 - share) + take.sound[to - cross + i] * share;
        }
        at = to;
    }
    sound.extend_from_slice(&take.sound[at..]);
    let moved =
        |sample: usize| sample - cuts.iter().filter(|cut| cut.1 <= sample).map(|cut| cut.1 - cut.0).sum::<usize>();
    (sound, spans.into_iter().map(|(from, to)| (moved(from), moved(to))).collect())
}

/// Every word's place: those not heard share what lies between the ones that were.
fn placed(take: &Take) -> Vec<(usize, usize)> {
    let sample = |seconds: f64| ((seconds * f64::from(RATE)) as usize).min(take.sound.len());
    let mut spans: Vec<Option<(usize, usize)>> = take
        .words
        .iter()
        .map(|word| if let Heard::At(from, to) = word { Some((sample(*from), sample(*to))) } else { None })
        .collect();
    let mut word = 0;
    while word < spans.len() {
        if spans[word].is_some() {
            word += 1;
            continue;
        }
        let end = (word..spans.len()).find(|&i| spans[i].is_some()).unwrap_or(spans.len());
        let from = word.checked_sub(1).and_then(|i| spans[i]).map_or(0, |span| span.1);
        let to = spans.get(end).copied().flatten().map_or(take.sound.len(), |span| span.0).max(from);
        let count = end - word;
        for i in 0..count {
            spans[word + i] = Some((from + (to - from) * i / count, from + (to - from) * (i + 1) / count));
        }
        word = end;
    }
    spans.into_iter().flatten().collect()
}

/// Loudness is measured over this many samples, 10 ms.
const STEP: usize = RATE as usize / 100;

fn loudness(sound: &[f32]) -> Vec<f32> {
    sound.chunks(STEP).map(|part| (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt()).collect()
}

/// Brings the voice to `LEVEL`, as each time it speaks it is a little louder or quieter.
fn level(sound: &mut [f32]) {
    let loud = loudness(sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let heard: Vec<f32> = loud.into_iter().filter(|level| *level > voice * QUIET).collect();
    let peak = sound.iter().fold(0f32, |peak, s| peak.max(s.abs()));
    if heard.is_empty() || peak == 0.0 {
        return;
    }
    let rms = (heard.iter().map(|level| level * level).sum::<f32>() / heard.len() as f32).sqrt();
    let gain = (LEVEL / rms).min(PEAK / peak);
    sound.iter_mut().for_each(|sample| *sample *= gain);
}

/// The sound at the rate of what listens, a third of its own: each sample the mean of three, which is enough for telling
/// words apart.
fn slower(sound: &[f32]) -> Vec<f32> {
    const { assert!(RATE as usize == 3 * HEARD_AT) };
    sound.as_chunks::<3>().0.iter().map(|three| three.iter().sum::<f32>() / 3.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice that stops for seconds in the middle of a sentence would leave a hole in the video, and captions after it
    /// would come late.
    #[test]
    fn a_long_pause_is_shortened_and_the_words_after_it_move_with_the_sound() {
        let tone = |seconds: f64| (0..(seconds * f64::from(RATE)) as usize).map(|i| (i as f32 * 0.05).sin() * 0.3);
        let quiet = |seconds: f64| std::iter::repeat_n(0f32, (seconds * f64::from(RATE)) as usize);
        let sound: Sound = tone(0.5).chain(quiet(4.0)).chain(tone(0.5)).chain(quiet(0.2)).chain(tone(0.5)).collect();
        let words = vec![Heard::At(0.0, 0.45), Heard::At(4.5, 4.9), Heard::Lost, Heard::At(5.2, 5.7)];
        let (sound, spans) = finished(Take { sound, words, lost: 1 }, &['.', ' ', ' ', '.']);
        let at = |sample: usize| sample as f64 / f64::from(RATE);
        assert!((at(sound.len()) - 2.2).abs() < 0.05, "{}", at(sound.len()));
        assert!((at(spans[1].0) - 1.0).abs() < 0.03 && (at(spans[3].0) - 1.7).abs() < 0.03, "{spans:?}");
        assert!(spans.windows(2).all(|pair| pair[0].1 <= pair[1].0), "{spans:?}");
        let start = &sound[spans[1].0 + 200..spans[1].0 + 2_000];
        assert!(start.iter().any(|s| s.abs() > 0.05), "the word is where its span says");
    }
}

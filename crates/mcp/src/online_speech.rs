//! Recognising speech on the user's ElevenLabs account, where this device writes too much of it wrong or takes too long.
//! It gets the sound of the files alone, and only once the user agreed. It charges as soon as it has the sound, so its
//! answers are kept beside the transcripts and nothing is sent twice: not after another model recognised the file since,
//! nor after the user stopped waiting for an answer that came later.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
pub use nuzky_elevenlabs::about;
use nuzky_elevenlabs::{EXCELLENT, PRICES, Recording, Scribed, TokenKind, Told};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::Asset;
use nuzky_engine::speech::Word;
use nuzky_engine::writing;
use nuzky_session::jobs::check_cancel;
use nuzky_session::transcripts::{Record, Segment, TranscriptStore, VERSION};
use serde::{Deserialize, Serialize};

use crate::elevenlabs;
use crate::read_aloud::{remove_if_there, write_whole};
use crate::transcript::ends_sentence;

/// What stands for ElevenLabs where a speech model is named, in requests and in the transcripts it made.
pub const MODEL: &str = "elevenlabs";
/// How sure ElevenLabs has to be of the language it heard, as Whisper has to be.
const SURE: f64 = 0.8;
const SEGMENT_GAP_US: i64 = 1_000_000;

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Choice {
    /// The user was told what is sent and that it is charged, and agreed.
    agreed: bool,
    /// Captions and transcripts are recognised there now.
    on: bool,
}

fn choice_path() -> PathBuf {
    nuzky_session::store::data_dir().join("elevenlabs-speech.json")
}

fn choice() -> Choice {
    std::fs::read(choice_path()).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

/// Whether the user agreed to have speech recognised there and the account is still connected.
pub fn agreed() -> bool {
    choice().agreed && elevenlabs::connected()
}

/// Whether the user has captions and transcripts recognised there.
pub fn on() -> bool {
    choice().on && agreed()
}

/// Keeps that the user agreed and has speech recognised there from now on.
pub fn agree() -> Result<()> {
    ensure!(elevenlabs::connected(), NOT_CONNECTED);
    keep(Choice { agreed: true, on: true })
}

/// Goes on with the models of this device; the user need not agree again to go back.
pub fn turn_off() -> Result<()> {
    keep(Choice { on: false, ..choice() })
}

/// Another account has to be agreed to anew.
pub(crate) fn forget() -> Result<()> {
    Ok(remove_if_there(&choice_path())?)
}

fn keep(now: Choice) -> Result<()> {
    if now == choice() {
        return Ok(());
    }
    write_whole(&choice_path(), &serde_json::to_vec(&now)?)
}

const NOT_CONNECTED: &str = "ELEVENLABS_NOT_CONNECTED: Transcribing with ElevenLabs needs your ElevenLabs API key.";

/// Fails unless the user agreed to have speech recognised there.
pub fn check_agreed() -> Result<()> {
    ensure!(elevenlabs::connected(), NOT_CONNECTED);
    ensure!(choice().agreed, "ELEVENLABS_NOT_AGREED: Choose ElevenLabs for transcribing first.");
    Ok(())
}

/// What ElevenLabs would get of some files, and about what it charges for it in US dollars.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SpeechCost"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cost {
    pub duration_us: i64,
    pub price: f64,
}

/// What recognising `assets` in `language` costs. Files it recognised before, or has now, cost nothing more, nor does one
/// imported twice.
pub fn cost<'a>(store: &TranscriptStore, assets: impl IntoIterator<Item = &'a Asset>, language: &str) -> Cost {
    sum(store, assets, |file| kept(store, file, language).is_none() && !has_it(&answer_path(store, file, language)))
}

/// What of `assets` ElevenLabs has and charges for, while its answer did not come yet.
pub fn awaited<'a>(store: &TranscriptStore, assets: impl IntoIterator<Item = &'a Asset>, language: &str) -> Cost {
    sum(store, assets, |file| has_it(&answer_path(store, file, language)))
}

fn sum<'a>(
    store: &TranscriptStore,
    assets: impl IntoIterator<Item = &'a Asset>,
    counts: impl Fn(&str) -> bool,
) -> Cost {
    let mut seen = HashSet::new();
    let counted = assets
        .into_iter()
        .filter(|asset| store.fingerprint(asset).is_ok_and(|file| counts(&file) && seen.insert(file)));
    let duration_us = counted.map(|asset| asset.duration_us).sum();
    Cost { duration_us, price: duration_us as f64 / 3.6e9 * PRICES.transcript_hour }
}

/// Whether all of the sound this answer is for was sent in a request that still runs.
fn has_it(answer: &Path) -> bool {
    let underway = UNDERWAY.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|path| **path == answer);
    underway && answer.with_extension("sent").exists()
}

/// Whether ElevenLabs says that it gets at most 5 of 100 words wrong in the language.
pub fn excellent(language: &str) -> bool {
    EXCELLENT.contains(&language)
}

/// Whether what `record` says was made by ElevenLabs in the language asked for, so it would only say the same again.
pub fn made(record: &Record, language: &str) -> bool {
    record.model.starts_with(MODEL) && (language == "auto" || language == record.language)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Preparing(f32),
    Sending(f32),
    /// It has the sound, and how long it takes it does not say.
    Waiting,
}

fn answers(store: &TranscriptStore) -> PathBuf {
    store.directory().join(MODEL)
}

fn answer_path(store: &TranscriptStore, file: &str, language: &str) -> PathBuf {
    answers(store).join(format!("{file}-{language}.json"))
}

/// The answer ElevenLabs gave for the file with this fingerprint in `language`, or for "auto" in any.
fn kept(store: &TranscriptStore, file: &str, language: &str) -> Option<Scribed> {
    let read = |path: &Path| Scribed::read(&std::fs::read(path).ok()?).ok();
    if let Some(answer) = read(&answer_path(store, file, language)) {
        return Some(answer);
    }
    if language != "auto" {
        return read(&answer_path(store, file, "auto"))
            .filter(|answer| whisper_code(&answer.language_code) == language);
    }
    let ours = |name: &str| name.starts_with(&format!("{file}-")) && name.ends_with(".json");
    let files = std::fs::read_dir(answers(store)).ok()?.flatten();
    files.filter(|entry| entry.file_name().to_str().is_some_and(ours)).find_map(|entry| read(&entry.path()))
}

/// The files on their way, by where their answer goes, so a second request waits for the first instead of paying too.
static UNDERWAY: Mutex<Vec<Arc<PathBuf>>> = Mutex::new(Vec::new());

struct Underway(Arc<PathBuf>);

impl Underway {
    fn begin(answer: &Path) -> Option<Self> {
        let mut underway = UNDERWAY.lock().unwrap_or_else(PoisonError::into_inner);
        if underway.iter().any(|path| **path == answer) {
            return None;
        }
        let claim = Arc::new(answer.to_owned());
        underway.push(claim.clone());
        Some(Self(claim))
    }
}

impl Drop for Underway {
    fn drop(&mut self) {
        let_go(&self.0);
    }
}

fn let_go(claim: &Arc<PathBuf>) {
    UNDERWAY.lock().unwrap_or_else(PoisonError::into_inner).retain(|path| !Arc::ptr_eq(path, claim));
}

const LOST: &str = "ANSWER_LOST: ElevenLabs got the sound, but its answer never came. It may have charged for it. Trying again sends the sound again and may charge again.";

/// Recognises the whole file in its own time and stores its words, replacing an older record. Whoever calls it made sure
/// that the user agreed.
pub fn recognise(
    store: &TranscriptStore,
    asset: &Asset,
    cache: &Path,
    language: &str,
    cancel: &AtomicBool,
    stage: &mut dyn FnMut(Stage),
) -> Result<Record> {
    nuzky_analysis::check_language(language)?;
    let file = store.fingerprint(asset)?;
    let said = match kept(store, &file, language) {
        Some(said) => said,
        None => ask(store, asset, cache, (&file, language), cancel, stage)?,
    };
    let spoken = whisper_code(&said.language_code);
    let asked = if language == "auto" { spoken } else { language };
    let sure = said.language_probability.unwrap_or_default() >= SURE && spoken != "auto";
    let mut words = words(&said, asset.duration_us);
    if spoken == "zh" {
        words.iter_mut().for_each(|word| word.text = writing::simplified(&word.text));
    }
    if !words.is_empty() {
        nuzky_analysis::follow_to_pauses(&mut words, asset, cache, || cancel.load(Ordering::Relaxed))?;
    }
    let record = Record {
        version: VERSION,
        fingerprint: file,
        duration_us: asset.duration_us,
        model: MODEL.into(),
        language: asked.into(),
        segments: segments(&words),
        words,
        alignment: Some(MODEL.into()),
        heard: sure.then(|| spoken.into()),
        unwritten: Vec::new(),
    };
    check_cancel(cancel)?;
    store.put(asset, &record)?;
    Ok(record)
}

fn ask(
    store: &TranscriptStore,
    asset: &Asset,
    cache: &Path,
    (file, language): (&str, &str),
    cancel: &AtomicBool,
    stage: &mut dyn FnMut(Stage),
) -> Result<Scribed> {
    let labs = elevenlabs::labs();
    ensure!(labs.connected()?, NOT_CONNECTED);
    let answer = answer_path(store, file, language);
    let underway = loop {
        if let Some(underway) = Underway::begin(&answer) {
            break underway;
        }
        stage(Stage::Waiting);
        check_cancel(cancel)?;
        std::thread::sleep(Duration::from_millis(100));
    };
    if let Some(said) = kept(store, file, language) {
        return Ok(said);
    }
    let charged = answer.with_extension("sent");
    if charged.exists() {
        remove_if_there(&charged)?;
        bail!(LOST);
    }
    let folder = cache.join("speech");
    std::fs::create_dir_all(&folder).with_context(|| format!("Creating {}", folder.display()))?;
    let sound = folder.join(format!("{}.flac", new_id()));
    let asked = (language != "auto").then_some(language);
    let all_sent = Arc::new(AtomicBool::new(false));
    let claim = underway.0.clone();
    let sent = nuzky_engine::speech_file::write(cache, asset, &sound, |part| {
        stage(Stage::Preparing(part));
        check_cancel(cancel)
    })
    .and_then(|()| {
        let keeper = Keeper { answer: answer.clone(), charged, all_sent: all_sent.clone(), _underway: underway };
        stage(Stage::Sending(0.0));
        let progress = &mut |percent: u8| {
            stage(if percent < 100 { Stage::Sending(f32::from(percent) / 100.0) } else { Stage::Waiting });
        };
        let duration = Duration::from_micros(asset.duration_us.max(0) as u64);
        labs.transcribe(&Recording { sound: &sound, language: asked, duration }, cancel, progress, keeper)
    });
    std::fs::remove_file(&sound).ok();
    match sent {
        Err(error) if all_sent.load(Ordering::Relaxed) && error.to_string().starts_with("OFFLINE") => {
            remove_if_there(&answer.with_extension("sent")).ok();
            bail!(LOST)
        }
        Err(error) => {
            // A connection that died half way can hold the thread that sends for minutes, though nothing comes of it.
            if !all_sent.load(Ordering::Relaxed) {
                let_go(&claim);
            }
            Err(error)
        }
        Ok(bytes) => Scribed::read(&bytes),
    }
}

/// Keeps the answer that was paid for, also when the user stopped waiting for it.
struct Keeper {
    answer: PathBuf,
    /// There while all of the sound was sent and its answer did not come yet.
    charged: PathBuf,
    all_sent: Arc<AtomicBool>,
    _underway: Underway,
}

impl Told for Keeper {
    fn all_sent(&mut self) {
        self.all_sent.store(true, Ordering::Relaxed);
        write_whole(&self.charged, b"").inspect_err(|e| log::warn!("Marking the sound as sent: {e:#}")).ok();
    }

    fn answered(&mut self, answer: &Result<Vec<u8>>) {
        let lost = match answer {
            Ok(bytes) => write_whole(&self.answer, bytes).inspect_err(|e| log::warn!("Keeping it: {e:#}")).is_err(),
            Err(error) => error.to_string().starts_with("OFFLINE"),
        };
        if !lost {
            remove_if_there(&self.charged).ok();
        }
    }
}

fn words(said: &Scribed, duration_us: i64) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut apart = true;
    for token in &said.words {
        match token.kind {
            TokenKind::Word => {}
            TokenKind::Spacing => {
                apart = true;
                continue;
            }
            TokenKind::Other => continue,
        }
        let text = token.text.trim();
        let beside = std::mem::replace(&mut apart, false);
        if !text.contains(char::is_alphanumeric) {
            if let Some(last) = words.last_mut().filter(|_| !beside) {
                last.text.push_str(text);
            }
            continue;
        }
        let before = words.last().map_or(0, |word| word.end_us);
        let us = |seconds: Option<f64>| seconds.filter(|s| s.is_finite()).map(|s| (s * 1e6).round() as i64);
        let start_us = us(token.start).unwrap_or(before).clamp(before.min(duration_us), duration_us);
        let end_us = us(token.end).unwrap_or(start_us).clamp(start_us, duration_us);
        let probability = token.logprob.unwrap_or_default().exp().clamp(0.0, 1.0) as f32;
        words.push(Word { start_us, end_us, text: text.to_owned(), probability });
    }
    let beside = |a: &Word, b: &Word| !writing::spaced(&a.text, &b.text) && b.start_us - a.end_us < SEGMENT_GAP_US;
    words.chunk_by(beside).flat_map(phrases).collect()
}

/// `words` said right after each other, as the phrases they make where their writing has no spaces.
fn phrases(words: &[Word]) -> Vec<Word> {
    let text: String = words.iter().map(|word| word.text.as_str()).collect();
    let ends = writing::phrase_ends(&text);
    if ends.is_empty() && words.len() == 1 {
        return words.to_vec();
    }
    let probability = words.iter().map(|word| word.probability).sum::<f32>() / words.len() as f32;
    // A word that reaches into the next phrase is shared by its length.
    let time = |at: usize, ends: bool| {
        let mut before = 0;
        for word in words {
            let long = word.text.len();
            if at < before + long || ends && at == before + long {
                let part = (at - before) as f64 / long as f64;
                return word.start_us + ((word.end_us - word.start_us) as f64 * part).round() as i64;
            }
            before += long;
        }
        words[words.len() - 1].end_us
    };
    let mut from = 0;
    let phrase = |end: usize| {
        let start = std::mem::replace(&mut from, end);
        Word { start_us: time(start, false), end_us: time(end, true), text: text[start..end].to_owned(), probability }
    };
    ends.into_iter().chain([text.len()]).map(phrase).collect()
}

fn segments(words: &[Word]) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut open = false;
    for word in words {
        match segments.last_mut().filter(|last| open && word.start_us - last.end_us < SEGMENT_GAP_US) {
            Some(last) => {
                last.end_us = word.end_us;
                last.text = writing::join([&last.text, &word.text]);
            }
            None => {
                segments.push(Segment { start_us: word.start_us, end_us: word.end_us, text: word.text.clone() });
            }
        }
        open = !ends_sentence(&word.text);
    }
    segments
}

/// The languages Whisper knows by the code of three letters ElevenLabs may name them with.
const THREE_LETTERS: &str = "afr af amh am ara ar asm as aze az bak ba bel be ben bn bod bo bos bs bre br bul bg cat ca \
    ces cs cym cy dan da deu de ell el eng en est et eus eu fao fo fas fa fil tl fin fi fra fr glg gl guj gu hat ht hau \
    ha haw haw heb he hin hi hrv hr hun hu hye hy ind id isl is ita it jav jw jpn ja kan kn kat ka kaz kk khm km kor ko \
    lao lo lat la lav lv lin ln lit lt ltz lb mal ml mar mr mkd mk mlg mg mlt mt mon mn mri mi msa ms mya my nep ne nld \
    nl nno nn nor no oci oc pan pa pol pl por pt pus ps ron ro rus ru san sa sin si slk sk slv sl sna sn snd sd som so \
    spa es sqi sq srp sr sun su swa sw swe sv tam ta tat tt tel te tgk tg tgl tl tha th tuk tk tur tr ukr uk urd ur uzb \
    uz vie vi yid yi yor yo yue yue zho zh cmn zh";

/// Whisper's code of the language ElevenLabs calls `code`; "auto" for one Whisper does not know, as without speech.
fn whisper_code(code: &str) -> &str {
    let code = code.split(['-', '_']).next().unwrap_or(code);
    let mut pairs = THREE_LETTERS.split_whitespace();
    while let (Some(three), Some(whisper)) = (pairs.next(), pairs.next()) {
        if three == code || whisper == code {
            return whisper;
        }
    }
    "auto"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_becomes_whole_words_with_their_fillers_in_their_time() {
        let answer = serde_json::json!({"language_code": "ces", "language_probability": 0.98, "text": "", "words": [
            {"text": "Ehm,", "type": "word", "start": 0.5, "end": 0.9, "logprob": -0.1},
            {"text": " ", "type": "spacing", "start": 0.9, "end": 1.0, "logprob": 0.0},
            {"text": "ahoj", "type": "word", "start": 1.0, "end": 1.4, "logprob": 0.0},
            {"text": ".", "type": "word", "start": 1.4, "end": 1.4, "logprob": 0.0},
            {"text": "(laughs)", "type": "audio_event", "start": 1.5, "end": 2.0, "logprob": 0.0},
            {"text": " ", "type": "spacing", "start": null, "end": null, "logprob": 0.0},
            {"text": "Jdem", "type": "word", "start": 3.0, "end": 99.0, "logprob": -2.0}]});
        let said = Scribed::read(answer.to_string().as_bytes()).unwrap();
        let words = words(&said, 4_000_000);
        let read: Vec<_> = words.iter().map(|w| (w.text.as_str(), w.start_us, w.end_us)).collect();
        assert_eq!(read, [("Ehm,", 500_000, 900_000), ("ahoj.", 1_000_000, 1_400_000), ("Jdem", 3_000_000, 4_000_000)]);
        assert!(words[2].probability < 0.2);
        let segments: Vec<_> = segments(&words).into_iter().map(|s| s.text).collect();
        assert_eq!(segments, ["Ehm, ahoj.", "Jdem"]);
        assert_eq!(["ces", "cs", "pt-BR", "eng", "xxx"].map(whisper_code), ["cs", "cs", "pt", "en", "auto"]);
    }
}

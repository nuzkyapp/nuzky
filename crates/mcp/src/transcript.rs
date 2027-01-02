use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::{
    AudioSource, CaptionGrouping, HESITATION_US, Language, Spoken, Wrap, capitalised, finishes, group_words,
};
use nuzky_engine::writing;
use nuzky_engine::{
    Project,
    audio::prepared_peaks,
    edit::{
        CaptionPreset, EditCmd, SpeechCutRange, TimeRange, TransformPatch, caption_layout, merge_ranges, refused,
        stays_in_place,
    },
    effects::source_time,
    model::{
        Asset, CaptionWord, Clip, ClipContent, CutKind, MAX_CORRECTION_CHARS, SpeechCut, Track, TrackKind,
        WordCorrection, draws_by_language, spoken_word, word_ranges,
    },
    retime::Retime,
    speech::{ByMiddle, TimelineWord, Word, is_heard, map_words},
};
use nuzky_session::{
    jobs::check_cancel,
    transcripts::{Record, Segment, TranscriptStore, VERSION},
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::model_download::{self, Integrity, huggingface};
use nuzky_analysis::{VAD_MODEL, models_dir};

/// A caption model: its id, its name and its file.
pub type SpeechModelFile = (&'static str, &'static str, Integrity<'static>);

const TURBO: SpeechModelFile = (
    "large-v3-turbo-q5_0",
    "Most accurate",
    Integrity { size: 574_041_195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2" },
);

/// The caption models, quickest first and most accurate last.
// File sizes and SHA-256 LFS object IDs from the publishers' Hugging Face repositories, checked 2026-10-06:
// https://huggingface.co/api/models/ggerganov/whisper.cpp/tree/main
// https://huggingface.co/api/models/ggml-org/whisper-vad/tree/main
pub const MODELS: &[SpeechModelFile] = &[
    (
        "small",
        "Balanced",
        Integrity { size: 487_601_967, sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b" },
    ),
    TURBO,
];
/// Those of a phone without the memory for the others: Balanced in 8 bits takes about half of it.
pub const LIGHT_MODELS: &[SpeechModelFile] = &[
    (
        "small-q8_0",
        "Balanced",
        Integrity { size: 264_464_607, sha256: "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f" },
    ),
    TURBO,
];
pub const VAD_INTEGRITY: Integrity =
    Integrity { size: 885_098, sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf" };

pub fn model_path(id: &str) -> PathBuf {
    models_dir().join(format!("ggml-{id}.bin"))
}

/// What is left to download of the model at `path`, in bytes. One downloaded to its last byte but not checked yet, as
/// when Stop came just then, still lacks something, so the download goes on and checks it.
pub fn missing_model_bytes(path: &Path, size: u64) -> u64 {
    if std::fs::metadata(path).is_ok_and(|file| file.is_file() && file.len() == size) {
        return 0;
    }
    let mut part = path.as_os_str().to_os_string();
    part.push(".part");
    let fetched =
        std::fs::metadata(part).ok().filter(|file| file.is_file() && file.len() <= size).map_or(0, |file| file.len());
    (size - fetched).max(1)
}

/// Downloads speech model `id` and the voice activity detector when they are missing, each checked against its
/// pinned SHA-256; skipping non-speech stops Whisper from inventing captions over music and silence.
pub fn download_speech(
    id: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32, &'static str),
) -> anyhow::Result<(PathBuf, PathBuf)> {
    let integrity = crate::speech_models::file(id).context("Unknown speech model")?;
    let url = huggingface(&format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{id}.bin"));
    let model = model_download::download(&url, &model_path(id), integrity, cancel, |value| {
        progress(value, "Downloading speech model")
    })
    .map_err(|error| download_failed(error, "speech model"))?;
    let url = huggingface(&format!("https://huggingface.co/ggml-org/whisper-vad/resolve/main/{VAD_MODEL}"));
    let vad = model_download::download(&url, &models_dir().join(VAD_MODEL), VAD_INTEGRITY, cancel, |value| {
        progress(value, "Downloading voice detector")
    })
    .map_err(|error| download_failed(error, "speech model"))?;
    Ok((model, vad))
}

/// A download that failed without saying why in a code (`CANCELLED`, `MODEL_INVALID`…) reads as one the person can
/// act on: the connection or the disk.
pub fn download_failed(error: anyhow::Error, what: &str) -> anyhow::Error {
    let text = error.to_string();
    let code = text
        .split_once(':')
        .is_some_and(|(code, _)| code.len() > 3 && code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'));
    if code { error } else { error.context(format!("DOWNLOAD_FAILED: {what}")) }
}

pub const BEFORE_WORD_US: i64 = 80_000;
pub const AFTER_WORD_US: i64 = 120_000;
pub(crate) const SENTENCE_GAP_US: i64 = 600_000;
const PAUSE_GAP_US: i64 = 300_000;
pub const DEFAULT_PAUSE_US: i64 = 300_000;
/// Shortening a pause between two words of one clip makes the picture jump, so agents and reels
/// shorten one only when that takes out at least this much silence.
pub const MIN_PAUSE_CUT_US: i64 = 250_000;

/// The silence an agent's cut keeps after the last word of the video, so what it ends on can be seen.
const END_US: i64 = 1_000_000;
/// The same before a picture that follows the speech, such as an end card.
const RING_US: i64 = 350_000;
/// A picture longer than the speech by no more than this does not follow it.
const FRAME_US: i64 = 50_000;

/// Pauses longer than `keep_us` lose their middle down to it, except a pause between two words of
/// one clip that would lose less than `min_cut_us`. A pause after a word that ends a sentence keeps
/// up to `sentence_us`, when that is longer.
#[derive(Clone, Copy, Debug)]
pub struct PauseCut {
    pub keep_us: i64,
    pub min_cut_us: i64,
    pub sentence_us: i64,
    /// Around `keep_us`, each pause keeps what its place in the sentence asks for (`pacing::keep_us`).
    pub by_meaning: bool,
    /// The video ends `END_US` after its last word rather than right behind it, or `RING_US` when more follows the speech.
    pub rings_out: bool,
}

impl PauseCut {
    /// Every pause longer than `keep_us`, as the transcript tab shortens them.
    pub fn every(keep_us: i64) -> Self {
        Self { keep_us, min_cut_us: 0, sentence_us: keep_us, by_meaning: false, rings_out: false }
    }

    /// The pauses worth a jump cut, as agents and reels shorten them.
    pub fn worth_a_cut(keep_us: i64) -> Self {
        Self { min_cut_us: MIN_PAUSE_CUT_US, ..Self::every(keep_us) }
    }

    /// What stays of the pause after word `a`.
    fn keep(&self, words: &[TimelineWord], a: usize) -> i64 {
        if self.by_meaning {
            crate::pacing::keep_us(words, a, self.keep_us)
        } else if ends_sentence(&words[a].text) {
            self.keep_us.max(self.sentence_us)
        } else {
            self.keep_us
        }
    }
}

/// How tight the Transcript panel cuts, as its slider from Natural to Aggressive sets it: the pause length, the
/// silence a pause after a sentence keeps, and the silence kept before and after a word next to a cut.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tightness {
    pub pause_us: i64,
    pub sentence_pause_us: i64,
    pub before_word_us: i64,
    pub after_word_us: i64,
}

impl Tightness {
    /// Pauses shortened to `pause_us` with the margins every cut keeps by default.
    pub const fn pauses(pause_us: i64) -> Self {
        Self { pause_us, sentence_pause_us: pause_us, before_word_us: BEFORE_WORD_US, after_word_us: AFTER_WORD_US }
    }

    pub fn pause_cut(&self) -> PauseCut {
        PauseCut { sentence_us: self.sentence_pause_us, ..PauseCut::every(self.pause_us) }
    }

    pub fn margins(&self) -> [i64; 2] {
        [self.before_word_us, self.after_word_us]
    }

    /// A shortened pause keeps half of itself on each side of its cut, so a kept half counts as a sliver too.
    fn sliver_us(&self) -> i64 {
        let longest = self.pause_us.max(self.sentence_pause_us);
        SLIVER_US.max(longest - longest / 2 + 1)
    }
}

/// The slider's steps, Natural first. The middle one cuts as the panel always did; the ones before it keep breaths and
/// a longer pause after each sentence, the ones after it cut closer to the words.
pub const CUT_LEVELS: [Tightness; 5] = [
    Tightness { pause_us: 800_000, sentence_pause_us: 1_200_000, before_word_us: 150_000, after_word_us: 250_000 },
    Tightness { pause_us: 600_000, sentence_pause_us: 900_000, before_word_us: 110_000, after_word_us: 180_000 },
    Tightness::pauses(500_000),
    Tightness { pause_us: 300_000, sentence_pause_us: 300_000, before_word_us: 60_000, after_word_us: 90_000 },
    Tightness { pause_us: 200_000, sentence_pause_us: 200_000, before_word_us: 40_000, after_word_us: 60_000 },
];
pub const DEFAULT_CUT_LEVEL: u8 = 3;

/// Step `level` of the slider, 1 (Natural) to 5 (Aggressive).
pub fn cut_level(level: u8) -> Result<Tightness> {
    level
        .checked_sub(1)
        .and_then(|i| CUT_LEVELS.get(usize::from(i)))
        .copied()
        .context("INVALID_CUT_LEVEL: level is 1 (natural) to 5 (aggressive)")
}

/// The word closes a sentence: it ends in . ! ? or …, perhaps inside quotes or brackets.
pub(crate) fn ends_sentence(text: &str) -> bool {
    nuzky_engine::writing::ends_sentence(text)
}

pub fn models(model: &str) -> Result<(PathBuf, PathBuf)> {
    let direct = PathBuf::from(model);
    let path = if direct.is_absolute() {
        direct
    } else {
        ensure!(
            !model.contains(['/', '\\']) && !model.contains(".."),
            "MODEL_MISSING: use an installed name or absolute path"
        );
        nuzky_analysis::models_dir().join(format!("ggml-{model}.bin"))
    };
    ensure!(
        path.is_file(),
        "MODEL_MISSING: {} is not installed. {INSTALL_IN_APP} Or pass the absolute path of a local Whisper model; no media is uploaded.",
        path.display()
    );
    let vad = path.parent().context("Model has no parent directory")?.join(VAD_MODEL);
    ensure!(vad.is_file(), "MODEL_MISSING: voice detector {} is not installed. {INSTALL_IN_APP}", vad.display());
    Ok((path, vad))
}

const INSTALL_IN_APP: &str = "Tell the user to open Nuzky and transcribe a video once in the Transcript tab, which downloads the speech model, or to run `nuzky speech-models download` with a model of `nuzky speech-models`, then call transcribe again without model.";

/// The model to recognise `language`, else the spoken language the user picked, with when none is named. It may still have
/// to be downloaded.
pub fn best_model(language: Option<&str>) -> &'static str {
    let picked = language.is_none().then(crate::speech_models::picked_language).flatten();
    let language = language.or(picked.as_deref()).unwrap_or("auto");
    crate::speech_models::ready(language).unwrap_or_else(|| crate::speech_models::recommended(language))
}

type AskForModel =
    dyn Fn(&str, &dyn Fn() -> bool, &AtomicBool, &nuzky_session::jobs::Progress) -> Result<()> + Send + Sync;
type Watch = dyn Fn(&str) -> Box<dyn std::any::Any> + Send + Sync;
static WATCH: std::sync::OnceLock<Box<Watch>> = std::sync::OnceLock::new();

/// Has `watch` called with the model as each recognition starts; what it gives is dropped when that one ends.
pub fn watch_recognition_with(watch: impl Fn(&str) -> Box<dyn std::any::Any> + Send + Sync + 'static) {
    WATCH.set(Box::new(watch)).ok();
}

static ASK_FOR_MODEL: std::sync::OnceLock<Box<AskForModel>> = std::sync::OnceLock::new();

/// Whether the transcript `record` of `asset` stays: the same model hears the same words in `language`, unless the names
/// it is given changed since or the word timing model has yet to measure them. A transcript by another model stays too
/// unless that model was `named`, so changing the model in Settings changes no transcript by itself.
pub(crate) fn same_again(
    store: &TranscriptStore,
    asset: &Asset,
    record: &Record,
    named: Option<&str>,
    language: &str,
) -> bool {
    let measured = record.alignment.is_some() || nuzky_analysis::align_model(&record.language).is_none();
    let names_since = crate::glossary::changed_at().zip(store.stored_at(asset)).is_some_and(|(names, at)| names > at);
    named.is_none_or(|model| record.model == model)
        && (language == record.language || language == "auto" && record.mistaken_for().is_none())
        && measured
        && !names_since
}

pub(crate) const SAME_AGAIN: &str = "These files already have a transcript in this language, and the same model would give the same words and times, so nothing ran; read get_transcript. Correct a misheard word with correct_words. When a word's time looks off at a cut, hear it with get_waveform and move the edge with trimClip to a quiet_point. Naming another model or language recognises them anew; pass again: true only when the user asks for it.";

/// How the app gets the speech model an agent's transcription in a language needs: it asks the user and downloads it when
/// they agree, blocking until it is installed, as the given check says, and fails with what the agent should do when they do not. Without it,
/// as in a headless bridge where nobody can be asked, `transcribe` answers MODEL_MISSING.
pub fn ask_for_model_with(
    ask: impl Fn(&str, &dyn Fn() -> bool, &AtomicBool, &nuzky_session::jobs::Progress) -> Result<()> + Send + Sync + 'static,
) {
    let _ = ASK_FOR_MODEL.set(Box::new(ask));
}

pub(crate) fn ask_for_model() -> Option<&'static AskForModel> {
    ASK_FOR_MODEL.get().map(|ask| &**ask)
}

/// What recognition is doing, for its job's progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage<'a> {
    /// Another recognition holds the slot.
    Waiting,
    Recognising(f32),
    /// The words just recognised, in the file's order; their times are still Whisper's estimates.
    Heard(&'a [Word]),
    /// The word timing model of the recognised language is downloading, 0..1.
    DownloadingAligner(f32),
    /// Measuring word times in the sound.
    Aligning(f32),
}

/// Where the word timing model of the recognised language comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Timing {
    /// Downloaded on first use.
    #[default]
    Download,
    /// Only used when it is installed already, as over mobile data.
    Installed,
    /// Not used.
    Off,
}

/// Recognises the whole file in its own time and stores its words, replacing an older record.
/// Word times are measured with the word timing model of the recognised language, had as `timing`
/// says; without it, offline, or when it fails, they are Whisper's estimates aligned to pauses.
/// With `language` "auto" it is the one heard in the file, or the computer's when that is not clear, and a `model` that
/// writes nonsense in the one heard is refused (`speech_models::suits`) unless `any_model`.
#[allow(clippy::too_many_arguments)]
pub fn recognise(
    store: &TranscriptStore,
    asset: &Asset,
    cache: &Path,
    model: &str,
    (model_path, vad): &(PathBuf, PathBuf),
    language: &str,
    any_model: bool,
    timing: Timing,
    cancel: &AtomicBool,
    stage: impl FnMut(Stage),
) -> Result<Record> {
    let source = |language: &str, stage: &mut dyn FnMut(Stage)| {
        let Some(model) = nuzky_analysis::align_model(language) else { return Ok(None) };
        let aligner = match timing {
            Timing::Download => aligner(model, &nuzky_analysis::models_dir(), cancel, stage)?,
            Timing::Installed => installed_aligner(model, cancel),
            Timing::Off => None,
        };
        Ok(aligner.map(|aligner| (aligner, model)))
    };
    // Measured on a Mac, where Whisper waits for the GPU and leaves the cores idle; elsewhere recognition may run on the
    // CPU, and a phone would hold a second word timing model in memory.
    let hear_early = timing != Timing::Off && cfg!(target_os = "macos") && nuzky_analysis::use_gpu();
    if !any_model && crate::speech_models::poor(model, language) {
        crate::speech_models::check_memory(language)?;
    }
    let _watch = WATCH.get().map(|watch| watch(model));
    let accept = |heard: &str| if any_model { Ok(()) } else { crate::speech_models::suits(model, heard) };
    let spoken = Spoken { language, likely: crate::speech_models::computer_language(), accept: &accept };
    recognise_with(store, asset, cache, model, (model_path, vad), spoken, cancel, stage, &source, hear_early)
}

/// The words of `sound`, mono at 16 kHz, as `model` hears them. They are kept nowhere. `waiting`
/// hears whether another recognition has to end first.
pub fn words_said(
    model: &str,
    sound: &[f32],
    language: &str,
    cancel: &AtomicBool,
    mut waiting: impl FnMut(bool),
) -> Result<Vec<Word>> {
    let (model, vad) = models(model)?;
    let _slot = recognition_slot(&nuzky_analysis::models_dir().join(".recognition.lock"), cancel, &mut waiting)?;
    let source = AudioSource::Samples(sound);
    let stopped = || cancel.load(Ordering::Relaxed);
    let (heard, _) =
        nuzky_analysis::transcribe_by_region(source, &model, &vad, language, &[], stopped, |_| {}, |_, _| {})?;
    Ok(heard.words)
}

type AlignerSource<'a> = dyn Fn(&str, &mut dyn FnMut(Stage)) -> Result<Option<(nuzky_analysis::Aligner, &'static nuzky_analysis::AlignModel)>>
    + 'a;

/// [`recognise`] with the word timing model for the recognised language from `aligner`. With `hear_early`, the word
/// timing model, when it is here already, hears each region's words while Whisper recognises the next on the GPU.
#[allow(clippy::too_many_arguments)]
fn recognise_with(
    store: &TranscriptStore,
    asset: &Asset,
    cache: &Path,
    model: &str,
    (model_path, vad): (&PathBuf, &PathBuf),
    spoken: Spoken<'_>,
    cancel: &AtomicBool,
    stage: impl FnMut(Stage),
    aligner: &AlignerSource<'_>,
    hear_early: bool,
) -> Result<Record> {
    let told = std::cell::RefCell::new(stage);
    let stage = |at: Stage| told.borrow_mut()(at);
    let _slot = recognition_slot(&nuzky_analysis::models_dir().join(".recognition.lock"), cancel, |waiting| {
        stage(if waiting { Stage::Waiting } else { Stage::Recognising(0.0) })
    })?;
    let fingerprint = store.fingerprint(asset)?;
    // A names file that cannot be read leaves recognition as it was without names; Settings shows why.
    let names = crate::glossary::list().unwrap_or_else(|error| {
        log::warn!("Recognising without your names: {error:#}");
        Vec::new()
    });
    let early = nuzky_analysis::Heard::default();
    let recognised_all = AtomicBool::new(false);
    let (recognised, early_model) = std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        let (early, recognised_all) = (&early, &recognised_all);
        let hearer = hear_early.then(|| {
            scope.spawn(move || {
                // Once recognition ends, measuring hears what is left on all cores; a stop ends recognition first.
                let stop = || cancel.load(Ordering::Relaxed) || recognised_all.load(Ordering::Relaxed);
                let load = |model| installed_aligner(model, recognised_all);
                nuzky_analysis::hear_while_recognising(receive, asset, cache, &load, early, &stop)
            })
        });
        let mut shown = 0;
        let recognised = nuzky_analysis::transcribe_by_region(
            AudioSource::Asset { asset, cache },
            model_path,
            vad,
            spoken,
            &names,
            || cancel.load(Ordering::Relaxed),
            |part| stage(Stage::Recognising(part)),
            |so_far, more| {
                stage(Stage::Heard(&so_far.words[shown..]));
                shown = so_far.words.len();
                // After the last region nothing goes on beside the word timing model.
                if more {
                    drop(send.send(so_far.clone()));
                }
            },
        );
        recognised_all.store(true, Ordering::Relaxed);
        drop(send);
        (recognised, hearer.and_then(|hearer| hearer.join().ok()).flatten())
    });
    let (mut result, regions) = recognised?;
    check_cancel(cancel)?;
    let aligner = aligner(&result.language, &mut { stage })?;
    let early =
        early_model.filter(|heard| aligner.as_ref().is_some_and(|(_, model)| model.id == heard.id)).map(|_| &early);
    stage(Stage::Aligning(0.0));
    let measured = measure(
        &mut result,
        &regions,
        asset,
        cache,
        aligner.as_ref().map(|(a, _)| a),
        early,
        model_path,
        &names,
        cancel,
        &mut |part| stage(Stage::Aligning(part)),
    )?;
    // A stop asked for while the words were being refined still keeps nothing.
    check_cancel(cancel)?;
    let record = Record {
        version: VERSION,
        fingerprint,
        duration_us: asset.duration_us,
        model: model.into(),
        language: result.language,
        words: result.words,
        segments: result
            .segments
            .into_iter()
            .map(|s| Segment { start_us: s.start_us, end_us: s.end_us, text: s.text })
            .collect(),
        alignment: aligner.filter(|_| measured).map(|(_, m)| m.id.to_owned()),
        heard: result.heard,
        unwritten: result
            .unwritten
            .iter()
            .map(|range| TimeRange { start_us: range.start_us, end_us: range.end_us })
            .collect(),
    };
    store.put(asset, &record)?;
    Ok(record)
}

/// The word timing `model` when it is installed and intact already, as `aligner` checks it, without downloading it.
/// Checking it stops once `stop` is set.
fn installed_aligner(model: &nuzky_analysis::AlignModel, stop: &AtomicBool) -> Option<nuzky_analysis::Aligner> {
    let path = nuzky_analysis::models_dir().join(model.file);
    let integrity = Integrity { size: model.size, sha256: model.sha256 };
    if !model_download::installed(&path, integrity, stop).unwrap_or(false) {
        return None;
    }
    std::panic::catch_unwind(|| nuzky_analysis::Aligner::load(&path)).ok()?.ok()
}

/// The word timing `model` in `dir`, downloaded if it is missing. None when it cannot be had:
/// recognition then goes on as before, only a stop ends it.
fn aligner(
    model: &nuzky_analysis::AlignModel,
    dir: &Path,
    cancel: &AtomicBool,
    stage: &mut dyn FnMut(Stage),
) -> Result<Option<nuzky_analysis::Aligner>> {
    let integrity = crate::model_download::Integrity { size: model.size, sha256: model.sha256 };
    let url = crate::model_download::huggingface(model.url);
    let loaded = crate::model_download::download(&url, &dir.join(model.file), integrity, cancel, |done| {
        stage(Stage::DownloadingAligner(done))
    })
    .and_then(|path| {
        std::panic::catch_unwind(|| nuzky_analysis::Aligner::load(&path))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the word timing model crashed while loading")))
    });
    match loaded {
        Ok(aligner) => Ok(Some(aligner)),
        Err(error) => {
            check_cancel(cancel)?;
            log::warn!("Word times stay Whisper's estimates: {error:#}");
            Ok(None)
        }
    }
}

/// Measures a fresh transcript in the sound, with `aligner` when there is one; true when it measured any word.
/// A failing model leaves Whisper's estimates aligned to pauses; only a stop ends recognition.
#[allow(clippy::too_many_arguments)]
fn measure(
    transcript: &mut nuzky_analysis::Transcript,
    regions: &[(usize, usize)],
    asset: &Asset,
    cache: &Path,
    aligner: Option<&nuzky_analysis::Aligner>,
    early: Option<&nuzky_analysis::Heard>,
    model: &Path,
    names: &[String],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<bool> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    if let Some(aligner) = aligner {
        let mut measured = transcript.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            nuzky_analysis::align_transcript(
                &mut measured,
                regions,
                asset,
                cache,
                aligner,
                early,
                model,
                names,
                &cancelled,
                &mut *progress,
            )
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the word timing model crashed")));
        match result {
            Ok(any) => {
                *transcript = measured;
                return Ok(any);
            }
            Err(error) => {
                check_cancel(cancel)?;
                log::warn!("Word times stay Whisper's estimates: {error:#}");
            }
        }
    }
    nuzky_analysis::align_to_sound(&mut transcript.words, asset, cache, None, cancelled, progress)?;
    Ok(false)
}

/// One speech recognition at a time on this computer: the app and agents, attached or headless,
/// would otherwise each load a Whisper model. Later ones wait and stay cancellable. The slot is
/// best effort; recognition still runs when the lock file cannot be opened.
pub(crate) fn recognition_slot(
    path: &Path,
    cancel: &AtomicBool,
    mut waiting: impl FnMut(bool),
) -> Result<Option<File>> {
    let lock = path
        .parent()
        .map(std::fs::create_dir_all)
        .transpose()
        .and_then(|_| OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path));
    let Ok(lock) = lock else { return Ok(None) };
    let mut waited = false;
    loop {
        check_cancel(cancel)?;
        match lock.try_lock() {
            Ok(()) => {
                if waited {
                    waiting(false);
                }
                return Ok(Some(lock));
            }
            Err(TryLockError::WouldBlock) => {
                if !std::mem::replace(&mut waited, true) {
                    waiting(true);
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(TryLockError::Error(_)) => return Ok(None),
        }
    }
}

pub fn heard_assets(project: &Project) -> HashSet<String> {
    heard_assets_in(project, &[TimeRange { start_us: 0, end_us: i64::MAX }])
}

/// Why the words of a heard file do not show.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UnavailableKind {
    /// The file is gone from where the project has it; relinking it brings its words back.
    Missing,
    /// The file or its stored transcript is there but cannot be read.
    Unreadable,
    /// The project corrected words of the file, but no transcript on this computer matches the file as it is now:
    /// it changed since it was transcribed, or the project comes from another computer.
    Changed,
}

/// A heard file whose words do not show. Its stored transcript and the project's corrections of it stay, and show
/// again once the file reads as it did when it was transcribed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnavailableTranscript {
    pub asset_id: String,
    pub kind: UnavailableKind,
    /// What happened, in one sentence for the person.
    pub reason: String,
}

impl UnavailableTranscript {
    fn unreadable(asset: &Asset, error: &anyhow::Error) -> Self {
        let name = &asset.name;
        let gone = std::fs::metadata(&asset.path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let why = error.root_cause();
        let (kind, reason) = if gone {
            (
                UnavailableKind::Missing,
                format!("{name} is missing, so its words don't show. Relink it to bring them back."),
            )
        } else if error.to_string().starts_with("MEDIA_") {
            (UnavailableKind::Unreadable, format!("Nuzky can't read {name}, so its words don't show: {why}"))
        } else {
            (
                UnavailableKind::Unreadable,
                format!("The transcript of {name} can't be read, so its words don't show: {why}"),
            )
        };
        Self { asset_id: asset.id.clone(), kind, reason }
    }

    fn changed(asset: &Asset, corrections: usize) -> Self {
        let corrected =
            if corrections == 1 { "1 corrected word".into() } else { format!("{corrections} corrected words") };
        Self {
            asset_id: asset.id.clone(),
            kind: UnavailableKind::Changed,
            reason: format!(
                "No transcript on this computer matches {} as it is now, so its words and {corrected} don't show.",
                asset.name
            ),
        }
    }
}

/// Silence in the file after which a finished sentence is not gone on with, though recognition wrote on in small letters,
/// as it does after a slip or when someone else answers.
const NEW_SENTENCE_PAUSE_US: i64 = 500_000;

#[derive(Default)]
pub struct Derived {
    /// The words of each heard file, as the project's corrections read them.
    pub sources: HashMap<String, Vec<Word>>,
    pub words: Vec<TimelineWord>,
    /// Heard files without words, those of `unavailable` included.
    pub untranscribed: Vec<String>,
    pub unavailable: Vec<UnavailableTranscript>,
    /// What corrected words were recognised as, by asset, start in the file and corrected text.
    pub originals: HashMap<(String, i64, String), String>,
    /// The language recognised in each heard file.
    pub languages: HashMap<String, String>,
    /// Where words are heard in each heard file that its transcript lacks, in its own time.
    pub unwritten: HashMap<String, Vec<TimeRange>>,
    /// Some heard file's word times are recognition's estimates, not measured in its sound.
    pub estimated: bool,
    pub(crate) retakes: std::sync::OnceLock<nuzky_analysis::Retakes>,
}

impl Derived {
    /// The recognised words of `sources` with the project's corrections, placed on its timeline.
    /// A correction applies to the word with its start and recognised text only, never to
    /// another word, and is matched against what was recognised, so corrections never chain.
    pub fn new(project: &Project, mut sources: HashMap<String, Vec<Word>>, untranscribed: Vec<String>) -> Self {
        let corrections: HashMap<_, _> = project
            .word_corrections
            .iter()
            .map(|c| ((c.asset_id.as_str(), c.source_start_us, c.original.as_str()), c.text.as_str()))
            .collect();
        let mut originals = HashMap::new();
        if !corrections.is_empty() {
            for (asset, words) in &mut sources {
                for word in words {
                    if let Some(&text) = corrections.get(&(asset.as_str(), word.start_us, word.text.as_str())) {
                        let original = std::mem::replace(&mut word.text, text.to_owned());
                        originals.insert((asset.clone(), word.start_us, word.text.clone()), original);
                    }
                }
            }
        }
        Self {
            words: map_words(project, &sources),
            sources,
            untranscribed,
            unavailable: Vec::new(),
            originals,
            languages: HashMap::new(),
            unwritten: HashMap::new(),
            estimated: false,
            retakes: Default::default(),
        }
    }

    /// The same files on `project`, an edit of the one they were read for.
    pub fn on(&self, project: &Project) -> Self {
        Self {
            languages: self.languages.clone(),
            unwritten: self.unwritten.clone(),
            estimated: self.estimated,
            ..Self::new(project, self.sources.clone(), Vec::new())
        }
    }

    /// The words recognition left out where they are heard on the timeline of `project`, without their text.
    fn unwritten_on(&self, project: &Project) -> Vec<TimelineWord> {
        let said = |range: &TimeRange| Word {
            start_us: range.start_us,
            end_us: range.end_us,
            text: String::new(),
            probability: 0.0,
        };
        let voices: HashMap<String, Vec<Word>> =
            self.unwritten.iter().map(|(asset, ranges)| (asset.clone(), ranges.iter().map(said).collect())).collect();
        map_words(project, &voices)
    }

    pub fn retakes(&self) -> &nuzky_analysis::Retakes {
        self.retakes.get_or_init(|| nuzky_analysis::retakes(&self.words, &self.languages))
    }

    /// What `word` was recognised as, when the user corrected it.
    pub fn original(&self, word: &TimelineWord) -> Option<&str> {
        self.originals.get(&(word.asset_id.clone(), word.source_start_us, word.text.clone())).map(String::as_str)
    }

    /// The words as captions show them: one that opens a sentence only because a cut took the words before it, that
    /// opens the video, or that follows a finished sentence and a long pause in the file, gets a capital. A corrected
    /// word keeps the form it was given, and any other that goes on from the word before it in the file keeps the form
    /// recognised, so what follows "např." stays small.
    pub fn caption_words(&self) -> Vec<TimelineWord> {
        let language = Language::of(self.words.iter().map(|w| w.text.as_str()));
        let goes_on = |i: usize| {
            let word = &self.words[i];
            let before = self.words[..i].iter().rev().find(|w| w.asset_id == word.asset_id);
            before.is_some_and(|before| {
                before.source_start_us <= word.source_start_us
                    && !self.sources.get(&word.asset_id).into_iter().flatten().any(|w| {
                        before.source_start_us < w.start_us
                            && w.start_us < word.source_start_us
                            && !w.text.trim().is_empty()
                    })
            })
        };
        let after_pause = |i: usize| {
            let word = &self.words[i];
            let said = self.sources.get(&word.asset_id).into_iter().flatten();
            said.filter(|w| w.start_us < word.source_start_us && !w.text.trim().is_empty())
                .max_by_key(|w| w.start_us)
                .is_some_and(|before| {
                    word.source_start_us - before.end_us >= NEW_SENTENCE_PAUSE_US && finishes(&before.text, language)
                })
        };
        let opens = |i: usize| match i.checked_sub(1) {
            None => true,
            Some(before) => finishes(&self.words[before].text, language) && (!goes_on(i) || after_pause(i)),
        };
        let mut words = self.words.clone();
        for (i, word) in words.iter_mut().enumerate() {
            // Turkish has a capital of its own for "i".
            let dotted = word.text.starts_with('i')
                && self.languages.get(&word.asset_id).is_some_and(|l| matches!(l.as_str(), "tr" | "az"));
            if let Some(text) = capitalised(&word.text)
                && !dotted
                && self.original(word).is_none()
                && opens(i)
            {
                word.text = text;
            }
        }
        words
    }
}

pub fn derive(project: &Project, store: &TranscriptStore) -> Result<Derived> {
    let mut sources = HashMap::new();
    let mut languages = HashMap::new();
    let mut unwritten = HashMap::new();
    let mut untranscribed = Vec::new();
    let mut unavailable = Vec::new();
    let mut estimated = false;
    let heard = heard_assets(project);
    // A cut may have taken every clip of a file; the words it took still read struck through.
    let cut = cut_assets(project);
    for asset in project.assets.iter().filter(|a| heard.contains(&a.id) || cut.contains(&a.id)) {
        let plays = heard.contains(&asset.id);
        let record = store.get(asset).unwrap_or_else(|error| {
            if plays {
                unavailable.push(UnavailableTranscript::unreadable(asset, &error));
            }
            None
        });
        match record {
            Some(record) => {
                if plays {
                    languages.insert(asset.id.clone(), record.language);
                    unwritten.insert(asset.id.clone(), record.unwritten);
                    estimated |= record.alignment.is_none();
                }
                sources.insert(asset.id.clone(), record.words);
            }
            None if plays => {
                let corrections = project.word_corrections.iter().filter(|c| c.asset_id == asset.id).count();
                if corrections > 0 && !unavailable.iter().any(|u| u.asset_id == asset.id) {
                    unavailable.push(UnavailableTranscript::changed(asset, corrections));
                }
                untranscribed.push(asset.id.clone());
            }
            None => {}
        }
    }
    Ok(Derived { languages, unwritten, unavailable, estimated, ..Derived::new(project, sources, untranscribed) })
}

/// The heard files `transcribe` has yet to read; one whose file or transcript cannot be read is not among them.
pub(crate) fn to_transcribe(project: &Project, store: &TranscriptStore) -> Vec<String> {
    let heard = heard_assets(project);
    let new = |asset: &&Asset| heard.contains(&asset.id) && matches!(store.get(asset), Ok(None));
    project.assets.iter().filter(new).map(|asset| asset.id.clone()).collect()
}

/// The heard media clips transcript cuts took out, with the track each was on.
fn cut_clips(cut: &SpeechCut) -> impl Iterator<Item = (&Track, &Clip)> {
    cut.tracks.iter().flat_map(|t| t.track.clips.iter().map(move |c| (&t.track, c)))
}

fn cut_assets(project: &Project) -> HashSet<String> {
    project
        .speech_cuts
        .iter()
        .flat_map(cut_clips)
        .filter(|(track, clip)| is_heard(project, track, clip))
        .filter_map(|(_, clip)| match &clip.content {
            ClipContent::Media { asset_id, .. } => Some(asset_id.clone()),
            _ => None,
        })
        .collect()
}

/// A transcript cut as the transcript shows it: where it lies now, why it was made, how long it was and the words it
/// took, as the project's corrections read them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TranscriptCutView"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutView {
    pub id: String,
    pub kind: CutKind,
    pub at_us: i64,
    pub duration_us: i64,
    pub words: Vec<String>,
}

/// The cuts that can come back, in timeline order; one whose surroundings were cut away or moved is left out.
pub fn cut_views(project: &Project, derived: &Derived) -> Vec<CutView> {
    held_cuts(project, derived).into_iter().map(|(view, _)| view).collect()
}

/// A word a transcript cut took, timed on the timeline from where the cut starts, as a played word would be.
pub(crate) struct CutWord {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    pub probability: f32,
    pub asset_id: String,
    pub clip_id: String,
    pub source_start_us: i64,
}

/// The cuts that can come back, in timeline order, each with the words it took in the order they were said, once each.
pub(crate) fn held_cuts(project: &Project, derived: &Derived) -> Vec<(CutView, Vec<CutWord>)> {
    let places = project.speech_cut_places();
    let sources: HashMap<&str, ByMiddle> =
        derived.sources.iter().map(|(asset, words)| (asset.as_str(), ByMiddle::new(words))).collect();
    let mut held: Vec<(CutView, Vec<CutWord>)> = project
        .speech_cuts
        .iter()
        .zip(places)
        .filter_map(|(cut, at_us)| {
            let at_us = at_us?;
            let mut said: Vec<CutWord> = Vec::new();
            for taken in &cut.tracks {
                for clip in taken.track.clips.iter().filter(|clip| is_heard(project, &taken.track, clip)) {
                    let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
                    let (Some(words), Some(map)) = (sources.get(asset_id.as_str()), Retime::of(clip)) else { continue };
                    let (a, b) = (map.source_at(0.0), map.source_at(clip.duration_us as f64));
                    let (from, to) = (a.min(b), a.max(b));
                    let place =
                        |source: i64| clip.start_us - taken.lead_us + map.offset_of(source as f64).round() as i64;
                    for word in words.within(from, to) {
                        let seen = said.iter().any(|w| w.asset_id == *asset_id && w.source_start_us == word.start_us);
                        if !seen {
                            let (start, end) = (place(word.start_us), place(word.end_us));
                            said.push(CutWord {
                                start_us: start.min(end),
                                end_us: start.max(end),
                                text: word.text.trim().to_owned(),
                                probability: word.probability,
                                asset_id: asset_id.clone(),
                                clip_id: clip.id.clone(),
                                source_start_us: word.start_us,
                            });
                        }
                    }
                }
            }
            said.sort_by_key(|w| w.start_us);
            let view = CutView {
                id: cut.id.clone(),
                kind: cut.kind,
                at_us,
                duration_us: cut.duration_us,
                words: said.iter().map(|w| w.text.clone()).collect(),
            };
            Some((view, said))
        })
        .collect();
    held.sort_by_key(|(view, _)| view.at_us);
    // Cuts made one after another lie at one place, in the order bringing them back together puts them.
    let at = |k: usize| held.get(k).map(|(view, _)| view.at_us);
    let shared: Vec<String> = (0..held.len())
        .filter(|&k| k.checked_sub(1).and_then(at) == at(k) || at(k + 1) == at(k))
        .map(|k| held[k].0.id.clone())
        .collect();
    if !shared.is_empty() {
        let starts = project.restored_starts(&shared);
        held.sort_by_key(|(view, _)| (view.at_us, starts.get(&view.id).copied().unwrap_or(i64::MAX)));
    }
    held
}

/// What the retake analysis says each word is when deleted: an earlier attempt, a filler word, or neither.
pub fn word_kinds(derived: &Derived) -> Vec<Option<CutKind>> {
    let found = derived.retakes();
    let mut kinds = vec![None; derived.words.len()];
    let mut mark = |[from, to]: [usize; 2], kind| kinds[from..=to.min(derived.words.len() - 1)].fill(Some(kind));
    for filler in &found.fillers {
        mark([filler.from, filler.to], CutKind::Filler);
    }
    for range in found
        .groups
        .iter()
        .flat_map(|g| g.delete.iter().copied())
        .chain(found.unfinished.iter().map(|u| [u.from, u.to]))
    {
        mark(range, CutKind::Retake);
    }
    kinds
}

/// Each range with why it is cut: the kind of the words deleted in it (`kinds`, by word; `Manual` where it says
/// none), else a hesitation in it, else a pause shortened.
pub fn cut_kinds(
    derived: &Derived,
    ranges: Vec<TimeRange>,
    hesitations: &[Hesitation],
    kinds: &[Option<CutKind>],
) -> Vec<SpeechCutRange> {
    ranges
        .into_iter()
        .map(|r| {
            let inside = |start: i64, end: i64| r.start_us <= start && end <= r.end_us;
            let words = derived.words.iter().enumerate().filter(|(_, w)| inside(w.start_us, w.end_us));
            let kind = words
                .map(|(i, _)| kinds.get(i).copied().flatten().unwrap_or(CutKind::Manual))
                .max_by_key(|&k| match k {
                    CutKind::Manual => 2,
                    CutKind::Retake => 1,
                    _ => 0,
                })
                .unwrap_or_else(|| match hesitations.iter().any(|h| inside(h.start_us, h.end_us)) {
                    true => CutKind::Hesitation,
                    false => CutKind::Pause,
                });
            SpeechCutRange { start_us: r.start_us, end_us: r.end_us, kind }
        })
        .collect()
}

/// Word indices also change on re-recognition, even when the timeline layout stays put.
pub fn word_key(project: &Project, words: &[TimelineWord]) -> String {
    let mut hash = DefaultHasher::new();
    for word in words {
        (&word.asset_id, word.source_start_us, word.start_us, word.end_us, &word.text).hash(&mut hash);
    }
    format!("{}:{:016x}", nuzky_engine::speech::speech_layout_key(project), hash.finish())
}

pub fn sentences(words: &[TimelineWord]) -> Vec<[usize; 2]> {
    let mut sentences = Vec::new();
    let mut from = 0;
    for (i, word) in words.iter().enumerate() {
        if word.text.trim_end().ends_with(['.', ',', '!', '?', ';', ':', '…'])
            || words.get(i + 1).is_none_or(|next| next.start_us - word.end_us >= SENTENCE_GAP_US)
        {
            sentences.push([from, i]);
            from = i + 1;
        }
    }
    sentences
}

/// The words as plugins read them in `ctx.words`.
pub fn plugin_words(words: &[TimelineWord]) -> Vec<Value> {
    let words = words.iter().enumerate();
    words.map(|(i, w)| json!({"i":i,"start_us":w.start_us,"end_us":w.end_us,"text":w.text,"p":w.probability})).collect()
}

/// A sentence as an agent reads it.
pub(crate) struct Sentence {
    pub from: usize,
    pub start_us: i64,
    pub text: String,
}

/// The sentences in `range`. With `every_word` each word has a line of its own, `i start_us-end_us text`, so it is said
/// once and beside its time, and a sentence also counts as in `range` for the pause after it; without, a sentence is
/// `from-to start_us-end_us text`. Words that follow one another on one line made Claude take a neighbour's time.
pub(crate) fn read_sentences(
    derived: &Derived,
    sped: &[SpedPause],
    range: Option<[i64; 2]>,
    every_word: bool,
) -> Result<Vec<Sentence>> {
    if let Some([start, end]) = range {
        ensure!(start >= 0 && end > start, "INVALID_RANGE: expected [start_us,end_us)");
    }
    let words = &derived.words;
    let next_start = |i: usize| words.get(i + 1).map(|next| next.start_us);
    let pause_end = |i: usize| next_start(i).filter(|next| next - words[i].end_us >= PAUSE_GAP_US);
    let marked = |i: usize| {
        let word = &words[i];
        let mut text = format!("{i} {}-{}", word.start_us, word.end_us);
        if f64::from(word.probability) < UNSURE {
            text += &format!("?{:.2}", word.probability);
        }
        text = format!("{text} {}", word.text.trim());
        if let Some(end) = pause_end(i) {
            let fast = sped.iter().find(|s| word.end_us <= s.start_us && s.end_us <= end);
            let speed = fast.map(|s| format!(", sped up {}x", (s.speed * 100.0).round() / 100.0)).unwrap_or_default();
            text += &format!(" (pause {}{speed})", end - word.end_us);
        }
        text
    };
    let all = sentences(words).into_iter().map(|[from, to]| {
        let (start_us, end_us) = (words[from].start_us, words[to].end_us);
        let until = pause_end(to).filter(|_| every_word).unwrap_or(end_us);
        let text = match every_word {
            true => (from..=to).map(marked).collect::<Vec<_>>().join("\n"),
            false => {
                let said = nuzky_engine::writing::join(words[from..=to].iter().map(|w| w.text.trim()));
                format!("{from}-{to} {start_us}-{end_us} {said}")
            }
        };
        (until, Sentence { from, start_us, text })
    });
    Ok(all
        .filter(|(until, said)| range.is_none_or(|[a, b]| said.start_us < b && *until > a))
        .map(|(_, said)| said)
        .collect())
}

const UNSURE: f64 = 0.6;

struct WordFragment {
    timeline: TimeRange,
    source_start: f64,
    source_end: f64,
    owner: Option<usize>,
}

struct PlayedPart<'a> {
    clip: &'a Clip,
    retime: Retime<'a>,
    from: f64,
    to: f64,
    furthest_to: f64,
    timeline_order: usize,
}

/// Midpoint ownership numbers a word once; editing must also preserve its other audible pieces.
/// Also returns where speech is: the clips playing part of a word. Cuts stay inside it, so
/// B-roll and other clips without words are never cut.
fn editing_bounds(project: &Project, derived: &Derived) -> (Vec<TimelineWord>, Vec<TimeRange>, Vec<TimeRange>) {
    let mut bounds = derived.words.clone();
    let mut unnumbered = Vec::new();
    let mut speech = Vec::new();
    let owners: HashMap<_, _> = derived
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| ((w.clip_id.as_str(), w.source_start_us, w.text.as_str()), i))
        .collect();
    let mut playing: HashMap<&str, Vec<PlayedPart>> = HashMap::new();
    for track in &project.tracks {
        for clip in track.clips.iter().filter(|c| is_heard(project, track, c)) {
            let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { continue };
            // A clip played backwards says no words (`speech::map_words`).
            let Some(retime) = Retime::of(clip).filter(|r| !r.reverse()) else { continue };
            let from = *source_in_us as f64;
            let to = from + clip.duration_us as f64 * f64::from(*speed);
            let clips = playing.entry(asset_id).or_default();
            clips.push(PlayedPart { clip, retime, from, to, furthest_to: to, timeline_order: clips.len() });
        }
    }
    for clips in playing.values_mut() {
        clips.sort_by(|a, b| a.from.total_cmp(&b.from));
        for i in 1..clips.len() {
            clips[i].furthest_to = clips[i].to.max(clips[i - 1].furthest_to);
        }
    }
    for (asset, words) in &derived.sources {
        let Some(clips) = playing.get(asset.as_str()) else { continue };
        for word in words {
            let before = clips.partition_point(|p| p.from < word.end_us as f64);
            let mut heard: Vec<&PlayedPart> =
                clips[..before].iter().rev().take_while(|p| p.furthest_to > word.start_us as f64).collect();
            heard.sort_by_key(|p| p.timeline_order);
            let mut fragments = Vec::new();
            for PlayedPart { clip, retime, from, to, .. } in heard {
                let source_start = (word.start_us as f64).max(*from);
                let source_end = (word.end_us as f64).min(*to);
                if source_end <= source_start {
                    continue;
                }
                let map = |t: f64| clip.start_us + retime.offset_of(t).round() as i64;
                fragments.push(WordFragment {
                    timeline: TimeRange {
                        start_us: map(source_start).max(clip.start_us),
                        end_us: map(source_end).min(clip.end_us()),
                    },
                    source_start,
                    source_end,
                    owner: owners.get(&(clip.id.as_str(), word.start_us, word.text.as_str())).copied(),
                });
                speech.push(TimeRange { start_us: clip.start_us, end_us: clip.end_us() });
            }
            fragments.sort_by_key(|f| (f.timeline.start_us, f.timeline.end_us));
            let mut from = 0;
            for i in 0..fragments.len() {
                let current = &fragments[i];
                if fragments.get(i + 1).is_none_or(|next| {
                    current.timeline.end_us != next.timeline.start_us || current.source_end != next.source_start
                }) {
                    let interval =
                        TimeRange { start_us: fragments[from].timeline.start_us, end_us: current.timeline.end_us };
                    let mut numbered = false;
                    for owner in fragments[from..=i].iter().filter_map(|f| f.owner) {
                        bounds[owner].start_us = interval.start_us;
                        bounds[owner].end_us = interval.end_us;
                        numbered = true;
                    }
                    if !numbered {
                        unnumbered.push(interval);
                    }
                    from = i + 1;
                }
            }
        }
    }
    (bounds, unnumbered, merge_ranges(speech))
}

/// What the Transcript panel cuts at `tightness`: the inclusive word ranges `delete` and the `hesitations`, and with
/// `shorten_pauses` every pause longer than its pause length, keeping its margins next to the words.
pub fn tight_ranges(
    project: &Project,
    derived: &Derived,
    delete: Option<&[[usize; 2]]>,
    tightness: Tightness,
    shorten_pauses: bool,
    hesitations: &[Hesitation],
) -> Result<Vec<TimeRange>> {
    let pause = shorten_pauses.then(|| tightness.pause_cut());
    let shape = Shape { margins: tightness.margins(), sliver_us: tightness.sliver_us() };
    Ok(shaped_cut(project, derived, delete, None, pause, hesitations, [None, None], shape)?.0)
}

/// The pauses `pause` shortens, and the silence before the first and after the last word, with the silence a cut keeps
/// next to a word at most `padding`; every word stays.
pub fn pause_ranges(
    project: &Project,
    derived: &Derived,
    pause: PauseCut,
    padding: [Option<i64>; 2],
) -> Result<Vec<TimeRange>> {
    Ok(speech_cut(project, derived, None, None, Some(pause), &[], padding)?.0)
}

/// The silence a cut keeps next to a word, and how short a kept stretch before a join is a sliver.
#[derive(Clone, Copy)]
struct Shape {
    margins: [i64; 2],
    sliver_us: i64,
}

const SHAPE: Shape = Shape { margins: [BEFORE_WORD_US, AFTER_WORD_US], sliver_us: SLIVER_US };

/// Timeline ranges that delete or keep the inclusive word ranges and, with `pause`, shorten
/// longer pauses to it and trim the silence before the first and after the last word, and where speech is. The
/// `hesitations` go as deleted words would there.
pub(crate) fn speech_cut(
    project: &Project,
    derived: &Derived,
    delete: Option<&[[usize; 2]]>,
    keep: Option<&[[usize; 2]]>,
    pause: Option<PauseCut>,
    hesitations: &[Hesitation],
    padding: [Option<i64>; 2],
) -> Result<(Vec<TimeRange>, Vec<TimeRange>)> {
    shaped_cut(project, derived, delete, keep, pause, hesitations, padding, SHAPE)
}

/// As `speech_cut`, keeping `margins` before and after a word beside a cut, which unlike `padding` limit no pause.
/// `cuttable` leaves out the pauses that will stay whole, before the ones to cut are spread out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paced_cut(
    project: &Project,
    derived: &Derived,
    delete: Option<&[[usize; 2]]>,
    keep: Option<&[[usize; 2]]>,
    pause: Option<PauseCut>,
    hesitations: &[Hesitation],
    padding: [Option<i64>; 2],
    margins: [i64; 2],
    cuttable: &dyn Fn(Vec<TimeRange>) -> Vec<TimeRange>,
) -> Result<Vec<TimeRange>> {
    // Half of the longest pause kept lies on each side of its cut, and is no clip of its own beside a join.
    let longest = pause.map_or(0, |p| if p.by_meaning { p.keep_us * 2 } else { p.keep_us.max(p.sentence_us) });
    let shape = Shape { margins, sliver_us: SLIVER_US.max(longest - longest / 2 + 1) };
    let ranges = shaped_cut(project, derived, delete, keep, pause, hesitations, padding, shape)?.0;
    Ok(if pause.is_some_and(|p| p.by_meaning) {
        // Cuts made before count too, or cutting again would take what was left on purpose.
        spread_out(&derived.words, hesitations, &speech_joins(project, derived), cuttable(ranges))
    } else {
        ranges
    })
}

/// Where two clips that carry speech meet and the second does not play on from the first: cuts of the speaker, unlike
/// those of B-roll under a voice-over.
fn speech_joins(project: &Project, derived: &Derived) -> Vec<i64> {
    let speaks: HashSet<&str> = derived.words.iter().map(|w| w.clip_id.as_str()).collect();
    let pairs = project.tracks.iter().flat_map(|t| t.clips.windows(2));
    pairs
        .filter(|pair| pair[0].end_us() == pair[1].start_us && !crate::waveform::plays_on(&pair[0], &pair[1]))
        .filter(|pair| pair.iter().all(|clip| speaks.contains(clip.id.as_str())))
        .map(|pair| pair[1].start_us)
        .collect()
}

/// Inside a sentence two pauses are cut only with at least this much between them: a speaker who looks for words pauses
/// every few, and a cut at each makes the picture hop.
const APART_US: i64 = 1_500_000;
/// A pause that loses this much is dead, so it goes however close to another cut.
const DEAD_US: i64 = 1_000_000;

/// `ranges` without the pauses inside a sentence that lie closer than `APART_US` to another cut, the longest kept first.
fn spread_out(
    words: &[TimelineWord],
    hesitations: &[Hesitation],
    joins: &[i64],
    ranges: Vec<TimeRange>,
) -> Vec<TimeRange> {
    let long = |r: &TimeRange| r.end_us - r.start_us;
    let holds = |r: &TimeRange, start: i64, end: i64| start < r.end_us && r.start_us < end;
    let hop = |r: &TimeRange| {
        let before = words.partition_point(|w| (w.start_us + w.end_us) / 2 < r.start_us);
        let inside = before.checked_sub(1).map(|a| crate::pacing::pause_after(words, a));
        // Silence at a join or after the last word is no pause between two words of a take.
        let one_take = before > 0 && words.get(before).is_some_and(|next| next.clip_id == words[before - 1].clip_id);
        long(r) < DEAD_US
            && one_take
            && matches!(inside, Some(crate::pacing::Pause::Search | crate::pacing::Pause::Clause))
            && !words.iter().any(|w| holds(r, w.start_us, w.end_us))
            && !hesitations.iter().any(|h| holds(r, h.start_us, h.end_us))
    };
    let (mut hops, mut kept): (Vec<TimeRange>, Vec<TimeRange>) = ranges.into_iter().partition(hop);
    hops.sort_by_key(|r| std::cmp::Reverse(long(r)));
    for r in hops {
        let far = |start: i64, end: i64| (r.start_us - end).max(start - r.end_us) >= APART_US;
        if kept.iter().all(|k| far(k.start_us, k.end_us)) && joins.iter().all(|&t| far(t, t)) {
            kept.push(r);
        }
    }
    kept.sort_by_key(|r| r.start_us);
    kept
}

/// `range` without those of `gone` that lie over it and a little around them, and then without pieces too short for a
/// clip of their own.
fn around(range: TimeRange, gone: &[TimeRange]) -> Vec<TimeRange> {
    let mut left = Vec::new();
    let mut from = range.start_us;
    for cut in gone.iter().filter(|cut| cut.start_us < range.end_us && range.start_us < cut.end_us) {
        left.push(TimeRange { start_us: from, end_us: cut.start_us - AFTER_WORD_US });
        from = cut.end_us + AFTER_WORD_US;
    }
    if left.is_empty() {
        return vec![range];
    }
    left.push(TimeRange { start_us: from, end_us: range.end_us });
    left.retain(|piece| piece.end_us - piece.start_us >= SLIVER_US);
    left
}

#[allow(clippy::too_many_arguments)]
fn shaped_cut(
    project: &Project,
    derived: &Derived,
    delete: Option<&[[usize; 2]]>,
    keep: Option<&[[usize; 2]]>,
    pause: Option<PauseCut>,
    hesitations: &[Hesitation],
    padding: [Option<i64>; 2],
    shape: Shape,
) -> Result<(Vec<TimeRange>, Vec<TimeRange>)> {
    let (bounds, mut unnumbered, mut speech) = editing_bounds(project, derived);
    // Words recognition left out stay as long as a word beside them does, and go with the words around them.
    let voices = derived.unwritten_on(project);
    let listed = |ranges: &[[usize; 2]], i: usize| ranges.iter().any(|&[from, to]| from <= i && i <= to);
    let stays: Vec<bool> = (0..bounds.len())
        .map(|i| !delete.is_some_and(|gone| listed(gone, i)) && keep.is_none_or(|kept| listed(kept, i)))
        .collect();
    // What somebody else says over them still goes, and with it their part there.
    let gone = bounds.iter().zip(&stays).filter(|(_, stays)| !**stays).map(|(w, _)| (w.start_us, w.end_us));
    let gone = gone.chain(hesitations.iter().map(|h| (h.start_us, h.end_us)));
    let gone = merge_ranges(gone.map(|(start_us, end_us)| TimeRange { start_us, end_us }).collect());
    unnumbered.extend(
        voices
            .iter()
            .filter(|voice| {
                let middle = (voice.start_us + voice.end_us) / 2;
                let (before, after) = stays.split_at(bounds.partition_point(|w| (w.start_us + w.end_us) / 2 < middle));
                let beside = before.last() == Some(&true) || after.first() == Some(&true);
                // What is kept ends with its first and last word.
                let outside =
                    keep.is_some() && [before, after].iter().any(|side| !side.is_empty() && !side.contains(&true));
                bounds.is_empty() || beside && !outside
            })
            .flat_map(|voice| around(TimeRange { start_us: voice.start_us, end_us: voice.end_us }, &gone)),
    );
    // Once the pauses around them are cut, they are a clip of their own, which a cut may still take. One with more in it,
    // such as a shot nobody speaks in but for them, is the user's.
    let alone = |clip: &&Clip| {
        let said = voices.iter().filter(|voice| voice.clip_id == clip.id).map(|voice| voice.end_us - voice.start_us);
        let said: i64 = said.sum();
        said > 0 && clip.duration_us - said < SLIVER_US
    };
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(alone);
    speech.extend(clips.map(|clip| TimeRange { start_us: clip.start_us, end_us: clip.end_us() }));
    unnumbered.sort_by_key(|range| range.start_us);
    let hesitations: Vec<_> =
        hesitations.iter().map(|h| TimeRange { start_us: h.start_us, end_us: h.end_us }).collect();
    // A pause sped up lies between speech and goes with the words around it, but is not shortened again.
    let sped: Vec<_> =
        sped_pauses(project, derived).iter().map(|s| TimeRange { start_us: s.start_us, end_us: s.end_us }).collect();
    let speech = merge_ranges(speech.into_iter().chain(sped.iter().copied()).collect());
    let shown_to = project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && !t.hidden)
        .flat_map(|t| &t.clips)
        .map(Clip::end_us)
        .max();
    let more = speech.last().zip(shown_to).is_some_and(|(speech, shown)| shown - speech.end_us > FRAME_US);
    let gaps = Gaps { hesitations: &hesitations, sped: &sped, ring_us: if more { RING_US } else { END_US } };
    let mut ranges = deletion_ranges_with_padding(&bounds, &speech, delete, keep, pause, gaps, padding, shape.margins)?;
    // A surviving fragment whose midpoint was cut away has no selectable index. Keep it audible.
    for &protected in &unnumbered {
        ranges = ranges
            .into_iter()
            .flat_map(|range| {
                if range.end_us <= protected.start_us || range.start_us >= protected.end_us {
                    return vec![range];
                }
                let mut pieces = Vec::new();
                if range.start_us < protected.start_us {
                    pieces.push(TimeRange { start_us: range.start_us, end_us: protected.start_us });
                }
                if range.end_us > protected.end_us {
                    pieces.push(TimeRange { start_us: protected.end_us, end_us: range.end_us });
                }
                pieces
            })
            .collect();
    }
    let sounds: Vec<_> = unnumbered.into_iter().chain(hesitations).collect();
    Ok((without_slivers(project, &bounds, &sounds, ranges, padding, shape.sliver_us), speech))
}

/// Where the first heard piece of a word starts on the timeline and where the last one ends.
pub fn heard_span(project: &Project, derived: &Derived) -> Option<(i64, i64)> {
    let (words, fragments, _) = editing_bounds(project, derived);
    words
        .iter()
        .map(|w| (w.start_us, w.end_us))
        .chain(fragments.iter().map(|f| (f.start_us, f.end_us)))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// A kept stretch shorter than this between a cut and a join shows as a sliver of a clip or shot.
pub const SLIVER_US: i64 = 400_000;

/// Where a take starts speaking at once, the silence a cut keeps before its first word lies at
/// the end of the take before it, cut off from that take's last word: a sliver of a clip on the
/// timeline. That silence moves next to the last word instead, so the pause keeps its length and
/// the takes meet at one cut; when the cut also removes words there, the sliver just goes. The
/// same holds the other way round, for a take that ends speaking at once. Explicit padding limits
/// drop that silence instead, so moving it cannot exceed the opposite limit. A piece of a word that
/// an earlier cut left at a join is heard, so it stays, with as much of the silence beside it as
/// makes the two no sliver. `sounds` are such pieces and the hesitations the cut takes out.
fn without_slivers(
    project: &Project,
    words: &[TimelineWord],
    sounds: &[TimeRange],
    mut ranges: Vec<TimeRange>,
    padding: [Option<i64>; 2],
    sliver_us: i64,
) -> Vec<TimeRange> {
    let joins: Vec<i64> = project
        .tracks
        .iter()
        .flat_map(|track| {
            let heard: Vec<_> = track.clips.iter().filter(|c| is_heard(project, track, c)).collect();
            heard
                .windows(2)
                .filter(|pair| pair[0].end_us() == pair[1].start_us)
                .map(|pair| pair[1].start_us)
                .collect::<Vec<_>>()
        })
        .collect();
    let spans = Spans::of(words);
    let wordless = |from: i64, to: i64| !spans.touch(from, to);
    let silent = |from: i64, to: i64| {
        wordless(from, to) && sounds.iter().all(|sound| sound.end_us <= from || sound.start_us >= to)
    };
    let edges: Vec<(i64, i64)> = ranges.iter().map(|r| (r.start_us, r.end_us)).collect();
    for (i, range) in ranges.iter_mut().enumerate() {
        let next = edges.get(i + 1).map_or(i64::MAX, |r| r.0);
        let previous = i.checked_sub(1).map_or(i64::MIN, |p| edges[p].1);
        // A sliver after the cut, before a join.
        if let Some(&join) = joins.iter().filter(|&&t| t > range.end_us && t <= next).min() {
            let kept = join - range.end_us;
            if kept < sliver_us && silent(range.end_us, join) {
                if padding[1].is_none() && silent(range.start_us, range.start_us + kept) {
                    range.start_us += kept;
                }
                range.end_us = join;
                continue;
            }
            let end = (join - sliver_us).max(range.start_us);
            if kept < sliver_us && padding[0].is_none() && wordless(range.end_us, join) && silent(end, range.end_us) {
                range.end_us = end;
            }
        }
        // A sliver before the cut, after a join.
        if let Some(&join) = joins.iter().filter(|&&t| t < range.start_us && t >= previous).max() {
            let kept = range.start_us - join;
            if kept < sliver_us && silent(join, range.start_us) {
                if padding[0].is_none() && silent(range.end_us - kept, range.end_us) {
                    range.end_us -= kept;
                }
                range.start_us = join;
                continue;
            }
            let start = (join + sliver_us).min(range.end_us);
            if kept < sliver_us
                && padding[1].is_none()
                && wordless(join, range.start_us)
                && silent(range.start_us, start)
            {
                range.start_us = start;
            }
        }
    }
    ranges.retain(|range| range.end_us > range.start_us);
    ranges
}

struct Spans(Vec<(i64, i64)>);

impl Spans {
    fn new(spans: impl Iterator<Item = (i64, i64)>) -> Self {
        let mut spans: Vec<(i64, i64)> = spans.collect();
        spans.sort_unstable();
        for i in 1..spans.len() {
            spans[i].1 = spans[i].1.max(spans[i - 1].1);
        }
        Self(spans)
    }

    fn of(words: &[TimelineWord]) -> Self {
        Self::new(words.iter().map(|w| (w.start_us, w.end_us)))
    }

    fn touch(&self, from: i64, to: i64) -> bool {
        self.0[..self.0.partition_point(|s| s.0 < to)].last().is_some_and(|s| s.1 > from)
    }

    fn hold(&self, from: i64, to: i64) -> bool {
        self.0[..self.0.partition_point(|s| s.0 <= from)].last().is_some_and(|s| s.1 >= to)
    }
}

/// A silence in speech longer than the pause length; shortening it cuts `start_us..end_us`
/// out of the whole `gap_us`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TranscriptPause"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pause {
    pub start_us: i64,
    pub end_us: i64,
    pub gap_us: i64,
    /// How much of it Remove pauses takes out; 0 when a voice fills it, as it then stays unless the user picks it.
    pub removes_us: i64,
}

/// What the Transcript panel's Remove pauses cuts at `tightness`, in timeline order.
pub fn tight_pauses(project: &Project, derived: &Derived, tightness: Tightness) -> Result<Vec<Pause>> {
    let shape = Shape { margins: tightness.margins(), sliver_us: tightness.sliver_us() };
    pauses_shaped(project, derived, tightness.pause_cut(), shape)
}

fn pauses_shaped(project: &Project, derived: &Derived, pause: PauseCut, shape: Shape) -> Result<Vec<Pause>> {
    let (ranges, speech) = shaped_cut(project, derived, None, None, Some(pause), &[], [None, None], shape)?;
    let (mut starts, mut ends): (Vec<i64>, Vec<i64>) = derived.words.iter().map(|w| (w.start_us, w.end_us)).unzip();
    starts.sort_unstable();
    ends.sort_unstable();
    Ok(ranges
        .into_iter()
        .map(|r| {
            let span = speech.iter().find(|s| s.start_us <= r.start_us && r.end_us <= s.end_us).copied().unwrap_or(r);
            let from = ends[..ends.partition_point(|&t| t <= r.start_us)]
                .last()
                .map_or(span.start_us, |&t| t.max(span.start_us));
            let to = starts.get(starts.partition_point(|&t| t < r.end_us)).map_or(span.end_us, |&t| t.min(span.end_us));
            Pause { start_us: r.start_us, end_us: r.end_us, gap_us: to - from, removes_us: r.end_us - r.start_us }
        })
        .collect())
}

/// A pause that plays faster instead of being cut (`EditCmd::SpeedUpRanges`): a heard clip without words that plays
/// on from a clip with words right before or after it on its track, the same file at a higher speed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TranscriptSpedPause"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpedPause {
    pub start_us: i64,
    pub end_us: i64,
    /// How many times faster it plays than the speech it plays on from.
    pub speed: f32,
    /// How long it took before it was sped up.
    pub was_us: i64,
}

/// The pauses sped up on the timeline, in timeline order.
pub fn sped_pauses(project: &Project, derived: &Derived) -> Vec<SpedPause> {
    let speaking: HashSet<&str> = derived.words.iter().map(|w| w.clip_id.as_str()).collect();
    fn forwards(clip: &Clip) -> Option<(&str, Retime<'_>)> {
        let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
        Retime::of(clip).filter(|m| !m.reverse()).map(|m| (asset_id.as_str(), m))
    }
    // How many times faster `second` plays than `first` where they meet, when it plays on from it: the same file, from
    // the moment `first` stops.
    let ratio = |first: &Clip, second: &Clip| {
        let ((a, x), (b, y)) = (forwards(first)?, forwards(second)?);
        let end = first.duration_us as f64;
        let plays_on =
            a == b && first.end_us() == second.start_us && (x.source_at(end) - y.source_at(0.0)).abs() <= 1_000.0;
        plays_on.then(|| y.speed_at(0.0) / x.speed_at(end))
    };
    let mut found: Vec<SpedPause> = Vec::new();
    for track in &project.tracks {
        let heard: Vec<&Clip> = track.clips.iter().filter(|c| is_heard(project, track, c)).collect();
        for (i, &clip) in heard.iter().enumerate() {
            if speaking.contains(clip.id.as_str()) {
                continue;
            }
            let before = i.checked_sub(1).map(|j| heard[j]).filter(|b| speaking.contains(b.id.as_str()));
            let after = heard.get(i + 1).copied().filter(|a| speaking.contains(a.id.as_str()));
            let Some(faster) =
                before.and_then(|b| ratio(b, clip)).or_else(|| after.and_then(|a| ratio(clip, a)).map(|r| 1.0 / r))
            else {
                continue;
            };
            let faster = faster as f32;
            let pause = SpedPause {
                start_us: clip.start_us,
                end_us: clip.end_us(),
                speed: faster,
                was_us: (clip.duration_us as f64 * f64::from(faster)).round() as i64,
            };
            if faster > 1.001 && !found.iter().any(|f| (f.start_us, f.end_us) == (pause.start_us, pause.end_us)) {
                found.push(pause);
            }
        }
    }
    found.sort_by_key(|p| p.start_us);
    // A pause sped up across the join of two takes plays as one.
    let mut joined: Vec<SpedPause> = Vec::new();
    for pause in found {
        match joined.last_mut() {
            Some(last) if last.end_us == pause.start_us => {
                last.end_us = pause.end_us;
                last.was_us += pause.was_us;
                last.speed = (last.was_us as f64 / (last.end_us - last.start_us) as f64) as f32;
            }
            _ => joined.push(pause),
        }
    }
    joined
}

/// Pauses sped up `speed` times instead of cut: one edit, checked to leave every word as it is heard.
pub struct SpeedUp {
    pub edit: EditCmd,
    pub ranges: Vec<TimeRange>,
    pub preview: Project,
    /// How much shorter the tracks it changes play.
    pub saved_us: i64,
}

/// Plays `ranges`, pauses between words, `speed` times faster on every track a transcript cut would cut.
pub fn plan_speed_up(project: &Project, derived: &Derived, ranges: Vec<TimeRange>, speed: f32) -> Result<SpeedUp> {
    ensure!(!ranges.is_empty(), "Nothing to speed up");
    ensure!(
        derived.words.iter().all(|w| ranges.iter().all(|r| w.end_us <= r.start_us || r.end_us <= w.start_us)),
        "OVERLAPPING_SPEECH: a word lies in a pause to speed up"
    );
    let kept = kept_tracks(project, derived);
    let edit = EditCmd::SpeedUpRanges { ranges: ranges.clone(), speed, keep_track_ids: Some(kept.clone()) };
    let mut preview = project.clone();
    preview.apply(edit.clone()).context("EDIT_REJECTED: preview failed")?;
    nuzky_session::validate(&preview)?;
    let identities = |words: &[TimelineWord]| {
        let mut ids: Vec<_> = words.iter().map(|w| (w.asset_id.clone(), w.source_start_us, w.text.clone())).collect();
        ids.sort();
        ids
    };
    ensure!(
        identities(&map_words(&preview, &derived.sources)) == identities(&derived.words),
        "UNSAFE_CUT: speeding up would change the words heard"
    );
    let end = |p: &Project| {
        p.tracks.iter().filter(|t| !kept.contains(&t.id)).flat_map(|t| &t.clips).map(Clip::end_us).max().unwrap_or(0)
    };
    let saved_us = end(project) - end(&preview);
    Ok(SpeedUp { edit, ranges, preview, saved_us })
}

/// Voice between two words of one clip that recognition did not write, such as an "eee": after
/// word `after_word`, at `start_us..end_us` on the timeline (`nuzky_analysis::hesitations`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TranscriptHesitation"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hesitation {
    pub after_word: usize,
    pub start_us: i64,
    pub end_us: i64,
}

/// The hesitations of the timeline, read from the waveform peaks of its files. A file whose sound
/// is still being prepared has none yet.
pub fn hesitations(project: &Project, derived: &Derived, cache_dir: &Path) -> Vec<Hesitation> {
    let words = &derived.words;
    let clips: HashMap<&str, &Clip> =
        project.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.id.as_str(), c)).collect();
    // A clip split where nothing was cut away plays on as one: its pieces follow in the file too.
    let continues = |a: &Clip, b: &Clip| a.id == b.id || nuzky_engine::retime::plays_on(a, b, 1.0);
    // Gaps between words of one stretch of a file, by file.
    let mut gaps: HashMap<&str, Vec<(usize, &Clip)>> = HashMap::new();
    for (i, pair) in words.windows(2).enumerate() {
        if pair[1].start_us - pair[0].end_us >= HESITATION_US
            && let (Some(&clip), Some(&next)) =
                (clips.get(pair[0].clip_id.as_str()), clips.get(pair[1].clip_id.as_str()))
            && continues(clip, next)
        {
            gaps.entry(&pair[0].asset_id).or_default().push((i, clip));
        }
    }
    let mut found = Vec::new();
    for (asset_id, gaps) in gaps {
        let Some(peaks) = project.asset(asset_id).and_then(|asset| prepared_peaks(cache_dir, asset)) else { continue };
        let ranges: Vec<_> = gaps
            .iter()
            .map(|&(i, clip)| nuzky_analysis::Range {
                start_us: source_time(clip, words[i].end_us),
                end_us: source_time(clip, words[i + 1].start_us),
            })
            .collect();
        let unwritten = derived.unwritten.get(asset_id).map_or(&[][..], Vec::as_slice);
        for (&(i, clip), range) in gaps.iter().zip(nuzky_analysis::hesitations(&peaks, &ranges)) {
            let (Some(range), Some(retime)) = (range, Retime::of(clip)) else {
                continue;
            };
            if unwritten.iter().any(|said| said.start_us < range.end_us && range.start_us < said.end_us) {
                continue;
            }
            let place = |t: i64| {
                (clip.start_us + retime.offset_of(t as f64).round() as i64)
                    .clamp(words[i].end_us, words[i + 1].start_us)
            };
            let (start_us, end_us) = (place(range.start_us), place(range.end_us));
            // Another speaker's words may play over the gap.
            if words.iter().all(|w| w.end_us <= start_us || w.start_us >= end_us) {
                found.push(Hesitation { after_word: i, start_us, end_us });
            }
        }
    }
    found.sort_by_key(|h| h.after_word);
    found
}

/// The hesitations after words `after`, which must still be there.
pub fn pick_hesitations(found: &[Hesitation], after: &[usize]) -> Result<Vec<Hesitation>> {
    after
        .iter()
        .map(|&i| {
            found
                .iter()
                .find(|h| h.after_word == i)
                .cloned()
                .context("INVALID_HESITATION: no hesitation after that word")
        })
        .collect()
}

/// What lies between words besides silence: hesitations, which go as deleted words would, and pauses already sped
/// up, which are not shortened again.
#[derive(Clone, Copy)]
struct Gaps<'a> {
    hesitations: &'a [TimeRange],
    sped: &'a [TimeRange],
    /// What a cut that `rings_out` keeps after the last word.
    ring_us: i64,
}

#[allow(clippy::too_many_arguments)]
fn deletion_ranges_with_padding(
    words: &[TimelineWord],
    speech: &[TimeRange],
    delete: Option<&[[usize; 2]]>,
    keep: Option<&[[usize; 2]]>,
    pause_cut: Option<PauseCut>,
    Gaps { hesitations, sped, ring_us }: Gaps,
    [keep_before, keep_after]: [Option<i64>; 2],
    [margin_before, margin_after]: [i64; 2],
) -> Result<Vec<TimeRange>> {
    let sped_in = |from: i64, to: i64| sped.iter().any(|s| from <= s.start_us && s.end_us <= to);
    let before = keep_before.unwrap_or(margin_before);
    let after = keep_after.unwrap_or(margin_after);
    let pause = pause_cut.map(|p| p.keep_us);
    let min_cut = pause_cut.map_or(0, |p| p.min_cut_us);
    ensure!(delete.is_none() || keep.is_none(), "INVALID_SELECTION: use delete OR keep");
    ensure!(pause.is_none_or(|p| p >= 0), "INVALID_PAUSE: shorten_pauses_us must be nonnegative");
    let (Some(first_span), Some(last_span)) = (speech.first(), speech.last()) else {
        anyhow::bail!("NO_WORDS: transcribe heard assets before editing");
    };
    ensure!(!words.is_empty(), "NO_WORDS: transcribe heard assets before editing");
    let (start, end) = (first_span.start_us, last_span.end_us);
    let mut kept = vec![keep.is_none(); words.len()];
    for &[from, to] in delete.or(keep).unwrap_or(&[]) {
        ensure!(from <= to && to < words.len(), "INVALID_WORD_RANGE: inclusive word indices out of bounds");
        kept[from..=to].fill(keep.is_some());
    }
    let mut ranges = Vec::new();
    let mut add = |start_us, end_us| {
        if end_us > start_us {
            ranges.push(TimeRange { start_us, end_us });
        }
    };
    let retained: Vec<_> = kept.iter().enumerate().filter_map(|(i, keep)| keep.then_some(i)).collect();
    let (Some(&first), Some(&last)) = (retained.first(), retained.last()) else {
        return Ok(speech.to_vec());
    };
    let gone = |deleted: &[TimelineWord], from: i64, to: i64| {
        let words = deleted.first().zip(deleted.last()).map(|(a, b)| (a.start_us, b.end_us));
        hesitations
            .iter()
            .filter(|h| from <= h.start_us && h.end_us <= to)
            .map(|h| (h.start_us, h.end_us))
            .chain(words)
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    };
    if first > 0 {
        let (_, gone_end) = gone(&words[..first], start, words[first].start_us).unwrap_or_default();
        add(start, words[first].start_us - before.min((words[first].start_us - gone_end).max(0) / 2));
    } else if let Some(p) = pause
        && (words[0].start_us - start > p || keep_before.is_some_and(|k| words[0].start_us - start > k))
        && !sped_in(start, words[0].start_us)
    {
        add(start, words[0].start_us - before.min(pause.unwrap_or(before)));
    }
    for pair in retained.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (gap_start, gap_end) = (words[a].end_us, words[b].start_us);
        if let Some((gone_start, gone_end)) = gone(&words[a + 1..b], gap_start, gap_end) {
            let after = after.min((gone_start - gap_start).max(0) / 2);
            let before = before.min((gap_end - gone_end).max(0) / 2);
            add(gap_start + after, gap_end - before);
        } else if let Some(pause) = pause_cut.map(|p| p.keep(words, a))
            && gap_end - gap_start > pause
            && !sped_in(gap_start, gap_end)
        {
            let from = gap_start + (pause / 2).min(keep_after.unwrap_or(pause));
            let to = gap_end - (pause - pause / 2).min(keep_before.unwrap_or(pause));
            if to - from >= min_cut || words[a].clip_id != words[b].clip_id {
                add(from, to);
            }
        }
    }
    // The last word rings out before the video ends.
    let rings_out = keep_after.is_none() && pause_cut.is_some_and(|p| p.rings_out);
    let after = if rings_out { after.max(ring_us) } else { after };
    if last + 1 < words.len() {
        let (gone_start, _) = gone(&words[last + 1..], words[last].end_us, end).unwrap_or_default();
        add(words[last].end_us + after.min((gone_start - words[last].end_us).max(0) / 2), end);
    } else if let Some(p) = pause
        && (end - words[last].end_us > p || keep_after.is_some_and(|k| end - words[last].end_us > k))
        && !sped_in(words[last].end_us, end)
    {
        add(words[last].end_us + if rings_out { after } else { after.min(p) }, end);
    }
    let ranges: Vec<_> = ranges
        .into_iter()
        .flat_map(|r| {
            speech.iter().filter_map(move |s| {
                let (start_us, end_us) = (r.start_us.max(s.start_us), r.end_us.min(s.end_us));
                (end_us > start_us).then_some(TimeRange { start_us, end_us })
            })
        })
        .collect();
    // Simultaneous speakers cannot always be cut independently by a global ripple edit.
    let all = Spans::of(words);
    let retained = Spans::new(words.iter().zip(&kept).filter(|(_, keep)| **keep).map(|(w, _)| (w.start_us, w.end_us)));
    for range in &ranges {
        ensure!(
            ![range.start_us, range.end_us].iter().any(|&t| all.touch(t, t)),
            "OVERLAPPING_SPEECH: requested cut would land inside a word"
        );
        ensure!(
            !retained.touch(range.start_us, range.end_us),
            "OVERLAPPING_SPEECH: requested cut would remove retained speech"
        );
    }
    let cut = Spans::new(ranges.iter().map(|r| (r.start_us, r.end_us)));
    for (word, keep) in words.iter().zip(&kept) {
        ensure!(
            *keep || cut.hold(word.start_us, word.end_us),
            "OVERLAPPING_SPEECH: removed word overlaps retained speech"
        );
    }
    ensure!(
        hesitations.iter().all(|h| ranges.iter().any(|r| r.start_us <= h.start_us && r.end_us >= h.end_us)),
        "OVERLAPPING_SPEECH: a hesitation overlaps retained speech"
    );
    Ok(ranges)
}

/// A cut planned from `key` must still match what is heard, with every heard file recognised.
pub fn check_key(project: &Project, derived: &Derived, key: &str) -> Result<()> {
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe all heard assets before cutting");
    check_word_key(project, derived, key)
}

/// Word indices from `key` still number the same words with the same text.
pub fn check_word_key(project: &Project, derived: &Derived, key: &str) -> Result<()> {
    ensure!(
        key == word_key(project, &derived.words),
        "SPEECH_CHANGED: speech changed or wrong key; use get_transcript's transcript_key (get_state's key is for apply_edits)"
    );
    Ok(())
}

/// What correcting words does, as one atomic batch.
#[derive(Debug)]
pub struct Correction {
    /// The corrections first, then the caption clips that show the words.
    pub edits: Vec<EditCmd>,
    /// Corrected words as `(index, recognised text, new text)`, for every place the word is heard.
    pub words: Vec<(usize, String, String)>,
    /// Caption clips whose text changes.
    pub captions: Vec<String>,
    /// Caption clips showing a part of a corrected word that were left as they are, because another
    /// part of it was deleted, moved off its time or edited by hand.
    pub captions_kept: Vec<String>,
}

/// One line of text, as a recognised word is.
pub fn check_correction(text: &str) -> Result<String> {
    let text = text.trim();
    ensure!(
        !text.is_empty() && text.chars().count() <= MAX_CORRECTION_CHARS && !text.chars().any(char::is_control),
        "INVALID_CORRECTION: a word must be one line of 1 to {MAX_CORRECTION_CHARS} characters, not {text:?}"
    );
    Ok(text.to_owned())
}

/// Corrects the words at these `derived` indices to the given text. A word heard twice, such as
/// in a duplicated clip, is one recognised word: correcting it corrects every place it is heard.
/// Fixes are `(index, new text, the text the word shows now)`; a word that shows something else
/// refuses the whole batch, so a shifted index cannot correct the wrong word.
pub fn plan_correction(
    project: &Project,
    derived: &Derived,
    fixes: &[(usize, String, Option<String>)],
) -> Result<Correction> {
    ensure!(!fixes.is_empty(), "INVALID_ARGUMENTS: give at least one correction");
    let mut corrections: Vec<(usize, WordCorrection)> = Vec::new();
    for (i, text, expected) in fixes {
        let word =
            derived.words.get(*i).with_context(|| format!("INVALID_WORD_INDEX: no word {i} in the transcript"))?;
        if let Some(expected) = expected {
            let (reads, expected) = (word.text.trim(), expected.trim());
            ensure!(
                reads == expected,
                "WORD_MISMATCH: word {i} reads {reads:?}, expected {expected:?}; read get_transcript again"
            );
        }
        let text = check_correction(text)?;
        let original = derived.original(word).unwrap_or(&word.text).to_owned();
        let correction =
            WordCorrection { asset_id: word.asset_id.clone(), source_start_us: word.source_start_us, original, text };
        let same = |c: &WordCorrection| {
            (&c.asset_id, c.source_start_us, &c.original)
                == (&correction.asset_id, correction.source_start_us, &correction.original)
        };
        match corrections.iter().find(|(_, c)| same(c)) {
            Some((j, c)) => ensure!(
                c.text == correction.text,
                "INVALID_CORRECTION: words {j} and {i} are the same recognised word; give it one text"
            ),
            None if correction.text != word.text => corrections.push((*i, correction)),
            None => {}
        }
    }
    // Every place a corrected word is heard, with the text it shows now and the new text.
    let mut words = Vec::new();
    for (index, word) in derived.words.iter().enumerate() {
        let original = derived.original(word).unwrap_or(&word.text);
        if let Some((_, c)) = corrections.iter().find(|(_, c)| {
            c.asset_id == word.asset_id && c.source_start_us == word.source_start_us && c.original == original
        }) {
            words.push((index, word.text.clone(), c.text.clone()));
        }
    }
    let changes: Vec<(usize, &str)> = words.iter().map(|(i, _, text)| (*i, text.as_str())).collect();
    let (captions, captions_kept) = caption_corrections(project, derived, &changes);
    let mut edits = Vec::new();
    if !corrections.is_empty() {
        edits.push(EditCmd::CorrectWords { corrections: corrections.into_iter().map(|(_, c)| c).collect() });
    }
    let changed = captions.iter().map(|(id, _)| id.clone()).collect();
    edits.extend(caption_edits(captions));
    edits.extend(corrections_elsewhere(project, derived, &words)?);
    Ok(Correction { edits, words, captions: changed, captions_kept })
}

/// The edits that give captions the texts `caption_corrections` found; one with nothing left to show goes.
fn caption_edits(captions: Vec<(String, String)>) -> Vec<EditCmd> {
    let mut edits = Vec::new();
    let (emptied, captions): (Vec<_>, Vec<_>) = captions.into_iter().partition(|(_, text)| text.is_empty());
    if !emptied.is_empty() {
        edits.push(EditCmd::DeleteClips { clip_ids: emptied.into_iter().map(|(id, _)| id).collect() });
    }
    edits.extend(captions.into_iter().map(|(clip_id, text)| EditCmd::UpdateClip {
        clip_id,
        transform: None,
        volume: None,
        text: Some(text),
        style: None,
        speed: None,
        keep_pitch: None,
        reverse: None,
        ramp: None,
        adjust: None,
        fade_in_us: None,
        fade_out_us: None,
        clean_voice: None,
        dereverb: None,
        normalize: None,
        leveler: None,
        voice_effect: None,
        equalizer: None,
        room: None,
        shape: None,
        duck_db: None,
        mono: None,
        background: None,
        eye_contact: None,
        stabilize: None,
        enhance: None,
        chroma_key: None,
        cutout: None,
        log: None,
        lut: None,
        shape_style: None,
        flip_horizontal: None,
        flip_vertical: None,
    }));
    edits
}

/// The edits that correct the captions of the project's other timelines, as a corrected word reads so in all of them.
/// They leave the open timeline open.
fn corrections_elsewhere(
    project: &Project,
    derived: &Derived,
    corrected: &[(usize, String, String)],
) -> Result<Vec<EditCmd>> {
    let new_text = |word: &TimelineWord| {
        corrected.iter().find_map(|(i, _, text)| {
            let same = &derived.words[*i];
            (same.asset_id == word.asset_id && same.source_start_us == word.source_start_us && same.text == word.text)
                .then_some(text.as_str())
        })
    };
    let mut edits = Vec::new();
    for (timeline, _) in project.closed() {
        let there = project.viewing(&timeline.id)?;
        let heard = Derived {
            sources: derived.sources.clone(),
            originals: derived.originals.clone(),
            words: nuzky_engine::speech::map_words(&there, &derived.sources),
            ..Derived::default()
        };
        let changes: Vec<(usize, &str)> =
            heard.words.iter().enumerate().filter_map(|(i, word)| Some((i, new_text(word)?))).collect();
        let (captions, _) = caption_corrections(&there, &heard, &changes);
        if captions.is_empty() {
            continue;
        }
        edits.push(EditCmd::OpenTimeline { timeline_id: timeline.id.clone() });
        edits.extend(caption_edits(captions));
    }
    if !edits.is_empty() {
        edits.push(EditCmd::OpenTimeline { timeline_id: project.open_timeline().0.to_owned() });
    }
    Ok(edits)
}

/// Text compared without case, the punctuation around it and how wide its spaces are.
fn comparable(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// A caption clip's id, its text and the words to replace in it, as byte ranges and new text.
type Replacements<'a> = (&'a str, &'a str, Vec<(usize, usize, String)>);

/// The new text of caption clips that show corrected words: on the Captions track, a clip whose
/// time holds the middle of the word and whose text has the word, compared without case and the
/// punctuation around it, gets that word replaced. Its style and timing stay. `changes` are
/// `(index in derived.words, new text)`; a word twice in one caption is told apart by the words
/// heard before it there. A word shown in parts over several captions changes in each of them; an
/// empty text means the clip has nothing left to show. Also returns the captions left as they are
/// because a part of a word there no longer reads as Nuzky made it.
pub fn caption_corrections(
    project: &Project,
    derived: &Derived,
    changes: &[(usize, &str)],
) -> (Vec<(String, String)>, Vec<String>) {
    let middle = |w: &TimelineWord| w.start_us + (w.end_us - w.start_us) / 2;
    let captions = || project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    // Per clip: its text and the replacements by byte range, both from the text before any change.
    let mut planned: Vec<Replacements> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    let made = derived.caption_words();
    for &(index, text) in changes {
        let Some(word) = derived.words.get(index) else { continue };
        let wanted = comparable(&word.text);
        if wanted.is_empty() {
            continue;
        }
        // A corrected word may hold a space, so it may span several words of a caption.
        let length = word.text.split_whitespace().count();
        let at = middle(word);
        let mut found = false;
        for clip in captions() {
            let ClipContent::Text { text: shown, words: timed, .. } = &clip.content else { continue };
            if !clip.contains(at) {
                continue;
            }
            if phrased(shown) {
                let here: Vec<usize> =
                    (0..derived.words.len()).filter(|&i| clip.contains(middle(&derived.words[i]))).collect();
                let Some((start, end)) =
                    place_in((shown, timed), at - clip.start_us, [&made, &derived.words], &here, index)
                else {
                    continue;
                };
                found = true;
                let new = replaced(&shown[start..end], [&word.text, &made[index].text], text);
                plan(&mut planned, clip, start, end, new);
                continue;
            }
            let words = tokens(shown, timed);
            let matching: Vec<(usize, usize)> = words
                .windows(length)
                .map(|run| (run[0].0, run[length - 1].0 + run[length - 1].1.len()))
                .filter(|&(start, end)| comparable(&shown[start..end]) == wanted)
                .collect();
            let before = derived.words[..index]
                .iter()
                .filter(|w| clip.contains(middle(w)) && comparable(&w.text) == wanted)
                .count();
            // A karaoke caption knows when each of its words is said, which also holds after its
            // start was trimmed off; other captions count the word's earlier repeats inside them.
            let spoken = spoken_word(shown, timed, at - clip.start_us)
                .and_then(|range| matching.iter().find(|&&(start, _)| start == range.start));
            let Some(&(start, end)) = spoken.or(matching.get(before)).or(matching.last()) else { continue };
            found = true;
            plan(&mut planned, clip, start, end, replaced(&shown[start..end], [&word.text, &made[index].text], text));
        }
        if !found {
            kept.extend(split_correction(&mut planned, captions().collect(), word, text));
        }
    }
    kept.sort();
    kept.dedup();
    let changed = planned
        .into_iter()
        .filter_map(|(id, shown, mut replacements)| {
            replacements.sort_by_key(|r| r.0);
            let mut out = String::with_capacity(shown.len());
            let mut last = 0;
            if !phrased(shown) {
                for (start, end, new) in replacements {
                    out.push_str(&shown[last..start]);
                    out.push_str(&new);
                    last = end;
                }
                out.push_str(&shown[last..]);
                return (out != shown).then(|| (id.to_owned(), out));
            }
            // "Nuzky" in place of a Chinese word may come to stand beside "Apple", or no longer beside it. Where that did
            // not change, what stands between them stays as the user may have typed it.
            let mut add = |next: &str, between: &str, was: bool| {
                let parted = parts_latin(&out, next);
                out.push_str(match (was, parted) {
                    (false, true) => " ",
                    (true, false) => "",
                    _ => between,
                });
                out.push_str(next);
            };
            for (start, end, new) in replacements {
                let kept = &shown[last..start];
                let text = kept.trim_matches(' ');
                let (mut before, mut from) = (last, last);
                if !text.is_empty() {
                    let at = last + kept.find(text).unwrap_or_default();
                    add(text, &shown[last..at], parts_latin(&shown[..last], text));
                    (before, from) = (at + text.len(), at + text.len());
                }
                add(&new, &shown[from..start], parts_latin(&shown[..before], &shown[start..]));
                last = end;
            }
            let kept = &shown[last..];
            let text = kept.trim_start_matches(' ');
            add(text, &kept[..kept.len() - text.len()], parts_latin(&shown[..last], text));
            (out != shown).then(|| (id.to_owned(), out))
        })
        .collect();
    (changed, kept)
}

fn plan<'a>(planned: &mut Vec<Replacements<'a>>, clip: &'a Clip, start: usize, end: usize, new: String) {
    let ClipContent::Text { text: shown, .. } = &clip.content else { return };
    let entry = match planned.iter().position(|(id, ..)| *id == clip.id) {
        Some(found) => &mut planned[found],
        None => {
            planned.push((&clip.id, shown, Vec::new()));
            planned.last_mut().unwrap()
        }
    };
    if entry.2.iter().all(|&(a, b, _)| end <= a || start >= b) {
        entry.2.push((start, end, new));
    }
}

/// A word with more words than fit a caption was shown in parts over consecutive captions
/// (`nuzky_analysis::group_words`), and a shorter correction may have left fewer parts than its
/// time. Its parts are found in the captions its time overlaps, exactly as Nuzky wrote them, and
/// each gets its share of the new text: as many words as it had, the last part the rest. A part
/// left without a word goes, and so does a caption left empty. When a part was deleted, moved off
/// the word's time or edited by hand, no part changes, since the new text could overwrite what the
/// user wrote; the captions that still show some of the word are returned instead.
fn split_correction<'a>(
    planned: &mut Vec<Replacements<'a>>,
    mut clips: Vec<&'a Clip>,
    word: &TimelineWord,
    text: &str,
) -> Vec<String> {
    clips.retain(|c| c.start_us < word.end_us && c.end_us() > word.start_us);
    clips.sort_by_key(|c| c.start_us);
    let mut shown: Vec<(&Clip, usize, &str)> = Vec::new();
    for clip in clips {
        let ClipContent::Text { text, words, .. } = &clip.content else { continue };
        shown.extend(tokens(text, words).into_iter().map(|(at, token)| (clip, at, token)));
    }
    let said: Vec<&str> = word.text.split_whitespace().collect();
    let run = if shown.iter().any(|w| phrased(w.2)) {
        let runs = (0..shown.len()).flat_map(|from| (from + 1..=shown.len()).map(move |to| (from, to)));
        runs.map(|(from, to)| &shown[from..to])
            // In the caption of the word's time it was looked for already, and is another one there.
            .filter(|run| !run.iter().all(|w| w.0.contains(word.start_us + (word.end_us - word.start_us) / 2)))
            .find(|run| run.iter().map(|w| w.2).collect::<String>() == word.text.trim())
            .ok_or_else(|| shown.iter().map(|w| w.0.id.clone()).collect())
    } else {
        shown.windows(said.len()).find(|run| run.iter().map(|w| w.2).eq(said.iter().copied())).ok_or_else(|| {
            let wanted: Vec<String> = said.iter().map(|w| comparable(w)).collect();
            shown.iter().filter(|w| wanted.contains(&comparable(w.2))).map(|w| w.0.id.clone()).collect()
        })
    };
    let run = match run {
        Ok(run) => run,
        Err(left) => {
            let mut left: Vec<String> = left;
            left.dedup();
            return left;
        }
    };
    // As (caption, start, end, how many words).
    let mut parts: Vec<(&Clip, usize, usize, usize)> = Vec::new();
    for &(clip, at, token) in run {
        let (start, end) = (at, at + token.len());
        match parts.last_mut() {
            Some(part) if part.0.id == clip.id => (part.2, part.3) = (end, part.3 + 1),
            _ => parts.push((clip, start, end, 1)),
        }
    }
    let new: Vec<&str> = writing::words(text).collect();
    let mut left = &new[..];
    let count = parts.len();
    for (i, (clip, mut start, mut end, size)) in parts.into_iter().enumerate() {
        // Every later part keeps a word while there are enough.
        let take = if i + 1 == count { left.len() } else { size.min(left.len().saturating_sub(count - 1 - i)).max(1) };
        let (mine, rest) = left.split_at(take.min(left.len()));
        left = rest;
        let ClipContent::Text { text: shown, .. } = &clip.content else { continue };
        if mine.is_empty() {
            // Take a space beside the part with it, so the words left are still one space apart.
            let after = shown[end..].len() - shown[end..].trim_start().len();
            if end + after < shown.len() {
                end += after;
            } else {
                start = shown[..start].trim_end().len();
            }
        }
        plan(planned, clip, start, end, writing::join(mine));
    }
    Vec::new()
}

/// Whether a caption without spaces has one between `before` and `after`, as between "Apple," and "Google".
fn parts_latin(before: &str, after: &str) -> bool {
    let (last, first) = (before.chars().next_back(), after.chars().next());
    writing::spaced(before, after)
        && last.is_some_and(|c| c.is_alphanumeric() || writing::closes(c))
        && first.is_some_and(|c| c.is_alphanumeric() || writing::opens(c))
}

/// Whether `text` is written without spaces, so a word of it may be several phrases of a caption.
fn phrased(text: &str) -> bool {
    text.chars().any(writing::is_cjk)
}

/// Where `shown`, a caption without spaces, has word `index`, said at `at` of it. It cannot be looked for by its letters
/// alone, which may stand in other words too: as Nuzky made it, the caption is the words `here`, said in its time, one
/// after another. One trimmed since has it in what is said at that time by its own `timed` words, and one typed over
/// where its letters stand only once.
fn place_in(
    (shown, timed): (&str, &[CaptionWord]),
    at: i64,
    made: [&[TimelineWord]; 2],
    here: &[usize],
    index: usize,
) -> Option<(usize, usize)> {
    let nth = here.iter().position(|&i| i == index)?;
    let whole = made.iter().find_map(|words| {
        let words: Vec<_> = here
            .iter()
            .map(|&i| CaptionWord {
                text: words[i].text.trim().to_owned(),
                start_us: 0,
                end_us: 0,
                key: false,
                marked: None,
            })
            .collect();
        word_ranges(shown, &words).map(|ranges| (ranges[nth].start, ranges[nth].end))
    });
    whole.or_else(|| {
        let text = made[1][index].text.trim();
        let word = text.trim_matches(|c: char| !c.is_alphanumeric());
        let as_made = !timed.is_empty() && word_ranges(shown, timed).is_some();
        let now = spoken_word(shown, timed, at);
        let latin = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && !writing::is_cjk(c));
        let inside = |at: usize| latin(shown[..at].chars().next_back()) && latin(shown[at..].chars().next());
        let mut places = shown
            .match_indices(word)
            .map(|(start, word)| (start, start + word.len()))
            .filter(|&(start, end)| !inside(start) && !inside(end))
            .filter(|&(start, end)| !as_made || now.as_ref().is_some_and(|now| start < now.end && now.start < end));
        let (start, end) = places.next().filter(|_| places.next().is_none())?;
        // With the punctuation the word has in the transcript, which a correction may change too.
        let (lead, trail) = text.split_once(word)?;
        match shown[..start].ends_with(lead) && shown[end..].starts_with(trail) {
            true => Some((start - lead.len(), end + trail.len())),
            false => Some((start, end)),
        }
    })
}

/// Words of a caption text with their byte offsets; in writing without spaces they are the phrases it was made of.
fn tokens<'a>(text: &'a str, words: &[CaptionWord]) -> Vec<(usize, &'a str)> {
    if text.chars().any(writing::is_cjk)
        && let Some(ranges) = word_ranges(text, words)
        && !ranges.is_empty()
    {
        return ranges.into_iter().map(|range| (range.start, &text[range])).collect();
    }
    let start = text.as_ptr() as usize;
    writing::words(text).map(|word| (word.as_ptr() as usize - start, word)).collect()
}

/// A caption word that reads as Nuzky `made` it, as recognised or with the capital of a sentence, takes the correction as
/// it is. One edited by hand keeps its own punctuation around the corrected word and its capital first letter.
fn replaced(token: &str, made: [&str; 2], text: &str) -> String {
    if made.contains(&token) {
        return text.to_owned();
    }
    let edge = |c: char| !c.is_alphanumeric();
    let core = token.trim_matches(edge);
    let lead = &token[..token.len() - token.trim_start_matches(edge).len()];
    let trail = &token[lead.len() + core.len()..];
    let mut new = text.trim_matches(edge).to_owned();
    if core.starts_with(char::is_uppercase)
        && let Some(first) = new.chars().next()
        && first.is_lowercase()
    {
        new = first.to_uppercase().chain(new.chars().skip(1)).collect();
    }
    format!("{lead}{new}{trail}")
}

pub struct Cut {
    pub edit: EditCmd,
    pub ranges: Vec<TimeRange>,
    /// The project once cut, and where its words are then.
    pub preview: Project,
    pub words: Vec<TimelineWord>,
}

/// One ripple edit removing `ranges`, checked to remove exactly the words they cover. A track kept in place that
/// plays words, such as a voice-over, is cut too, so its words go and it stays with the picture.
pub fn plan_cut(project: &Project, derived: &Derived, ranges: Vec<TimeRange>) -> Result<Cut> {
    let kept = kept_tracks(project, derived);
    planned_cut(project, derived, ranges.clone(), EditCmd::RippleDeleteRanges { ranges, keep_track_ids: Some(kept) })
}

/// As `plan_cut`, keeping what each range takes out with its kind, so the transcript shows it struck through and it
/// can come back (`EditCmd::CutSpeech`).
pub fn plan_speech_cut(project: &Project, derived: &Derived, cuts: Vec<SpeechCutRange>) -> Result<Cut> {
    let ranges: Vec<TimeRange> = cuts.iter().map(|c| TimeRange { start_us: c.start_us, end_us: c.end_us }).collect();
    planned_cut(project, derived, ranges, EditCmd::CutSpeech { cuts, keep_track_ids: kept_tracks(project, derived) })
}

fn kept_tracks(project: &Project, derived: &Derived) -> Vec<String> {
    let speaking: HashSet<&str> = derived.words.iter().map(|w| w.clip_id.as_str()).collect();
    project
        .tracks
        .iter()
        .filter(|t| stays_in_place(t) && !t.clips.iter().any(|c| speaking.contains(c.id.as_str())))
        .map(|t| t.id.clone())
        .collect()
}

fn planned_cut(project: &Project, derived: &Derived, ranges: Vec<TimeRange>, edit: EditCmd) -> Result<Cut> {
    let cut_on = |id: &str| {
        derived
            .words
            .iter()
            .any(|w| w.clip_id == id && ranges.iter().any(|r| r.start_us < w.end_us && w.start_us < r.end_us))
    };
    if let Some(track) = project.tracks.iter().find(|t| t.locked && t.clips.iter().any(|c| cut_on(&c.id))) {
        bail!("EDIT_REJECTED: {}", refused(track));
    }
    let mut preview = project.clone();
    preview.apply(edit.clone()).context("EDIT_REJECTED: preview failed")?;
    nuzky_session::validate(&preview)?;
    let words = map_words(&preview, &derived.sources);
    let identities = |words: &[TimelineWord]| {
        let mut ids: Vec<_> = words.iter().map(|w| (w.asset_id.clone(), w.source_start_us, w.text.clone())).collect();
        ids.sort();
        ids
    };
    let retained: Vec<_> = derived
        .words
        .iter()
        .filter(|w| !ranges.iter().any(|r| r.start_us <= w.start_us && r.end_us >= w.end_us && w.start_us < r.end_us))
        .cloned()
        .collect();
    ensure!(
        identities(&words) == identities(&retained),
        "UNSAFE_CUT: kept tracks or sub-frame fragments would change the selected words"
    );
    Ok(Cut { edit, ranges, preview, words })
}

/// Captions of the timeline words in `look`, replacing the captions track when there is one. `keys` says
/// which words are key (`nuzky_analysis::key_words`), in the order of `words`.
pub fn caption_edit(
    words: &[TimelineWord],
    keys: &[bool],
    project: &Project,
    look: CaptionPreset,
    grouping: CaptionGrouping,
) -> Result<(EditCmd, usize)> {
    caption_edit_in(words, keys, project, look, grouping, None, TransformPatch::default())
}

/// The time the clips `ids` take on the timeline, the clips captions are made for.
pub fn clip_ranges(project: &Project, ids: &[String]) -> Result<Vec<TimeRange>> {
    ensure!(!ids.is_empty(), "NO_CLIPS: name at least one clip to caption");
    let ranges = ids
        .iter()
        .map(|id| {
            let clip = project
                .tracks
                .iter()
                .filter(|t| !t.is_captions())
                .flat_map(|t| &t.clips)
                .find(|c| &c.id == id)
                .with_context(|| format!("CLIP_NOT_FOUND: {id}. Select the clips again"))?;
            Ok(TimeRange { start_us: clip.start_us, end_us: clip.end_us() })
        })
        .collect::<Result<_>>()?;
    Ok(merge_ranges(ranges))
}

/// The heard files playing in `ranges`, the ones captions for them need transcribed.
pub fn heard_assets_in(project: &Project, ranges: &[TimeRange]) -> HashSet<String> {
    project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .filter(|(track, clip)| {
            is_heard(project, track, clip)
                && ranges.iter().any(|r| clip.start_us < r.end_us && r.start_us < clip.end_us())
        })
        .filter_map(|(_, clip)| match &clip.content {
            ClipContent::Media { asset_id, .. } => Some(asset_id.clone()),
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => None,
        })
        .collect()
}

/// Whether `next` goes on with the speech of `clip`: right after it from later in the same file, as a cut pause leaves
/// it, so a caption may run over the cut between them.
fn speaks_on(clip: &Clip, next: &Clip, frame_us: i64) -> bool {
    let (
        ClipContent::Media { asset_id, source_in_us, speed, reverse: false, .. },
        ClipContent::Media { asset_id: next_asset, source_in_us: next_in, reverse: false, .. },
    ) = (&clip.content, &next.content)
    else {
        return false;
    };
    let source_end = *source_in_us + (clip.duration_us as f64 * f64::from(*speed)) as i64;
    asset_id == next_asset
        && clip.reading == next.reading
        && next.start_us - clip.end_us() < frame_us
        && *next_in + frame_us >= source_end
}

/// As `caption_edit`, only for the words starting in `scope` when given: the captions starting there are replaced
/// and the others kept, so new captions end with their range and leave room for a kept caption that reaches in. What
/// `place` leaves out is where the captions they replace were moved to, else the layout of the canvas.
pub fn caption_edit_in(
    words: &[TimelineWord],
    keys: &[bool],
    project: &Project,
    look: CaptionPreset,
    grouping: CaptionGrouping,
    scope: Option<&[TimeRange]>,
    place: TransformPatch,
) -> Result<(EditCmd, usize)> {
    ensure!(grouping.max_words > 0 && grouping.max_chars > 0, "INVALID_GROUPING: caption limits must be positive");
    let range_of = |t: i64| scope.map(|ranges| ranges.iter().find(|r| r.start_us <= t && t < r.end_us));
    let language = Language::of(words.iter().map(|w| w.text.as_str()));
    let (words, keys): (Vec<TimelineWord>, Vec<bool>) = words
        .iter()
        .zip(keys.iter().copied().chain(std::iter::repeat(false)))
        .filter(|(w, _)| range_of(w.start_us) != Some(None))
        .map(|(w, key)| (w.clone(), key))
        .unzip();
    let (words, keys) = (&words[..], &keys[..]);
    let mut segments = Vec::new();
    let min_caption_us = project.frame_duration_us().ceil() as i64;
    let keyed: HashSet<(&str, i64)> =
        words.iter().zip(keys).filter(|(_, key)| **key).map(|(w, _)| (w.clip_id.as_str(), w.start_us)).collect();
    let place = placed(place, project, scope);
    let layout = caption_layout(&project.canvas);
    let max_width =
        crate::caption_choices::wrap_width(&look.style, &project.canvas, place.scale.unwrap_or(layout.scale));
    let max_lines = look.style.max_lines.or(grouping.max_lines).map_or(usize::MAX, usize::from);
    let mut widths: HashMap<String, f32> = HashMap::new();
    let mut by_clip: HashMap<&str, Vec<&TimelineWord>> = HashMap::new();
    for word in words {
        by_clip.entry(&word.clip_id).or_default().push(word);
    }
    for clips in project.tracks.iter().flat_map(|t| t.clips.chunk_by(|a, b| speaks_on(a, b, min_caption_us))) {
        let said: Vec<&TimelineWord> = clips
            .iter()
            .filter(|c| c.duration_us >= min_caption_us)
            .filter_map(|c| by_clip.get(c.id.as_str()))
            .flatten()
            .copied()
            .collect();
        let (Some(first), Some(last)) = (clips.first(), clips.last()) else { continue };
        let cuts: Vec<i64> = clips[1..].iter().map(|c| c.start_us).collect();
        let reading = match &first.content {
            ClipContent::Media { asset_id, .. } if project.asset(asset_id).is_some_and(|a| a.speech.is_some()) => {
                first.reading_id().map(str::to_owned)
            }
            _ => None,
        };
        // Each range of the scope is captioned on its own, so no caption runs from one into the next.
        for part in said.chunk_by(|a, b| range_of(a.start_us) == range_of(b.start_us)) {
            let (from, to) = match range_of(part[0].start_us) {
                Some(Some(r)) => (r.start_us.max(first.start_us), r.end_us.min(last.end_us())),
                _ => (first.start_us, last.end_us()),
            };
            let spoken: Vec<Word> = part
                .iter()
                .map(|w| Word {
                    start_us: w.start_us,
                    end_us: w.end_us,
                    text: w.text.clone(),
                    probability: w.probability,
                })
                .collect();
            let mut grouped = {
                let width = &mut |text: &str| match widths.get(text) {
                    Some(width) => *width,
                    None => {
                        let width = crate::fonts::line_width(text, &look.style);
                        widths.insert(text.to_owned(), width);
                        width
                    }
                };
                let wrap = Wrap { width, max_width, max_lines };
                group_words(&spoken, &cuts, grouping, language, min_caption_us, Some(wrap))
            };
            for segment in &mut grouped {
                segment.reading.clone_from(&reading);
                for word in &mut segment.words {
                    // A part of a word split over captions starts inside that word.
                    let said = part.partition_point(|w| w.start_us <= word.start_us).saturating_sub(1);
                    word.key = keyed.contains(&(part[said].clip_id.as_str(), part[said].start_us));
                }
                segment.end_us = segment.end_us.min(to);
                // The engine enforces a one-frame minimum; borrow time before a short tail word.
                segment.start_us = segment.start_us.min(segment.end_us - min_caption_us).max(from);
            }
            segments.extend(grouped.into_iter().filter(|s| s.end_us > s.start_us));
        }
    }
    let tracks: Vec<_> = project.tracks.iter().filter(|t| t.is_speech_captions()).collect();
    ensure!(
        tracks.len() <= 1,
        "AMBIGUOUS_CAPTIONS: multiple caption tracks of the speech; use explicit replaceCaptions"
    );
    if scope.is_some() {
        let kept: Vec<&Clip> =
            tracks.iter().flat_map(|t| &t.clips).filter(|c| range_of(c.start_us) == Some(None)).collect();
        for segment in &mut segments {
            for clip in &kept {
                if clip.start_us <= segment.start_us {
                    segment.start_us = segment.start_us.max(clip.end_us());
                } else {
                    segment.end_us = segment.end_us.min(clip.start_us);
                }
            }
        }
        segments.retain(|s| s.end_us - s.start_us >= min_caption_us && range_of(s.start_us) != Some(None));
        ensure!(!segments.is_empty(), "NO_CAPTIONS: no speech in the selected clips");
    }
    segments.sort_by_key(|s| s.start_us);
    let count = segments.len();
    ensure!(count > 0, "NO_CAPTIONS: no transcript words in retained media");
    let CaptionPreset { style, anim_in, anim_out, .. } = look;
    let transform = (place != TransformPatch::default()).then_some(place);
    let edit = match tracks.first() {
        Some(track) => EditCmd::ReplaceCaptions {
            track_id: track.id.clone(),
            segments,
            style,
            anim_in,
            anim_out,
            transform,
            ranges: scope.map(<[TimeRange]>::to_vec),
        },
        None => EditCmd::AddCaptions { segments, style, anim_in, anim_out, transform, translation: None },
    };
    Ok((edit, count))
}

/// `place` with what it leaves out from the captions of the speech there, when they were moved off their layout or some
/// of them stay beside the ones made for `scope`, so all of them share one place; without captions, where the project's
/// template has them.
fn placed(place: TransformPatch, project: &Project, scope: Option<&[TimeRange]>) -> TransformPatch {
    let Some(track) = project.tracks.iter().find(|t| t.is_speech_captions()) else {
        let Some(look) = &project.caption_look else { return place };
        let was = &look.transform;
        return TransformPatch {
            x: place.x.or(Some(was.x)),
            y: place.y.or(Some(was.y)),
            scale: place.scale.or(Some(was.scale)),
            rotation: place.rotation.or(Some(was.rotation)),
            opacity: place.opacity,
        };
    };
    let some_stay = scope.is_some_and(|ranges| {
        track.clips.iter().any(|c| !ranges.iter().any(|r| r.start_us <= c.start_us && c.start_us < r.end_us))
    });
    let Some(was) = placement(track).filter(|was| some_stay || !crate::caption_choices::unmoved(was, &project.canvas))
    else {
        return place;
    };
    TransformPatch {
        x: place.x.or(was.x),
        y: place.y.or(was.y),
        scale: place.scale.or(was.scale),
        rotation: place.rotation.or(was.rotation),
        opacity: place.opacity.or(was.opacity),
    }
}

/// Where the captions of `track` sit, so captions made again land there: the place most of its captions without
/// keyframes share, so one caption moved alone does not move them all. Hidden captions have no say in the
/// opacity, so one hidden on its own, even where it ties or is the only one without keyframes, hides none.
pub(crate) fn placement(track: &Track) -> Option<TransformPatch> {
    let transforms: Vec<_> = track
        .clips
        .iter()
        .filter(|c| c.keyframes.is_empty())
        .filter_map(|c| match &c.content {
            ClipContent::Text { transform, .. } => Some(transform),
            ClipContent::Media { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => None,
        })
        .collect();
    let [x, y, scale, rotation] = most_common(transforms.iter().map(|t| [t.x, t.y, t.scale, t.rotation]))?;
    Some(TransformPatch {
        x: Some(x),
        y: Some(y),
        scale: Some(scale),
        rotation: Some(rotation),
        opacity: most_common(transforms.iter().map(|t| t.opacity).filter(|&opacity| opacity > 0.0)),
    })
}

/// The value most of `values` share, the earliest on a tie.
fn most_common<T: PartialEq + Copy>(values: impl Iterator<Item = T>) -> Option<T> {
    let values: Vec<T> = values.collect();
    // The last of equal maxima comes first backwards.
    values.iter().rev().max_by_key(|value| values.iter().filter(|other| other == value).count()).copied()
}

/// Captions without a height of their own go where they hide no face, no text in the picture and none of the project's
/// titles; those `asked` for a place are moved into the title safe area when they reach out of it, which it answers.
/// Looking is a help, not a condition: when it fails or takes too long, they go to the usual place.
pub(crate) fn keep_clear(edit: &mut EditCmd, project: &Project, asked: bool, cancel: &AtomicBool) -> bool {
    let place = |edit: &EditCmd| match edit {
        EditCmd::AddCaptions { transform, .. } | EditCmd::ReplaceCaptions { transform, .. } => {
            transform.unwrap_or_default()
        }
        _ => TransformPatch::default(),
    };
    let put = |edit: &mut EditCmd, place: TransformPatch| {
        if let EditCmd::AddCaptions { transform, .. } | EditCmd::ReplaceCaptions { transform, .. } = edit {
            *transform = Some(place);
        }
    };
    let was = place(edit);
    if was.y.is_none() {
        let models = nuzky_analysis::models_dir();
        match nuzky_vision::caption_place::caption_height(project, edit, &models, PLACE_WITHIN, cancel) {
            Ok(Some(y)) => put(edit, TransformPatch { y: Some(y), ..was }),
            Ok(None) => {}
            Err(error) => log::warn!("captions go to the usual place: {error:#}"),
        }
    } else if asked && let Ok(Some([x, y])) = nuzky_vision::caption_place::inside(project, edit) {
        put(edit, TransformPatch { x: Some(x), y: Some(y), ..was });
        return true;
    }
    false
}

/// The texts of the captions `edit` makes, one after another, so an agent need not read the project to see them; the
/// start of them when they are long.
pub(crate) fn caption_texts(edit: &EditCmd) -> String {
    let (EditCmd::AddCaptions { segments, .. } | EditCmd::ReplaceCaptions { segments, .. }) = edit else {
        return String::new();
    };
    let mut texts = String::new();
    for segment in segments {
        if texts.len() + segment.text.len() > MOST_TEXT {
            return texts + " | …";
        }
        texts += if texts.is_empty() { "" } else { " | " };
        texts += &segment.text;
    }
    texts
}

const MOST_TEXT: usize = 2_000;

const PLACE_WITHIN: std::time::Duration = std::time::Duration::from_secs(6);

pub fn prepare_captions(
    view: &nuzky_session::SessionState,
    derived: &Derived,
    look: CaptionPreset,
    grouping: CaptionGrouping,
    ranges: Option<&[TimeRange]>,
    cache: &Path,
    cancel: &AtomicBool,
) -> Result<(EditCmd, usize)> {
    let language = spoken_language(derived);
    ensure_drawn(language.as_deref())?;
    let energy = nuzky_analysis::prepared_word_energy(&view.project, &derived.words, &derived.sources, cache)?;
    let keys = nuzky_analysis::key_words(&derived.words, &energy);
    let (mut edit, count) = caption_edit_in(
        &derived.caption_words(),
        &keys,
        &view.project,
        in_language(look, language),
        grouping,
        ranges,
        TransformPatch::default(),
    )?;
    keep_clear(&mut edit, &view.project, false, cancel);
    Ok((edit, count))
}

/// Refuses captions in a language this device has no font for, as they would come out empty.
pub fn ensure_drawn(language: Option<&str>) -> Result<()> {
    let Some(code) = language.filter(|code| !nuzky_engine::text::draws_language(code)) else { return Ok(()) };
    let font = match code {
        "ja" => "Noto Sans JP",
        "ko" => "Noto Sans KR",
        "ar" => "Noto Sans Arabic",
        _ => "Noto Sans SC",
    };
    let name = nuzky_engine::model::language_name(code).unwrap_or(code);
    bail!("LANGUAGE_NOT_DRAWN: This device has no font for captions in {name}. Add {font}, or go on without captions.")
}

/// `look` for captions in `language`, whatever language the captions it was taken from are in.
pub fn in_language(mut look: CaptionPreset, language: Option<String>) -> CaptionPreset {
    look.style.language = language.filter(|language| draws_by_language(language));
    look
}

/// The language most heard files of `project` were recognised in, which names the captions of the speech.
pub fn heard_language(project: &Project, transcripts: &TranscriptStore) -> Result<Option<String>> {
    Ok(spoken_language(&derive(project, transcripts)?))
}

/// `heard_language` of a transcript already read.
pub fn spoken_language(derived: &Derived) -> Option<String> {
    let mut counts: Vec<(&String, usize)> = Vec::new();
    for language in derived.languages.values().filter(|l| *l != "auto") {
        match counts.iter_mut().find(|(l, _)| *l == language) {
            Some((_, n)) => *n += 1,
            None => counts.push((language, 1)),
        }
    }
    // The same language wins a tie every time.
    counts.sort();
    counts.into_iter().rev().max_by_key(|(_, n)| *n).map(|(l, _)| l.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use nuzky_engine::model::Asset;

    /// Stop in the moment a download is checked left a voice that looked downloaded and could not read.
    #[test]
    fn a_model_downloaded_whole_but_not_checked_is_still_missing() {
        let folder = std::env::temp_dir().join(format!("nuzky-unchecked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let model = folder.join("model.gguf");
        std::fs::write(folder.join("model.gguf.part"), [0; 100]).unwrap();
        assert_eq!(missing_model_bytes(&model, 100), 1);
        std::fs::rename(folder.join("model.gguf.part"), &model).unwrap();
        assert_eq!(missing_model_bytes(&model, 100), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_cuts_of_the_speaker_keep_pauses_apart() {
        let (mut project, sources) = fixture();
        let cut =
            serde_json::json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": 2_000_000, "endUs": 2_400_000}]});
        project.apply(serde_json::from_value(cut).unwrap()).unwrap();
        let mut derived = Derived::new(&project, sources, Vec::new());
        assert_eq!(speech_joins(&project, &derived), [2_000_000]);
        // B-roll under a voice-over: the words are another clip's.
        derived.words.iter_mut().for_each(|w| w.clip_id = "voice".into());
        assert!(speech_joins(&project, &derived).is_empty());
    }

    #[test]
    fn a_speaker_looking_for_words_is_not_cut_at_every_pause() {
        let word = |i: i64, start_us: i64, text: &str| TimelineWord {
            start_us,
            end_us: start_us + 300_000,
            text: text.into(),
            probability: 0.9,
            clip_id: "clip".into(),
            asset_id: "asset".into(),
            source_start_us: start_us + i,
        };
        // Pauses of 700, 900 and 700 ms with a word between, a full stop, then a dead pause of 2 s.
        let words =
            [(0, "yes"), (1_000_000, "this"), (2_200_000, "structure"), (3_200_000, "stands."), (4_200_000, "And")];
        let words: Vec<_> = words
            .iter()
            .enumerate()
            .map(|(i, (t, w))| word(i as i64, *t, w))
            .chain([word(9, 6_500_000, "so")])
            .collect();
        let cut = |start_us: i64, end_us: i64| TimeRange { start_us, end_us };
        let (first, second, third) = (cut(400_000, 800_000), cut(1_400_000, 2_100_000), cut(2_600_000, 3_100_000));
        let (sentence, dead) = (cut(3_700_000, 4_000_000), cut(4_700_000, 6_300_000));
        let kept = spread_out(&words, &[], &[], vec![first, second, third, sentence, dead]);
        assert_eq!(kept, [second, sentence, dead], "only what lies 1.5 s from another cut goes, or is dead");
        assert_eq!(spread_out(&words[..4], &[], &[], vec![first, second, third]), [second], "then the longest");
        let said = cut(900_000, 1_350_000);
        assert_eq!(spread_out(&words, &[], &[], vec![said, second]), [said], "words that go always go");
        assert!(spread_out(&words, &[], &[1_000_000], vec![first, second]).is_empty(), "nor beside a cut made before");
        let end = cut(6_900_000, 7_500_000);
        assert_eq!(spread_out(&words, &[], &[6_600_000], vec![end]), [end], "the silence after the last word goes");
        let mut joined = words.clone();
        joined[2].clip_id = "other".into();
        assert_eq!(spread_out(&joined, &[], &[1_900_000], vec![second]), [second], "and so does the one at a join");
    }

    pub fn fixture() -> (Project, HashMap<String, Vec<Word>>) {
        let mut project = Project::new("speech test");
        project
            .apply(EditCmd::AddAssets {
                assets: vec![Asset {
                    id: "talk".into(),
                    name: "talk".into(),
                    path: std::env::temp_dir().join("talk.mov").to_string_lossy().into(),
                    duration_us: 10_000_000,
                    width: 1080,
                    height: 1920,
                    fps: 30.0,
                    has_audio: true,
                    ..Asset::default()
                }],
            })
            .unwrap();
        project.apply(EditCmd::AddClip { asset_id: "talk".into(), start_us: None, track_id: None }).unwrap();
        let words = (0..8)
            .map(|i| Word {
                start_us: 500_000 + i * 1_000_000,
                end_us: 900_000 + i * 1_000_000,
                text: format!("word{i}{}", if i % 3 == 2 { "." } else { "" }),
                probability: 0.95,
            })
            .collect();
        (project, HashMap::from([("talk".into(), words)]))
    }

    /// A cut from the transcript keeps its kind and lists the words it took where it lies, also after a later cut moved
    /// it, with the project's corrections; once back, the words read live again and the cut is gone.
    #[test]
    fn a_speech_cut_lists_its_words_where_it_lies_and_comes_back() {
        let (mut project, sources) = fixture();
        project.word_corrections.push(WordCorrection {
            asset_id: "talk".into(),
            source_start_us: 3_500_000,
            original: "word3".into(),
            text: "Fixed".into(),
        });
        let derived = Derived::new(&project, sources.clone(), Vec::new());
        let ranges = tight_ranges(&project, &derived, Some(&[[3, 4]]), CUT_LEVELS[2], false, &[]).unwrap();
        let kinds = vec![None, None, None, Some(CutKind::Filler), Some(CutKind::Filler), None, None, None];
        let cuts = cut_kinds(&derived, ranges, &[], &kinds);
        assert_eq!(cuts.iter().map(|c| c.kind).collect::<Vec<_>>(), [CutKind::Filler]);
        let plan = plan_speech_cut(&project, &derived, cuts).unwrap();
        project.apply(plan.edit).unwrap();
        let derived = Derived::new(&project, sources.clone(), Vec::new());
        let views = cut_views(&project, &derived);
        let at = derived.words[2].end_us + AFTER_WORD_US;
        assert_eq!(
            views.iter().map(|v| (v.kind, v.at_us, v.words.clone())).collect::<Vec<_>>(),
            [(CutKind::Filler, at, vec!["Fixed".to_owned(), "word4".to_owned()])]
        );

        // A later cut before it moves it with the words around it; a pause shortened is a pause.
        let ranges = tight_ranges(&project, &derived, Some(&[[0, 0]]), CUT_LEVELS[2], false, &[]).unwrap();
        let cuts = cut_kinds(&derived, ranges, &[], &[]);
        assert_eq!(cuts.iter().map(|c| c.kind).collect::<Vec<_>>(), [CutKind::Manual]);
        project.apply(plan_speech_cut(&project, &derived, cuts).unwrap().edit).unwrap();
        let derived = Derived::new(&project, sources.clone(), Vec::new());
        let views = cut_views(&project, &derived);
        assert_eq!(views.len(), 2);
        assert_eq!(views[1].at_us, derived.words[1].end_us + AFTER_WORD_US, "the first cut moved with its words");
        assert_eq!(views[0].words, ["word0"]);
        let shorter = cut_kinds(&derived, vec![TimeRange { start_us: 0, end_us: 100_000 }], &[], &[]);
        assert_eq!(shorter[0].kind, CutKind::Pause);

        let ids = views.iter().map(|v| v.id.clone()).collect();
        project.apply(EditCmd::RestoreSpeechCuts { ids }).unwrap();
        let derived = Derived::new(&project, sources, Vec::new());
        assert!(cut_views(&project, &derived).is_empty() && project.speech_cuts.is_empty());
        assert_eq!(
            derived.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>()[..5],
            ["word0", "word1", "word2.", "Fixed", "word4"]
        );
        assert_eq!(project.duration_us(), 10_000_000);
    }

    #[test]
    fn pauses_and_cuts_never_touch_clips_without_words() {
        let (mut project, mut sources) = fixture();
        project
            .apply(EditCmd::AddAssets {
                assets: vec![Asset {
                    id: "broll".into(),
                    name: "broll".into(),
                    path: std::env::temp_dir().join("broll.mov").to_string_lossy().into(),
                    duration_us: 6_000_000,
                    width: 1080,
                    height: 1920,
                    fps: 30.0,
                    has_audio: true,
                    ..Asset::default()
                }],
            })
            .unwrap();
        // B-roll with ambient sound between two takes, and again on an overlay over the end.
        let take = project.tracks[0].clips[0].id.clone();
        project.apply(EditCmd::SplitClip { clip_id: take, at_us: 5_000_000 }).unwrap();
        project
            .apply(EditCmd::AddClip { asset_id: "broll".into(), start_us: Some(5_000_000), track_id: None })
            .unwrap();
        let mut overlay = project.tracks[0].clips[1].clone();
        (overlay.id, overlay.start_us) = ("overlay".into(), 14_000_000);
        project.tracks.push(nuzky_engine::model::Track {
            id: "over".into(),
            kind: TrackKind::Video,
            name: "Overlay".into(),
            muted: false,
            hidden: false,
            keep_in_place: false,
            locked: false,
            clips: vec![overlay],
            translation: None,
        });
        sources.insert("broll".into(), vec![]);
        let derived = Derived::new(&project, sources, vec![]);
        let main = |p: &Project| p.tracks[0].clips.iter().map(|c| (c.start_us, c.end_us())).collect::<Vec<_>>();
        assert_eq!(main(&project), [(0, 5_000_000), (5_000_000, 11_000_000), (11_000_000, 16_000_000)]);
        let found = tight_pauses(&project, &derived, Tightness::pauses(300_000)).unwrap();
        assert!(
            found.iter().all(|p| p.end_us <= 5_000_000 || p.start_us >= 11_000_000 && p.end_us <= 16_000_000),
            "{found:?}"
        );
        // The take after the B-roll starts with 0.5 s of silence, not the 6.6 s since the last word.
        assert!(found.contains(&Pause {
            start_us: 11_000_000,
            end_us: 11_350_000,
            gap_us: 500_000,
            removes_us: 350_000
        }));
        for ranges in [
            found.iter().map(|p| TimeRange { start_us: p.start_us, end_us: p.end_us }).collect(),
            tight_ranges(&project, &derived, Some(&[[4, 5]]), CUT_LEVELS[2], false, &[]).unwrap(),
        ] {
            let cut = plan_cut(&project, &derived, ranges).unwrap();
            let main = &cut.preview.tracks[0].clips;
            let broll: Vec<_> = main
                .iter()
                .filter(|c| matches!(&c.content, ClipContent::Media { asset_id, .. } if asset_id == "broll"))
                .map(|c| c.duration_us)
                .collect();
            assert_eq!(broll, [6_000_000]);
            let over = cut.preview.tracks[1].clips.last().unwrap();
            assert_eq!(over.end_us() - main.last().unwrap().end_us(), 4_000_000);
        }
    }

    #[test]
    fn words_recognition_left_out_stay_in_the_pause_they_are_heard_in() {
        let (project, mut sources) = fixture();
        let word =
            |start_us, text: &str| Word { start_us, end_us: start_us + 400_000, text: text.into(), probability: 1.0 };
        sources.insert("talk".into(), vec![word(0, "first"), word(3_400_000, "second")]);
        let mut derived = Derived::new(&project, sources, vec![]);
        derived.unwritten.insert("talk".into(), vec![TimeRange { start_us: 1_200_000, end_us: 2_200_000 }]);
        let taken = |ranges: &[TimeRange]| ranges.iter().any(|r| r.start_us < 2_200_000 && 1_200_000 < r.end_us);
        let ranges = tight_ranges(&project, &derived, None, Tightness::pauses(300_000), true, &[]).unwrap();
        assert!(!taken(&ranges) && ranges.iter().any(|r| r.end_us <= 1_200_000), "{ranges:?}");
        let pauses = tight_pauses(&project, &derived, Tightness::pauses(300_000)).unwrap();
        plan_speed_up(
            &project,
            &derived,
            pauses.iter().map(|p| TimeRange { start_us: p.start_us, end_us: p.end_us }).collect(),
            4.0,
        )
        .unwrap();
        assert!(!pauses.iter().any(|p| taken(&[TimeRange { start_us: p.start_us, end_us: p.end_us }])), "{pauses:?}");
        let deleted =
            tight_ranges(&project, &derived, Some(&[[0, 1]]), Tightness::pauses(300_000), false, &[]).unwrap();
        assert!(taken(&deleted), "deleting the words on both sides takes what is between them: {deleted:?}");
        let apart = [[0, 0], [1, 1]];
        let keep =
            shaped_cut(&project, &derived, None, Some(&apart), Some(PauseCut::every(300_000)), &[], [None; 2], SHAPE);
        assert!(!taken(&keep.unwrap().0), "both words stay, however they were listed");
        let cut = plan_cut(&project, &derived, ranges).unwrap();
        let after = derived.on(&cut.preview);
        let gone = tight_ranges(&cut.preview, &after, Some(&apart), Tightness::pauses(300_000), false, &[]).unwrap();
        let left = plan_cut(&cut.preview, &after, gone).unwrap().preview;
        assert!(after.unwritten_on(&left).is_empty(), "nothing of it stays once its pauses were cut before");
        // Nor does a deleted word take the ones right beside it.
        let mut beside = derived.sources.clone();
        beside.insert("talk".into(), vec![word(0, "a"), word(1_000_000, "b"), word(4_000_000, "c")]);
        let mut beside = Derived::new(&project, beside, vec![]);
        for (start_us, end_us) in [(1_460_000, 1_860_000), (1_460_000, 2_460_000), (540_000, 940_000)] {
            beside.unwritten.insert("talk".into(), vec![TimeRange { start_us, end_us }]);
            let gone =
                tight_ranges(&project, &beside, Some(&[[1, 1]]), Tightness::pauses(300_000), false, &[]).unwrap();
            assert!(gone.iter().any(|r| r.start_us <= 1_000_000 && 1_400_000 <= r.end_us), "{gone:?}");
            assert!(!gone.iter().any(|r| r.start_us < end_us && start_us < r.end_us), "{gone:?}");
        }
        // Left out while somebody on another track speaks, they do not keep a word of theirs that is deleted.
        let mut two = project.clone();
        let other = Asset { id: "other".into(), kind: nuzky_engine::model::AssetKind::Audio, ..two.assets[0].clone() };
        two.apply(EditCmd::AddAssets { assets: vec![other] }).unwrap();
        two.apply(EditCmd::AddClip { asset_id: "other".into(), start_us: Some(0), track_id: None }).unwrap();
        let mut sources = derived.sources.clone();
        sources.insert("other".into(), (1..5).map(|i| word(i * 1_000_000, "b")).collect());
        sources.insert("talk".into(), vec![word(0, "first"), word(8_000_000, "second")]);
        for (start_us, end_us) in [(1_900_000, 3_500_000), (1_900_000, 2_500_000), (2_250_000, 3_500_000)] {
            let mut both = Derived::new(&two, sources.clone(), vec![]);
            both.unwritten.insert("talk".into(), vec![TimeRange { start_us, end_us }]);
            let gone = tight_ranges(&two, &both, Some(&[[2, 2]]), Tightness::pauses(300_000), false, &[]).unwrap();
            assert!(gone.iter().any(|r| r.start_us <= 2_000_000 && 2_400_000 <= r.end_us), "{gone:?}");
            assert!(end_us < 3_000_000 || !gone.iter().any(|r| r.end_us > 2_600_000), "the rest stays: {gone:?}");
        }
        let mut both = Derived::new(&two, sources.clone(), vec![]);
        both.unwritten.insert("talk".into(), vec![TimeRange { start_us: 4_500_000, end_us: 7_500_000 }]);
        let heard = Hesitation { start_us: 5_500_000, end_us: 5_900_000, after_word: 4 };
        let gone = tight_ranges(&two, &both, None, Tightness::pauses(300_000), false, &[heard]).unwrap();
        assert!(gone.iter().any(|r| r.start_us <= 5_500_000 && 5_900_000 <= r.end_us), "{gone:?}");
        // A shot parted by hand that holds more than the words left out stays when the words around it go.
        let mut parted = project.clone();
        for at_us in [1_000_000, 2_800_000] {
            let clip = parted.tracks[0].clips.iter().find(|c| c.contains(at_us)).unwrap().id.clone();
            parted.apply(EditCmd::SplitClip { clip_id: clip, at_us }).unwrap();
        }
        let shown = derived.on(&parted);
        let gone = tight_ranges(&parted, &shown, Some(&apart), Tightness::pauses(300_000), false, &[]).unwrap();
        assert!(!gone.iter().any(|r| r.start_us <= 1_200_000 && 2_200_000 <= r.end_us), "{gone:?}");
    }

    /// A second take that speaks from its first moment: shortening the pause between the takes
    /// keeps its length next to the last word of the first take, not as a sliver of its end.
    #[test]
    fn a_take_that_speaks_at_once_leaves_no_sliver_of_the_take_before() {
        let (mut project, mut sources) = fixture();
        let mut next = project.assets[0].clone();
        (next.id, next.path, next.duration_us) =
            ("next".into(), std::env::temp_dir().join("next.mov").to_string_lossy().into(), 3_000_000);
        project.apply(EditCmd::AddAssets { assets: vec![next] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "next".into(), start_us: None, track_id: None }).unwrap();
        let word =
            |start_us, text: &str| Word { start_us, end_us: start_us + 400_000, text: text.into(), probability: 1.0 };
        sources.insert("next".into(), vec![word(0, "next0"), word(1_000_000, "next1")]);
        let derived = Derived::new(&project, sources, vec![]);
        for (delete, last) in [(None, "word7"), (Some(&[[7, 7]][..]), "word6")] {
            let ranges = tight_ranges(&project, &derived, delete, Tightness::pauses(300_000), true, &[]).unwrap();
            let cut = plan_cut(&project, &derived, ranges).unwrap();
            let main = &cut.preview.tracks[0].clips;
            assert!(main.iter().all(|c| c.duration_us >= 300_000), "{delete:?}: {main:?}");
            let words = map_words(&cut.preview, &derived.sources);
            let at = |text: &str| words.iter().find(|w| w.text == text).unwrap();
            assert_eq!(
                at("next0").start_us - at(last).end_us,
                if delete.is_none() { 300_000 } else { AFTER_WORD_US + BEFORE_WORD_US }
            );
        }
        let ranges = tight_ranges(&project, &derived, None, cut_level(1).unwrap(), true, &[]).unwrap();
        let cut = plan_cut(&project, &derived, ranges).unwrap();
        let words = map_words(&cut.preview, &derived.sources);
        let at = |text: &str| words.iter().find(|w| w.text == text).unwrap().start_us;
        assert_eq!(cut.preview.tracks[0].clips.len(), 2, "{:?}", cut.preview.tracks[0].clips);
        assert_eq!(at("next0") - (at("word7") + 400_000), 800_000);
    }

    /// The kept start of a word whose middle lies past the end of its clip is speech too: moving
    /// a pause cut onto the join must not swallow it.
    #[test]
    fn a_kept_piece_of_a_word_at_the_end_of_a_take_is_not_taken_for_a_sliver() {
        let (mut project, mut sources) = fixture();
        project
            .apply(EditCmd::RippleDeleteRanges {
                ranges: vec![TimeRange { start_us: 1_000_000, end_us: 10_000_000 }],
                keep_track_ids: None,
            })
            .unwrap();
        let mut next = project.assets[0].clone();
        (next.id, next.path, next.duration_us) =
            ("next".into(), std::env::temp_dir().join("next.mov").to_string_lossy().into(), 3_000_000);
        project.apply(EditCmd::AddAssets { assets: vec![next] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "next".into(), start_us: None, track_id: None }).unwrap();
        let word = |start_us, end_us, text: &str| Word { start_us, end_us, text: text.into(), probability: 1.0 };
        sources.insert("talk".into(), vec![word(200_000, 500_000, "first"), word(900_000, 1_300_000, "half")]);
        sources.insert("next".into(), vec![word(0, 400_000, "next0"), word(1_000_000, 1_400_000, "next1")]);
        let derived = Derived::new(&project, sources, vec![]);
        // "half" has its middle past the take's end, so only "first" is numbered in the take.
        assert_eq!(derived.words.iter().filter(|w| w.asset_id == "talk").count(), 1);
        let ranges = tight_ranges(&project, &derived, None, Tightness::pauses(300_000), true, &[]).unwrap();
        let cut = plan_cut(&project, &derived, ranges).unwrap();
        let plays = |from: i64, to: i64| {
            cut.preview.tracks[0].clips.iter().any(|clip| {
                let ClipContent::Media { asset_id, source_in_us, .. } = &clip.content else { return false };
                asset_id == "talk" && *source_in_us <= from && source_in_us + clip.duration_us >= to
            })
        };
        assert!(plays(900_000, 1_000_000), "the kept start of \"half\" still plays: {:?}", cut.ranges);
    }

    /// The end of a word that an earlier cut left at the start of a clip, with a pause after it: shortening the pause
    /// keeps enough of it there that no clip of two frames is left.
    #[test]
    fn a_kept_piece_of_a_word_is_no_clip_of_its_own() {
        let (mut project, mut sources) = fixture();
        project
            .apply(EditCmd::RippleDeleteRanges {
                ranges: vec![TimeRange { start_us: 2_000_000, end_us: 4_500_000 }],
                keep_track_ids: None,
            })
            .unwrap();
        let word = |start_us, end_us, text: &str| Word { start_us, end_us, text: text.into(), probability: 1.0 };
        // The silence before "channel.", the pause up to the piece, and what is left of the one after it.
        for (next, pauses) in [(5_140_000, 2), (6_500_000, 3)] {
            let words = vec![
                word(1_170_000, 1_590_000, "channel."),
                word(4_015_000, 4_580_000, "laptop."),
                word(next, next + 260_000, "First"),
                word(next + 320_000, 10_000_000, "we"),
            ];
            sources.insert("talk".into(), words);
            let derived = Derived::new(&project, sources.clone(), vec![]);
            let ranges =
                tight_ranges(&project, &derived, None, cut_level(DEFAULT_CUT_LEVEL).unwrap(), true, &[]).unwrap();
            assert_eq!(ranges.len(), pauses, "{ranges:?}");
            let cut = plan_cut(&project, &derived, ranges).unwrap();
            let main = &cut.preview.tracks[0].clips;
            assert!(main.iter().all(|clip| clip.duration_us >= SLIVER_US), "{main:?}");
            let kept = main.iter().any(
                |clip| matches!(&clip.content, ClipContent::Media { source_in_us, .. } if *source_in_us == 4_500_000),
            );
            assert!(kept, "the end of \"laptop.\" still plays: {main:?}");
        }
    }

    /// "To je to." as a karaoke caption whose first word was trimmed off: correcting the last word
    /// changes the last word, not the first one still in the text.
    #[test]
    fn a_correction_finds_its_word_in_a_trimmed_karaoke_caption_by_time() {
        let (mut project, mut sources) = fixture();
        let word =
            |start_us, text: &str| Word { start_us, end_us: start_us + 400_000, text: text.into(), probability: 1.0 };
        sources.insert("talk".into(), vec![word(500_000, "To"), word(1_500_000, "je"), word(2_500_000, "to.")]);
        let timed = |text: &str, start_us| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 400_000,
            key: false,
            marked: None,
        };
        let segment = nuzky_engine::edit::CaptionSegment {
            start_us: 400_000,
            end_us: 3_000_000,
            text: "To je to.".into(),
            // Timeline times, as built from the transcript.
            words: vec![timed("To", 500_000), timed("je", 1_500_000), timed("to.", 2_500_000)],
            reading: None,
        };
        project
            .apply(EditCmd::AddCaptions {
                segments: vec![segment],
                style: crate::params::default_look().style,
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap();
        let caption = project.tracks.iter().find(|t| t.is_captions()).unwrap().clips[0].id.clone();
        project
            .apply(EditCmd::TrimClip {
                clip_id: caption,
                start_us: 1_000_000,
                duration_us: 2_000_000,
                source_in_us: None,
            })
            .unwrap();
        let derived = Derived::new(&project, sources, vec![]);
        let last = derived.words.iter().position(|w| w.text == "to.").unwrap();
        let (changed, _) = caption_corrections(&project, &derived, &[(last, "tu.")]);
        assert_eq!(changed.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["To je tu."]);
    }

    #[test]
    fn every_selection_preserves_whole_words_and_keep_equals_delete() {
        let (project, sources) = fixture();
        let derived = Derived::new(&project, sources.clone(), vec![]);
        let words = &derived.words;
        let pause = Some(PauseCut::every(300_000));
        for mask in 0..256 {
            let keep: Vec<_> = (0..8).filter(|i| mask & (1 << i) != 0).map(|i| [i, i]).collect();
            let delete: Vec<_> = (0..8).filter(|i| mask & (1 << i) == 0).map(|i| [i, i]).collect();
            let ranges = speech_cut(&project, &derived, None, Some(&keep), pause, &[], [None, None]).unwrap().0;
            let other = speech_cut(&project, &derived, Some(&delete), None, pause, &[], [None, None]).unwrap().0;
            assert_eq!(serde_json::to_value(&ranges).unwrap(), serde_json::to_value(other).unwrap());
            for range in &ranges {
                for boundary in [range.start_us, range.end_us] {
                    assert!(words.iter().all(|w| boundary <= w.start_us || boundary >= w.end_us));
                }
            }
            let mut result = project.clone();
            result.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
            let actual = map_words(&result, &sources);
            assert_eq!(
                actual.iter().map(|w| &w.text).collect::<Vec<_>>(),
                keep.iter().map(|r| &words[r[0]].text).collect::<Vec<_>>()
            );
            assert!(actual.iter().all(|w| w.end_us - w.start_us == 400_000));
        }
    }

    #[test]
    fn shorten_pauses_and_trim_edges() {
        let (mut project, sources) = fixture();
        let derived = Derived::new(&project, sources.clone(), vec![]);
        let ranges = tight_ranges(&project, &derived, None, Tightness::pauses(300_000), true, &[]).unwrap();
        project.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
        let words = map_words(&project, &sources);
        assert_eq!(words[0].start_us, BEFORE_WORD_US);
        assert!(words.windows(2).all(|p| p[1].start_us - p[0].end_us == 300_000));
        assert_eq!(project.duration_us() - words.last().unwrap().end_us, AFTER_WORD_US);
    }

    #[test]
    fn get_transcript_and_captions_follow_cuts_speed_and_detached_sound() {
        let (mut project, sources) = fixture();
        project
            .apply(EditCmd::RippleDeleteRanges {
                ranges: vec![TimeRange { start_us: 3_000_000, end_us: 6_000_000 }],
                keep_track_ids: None,
            })
            .unwrap();
        let id = project.tracks[0].clips[1].id.clone();
        project.apply(serde_json::from_value(json!({"type":"updateClip","clipId":id,"speed":2})).unwrap()).unwrap();
        project.apply(EditCmd::DetachAudio { clip_id: id }).unwrap();
        let words = map_words(&project, &sources);
        assert_eq!(words.len(), 5);
        assert_eq!(words[3].start_us, 3_250_000);
        let mut derived = Derived { sources, words: words.clone(), ..Derived::default() };
        derived.words[3].probability = 0.41;
        let read = |range, every_word| {
            let sped = [SpedPause { start_us: 3_600_000, end_us: 3_700_000, speed: 4.0, was_us: 400_000 }];
            read_sentences(&derived, &sped, Some(range), every_word).unwrap().into_iter().map(|s| s.text).collect()
        };
        let said: Vec<String> = read([3_000_000, 5_000_000], true);
        assert_eq!(
            said,
            [
                "2 2500000-2900000 word2. (pause 350000)",
                "3 3250000-3450000?0.41 word6 (pause 300000, sped up 4x)\n4 3750000-3950000 word7"
            ]
        );
        let whole: Vec<String> = read([3_000_000, 5_000_000], false);
        assert_eq!(whole, ["3-4 3250000-3950000 word6 word7"]);
        let (edit, _) = caption_edit(
            &words,
            &[],
            &project,
            crate::params::default_look(),
            CaptionGrouping { max_words: 100, max_chars: 1000, ..CaptionGrouping::default() },
        )
        .unwrap();
        let EditCmd::AddCaptions { segments, .. } = edit else { panic!() };
        for segment in segments {
            assert!(project.tracks.iter().flat_map(|t| &t.clips).any(|c| {
                words.iter().any(|w| w.clip_id == c.id)
                    && segment.start_us >= c.start_us
                    && segment.end_us <= c.end_us()
            }));
            assert!(!(segment.start_us < 3_000_000 && segment.end_us > 3_000_000));
        }
    }

    #[test]
    fn karaoke_captions_mark_each_word_where_it_is_heard() {
        let (mut project, sources) = fixture();
        project
            .apply(EditCmd::RippleDeleteRanges {
                ranges: vec![TimeRange { start_us: 3_000_000, end_us: 4_200_000 }],
                keep_track_ids: None,
            })
            .unwrap();
        let id = project.tracks[0].clips[1].id.clone();
        project.apply(serde_json::from_value(json!({"type":"updateClip","clipId":id,"speed":1.5})).unwrap()).unwrap();
        let words = map_words(&project, &sources);
        let style = nuzky_engine::edit::caption_preset("karaoke").unwrap().style.clone();
        let grouping =
            CaptionGrouping { max_words: 3, max_chars: 30, break_gap_us: 1_000_000, ..CaptionGrouping::default() };
        let (edit, _) = caption_edit(
            &words,
            &[],
            &project,
            CaptionPreset { name: String::new(), style, anim_in: None, anim_out: None },
            grouping,
        )
        .unwrap();
        project.apply(edit).unwrap();
        let captions = &project.tracks.iter().find(|t| t.is_captions()).unwrap().clips;
        assert!(captions.iter().any(|c| matches!(&c.content, ClipContent::Text { words, .. } if words.len() > 1)));
        // In the middle of every word heard, its caption highlights that very word.
        for word in &words {
            let middle = (word.start_us + word.end_us) / 2;
            let clip = captions.iter().find(|c| c.contains(middle)).unwrap();
            let ClipContent::Text { text, words: spoken, .. } = &clip.content else { panic!() };
            let range = spoken_word(text, spoken, middle - clip.start_us).unwrap();
            assert_eq!(&text[range], word.text.trim(), "at {middle}");
        }
    }

    #[test]
    fn protect_word_fragments_at_clip_boundaries_and_speed() {
        for speed in [1.0, 0.5, 2.0] {
            for (word_start, word_end) in [(4_800_000, 5_400_000), (4_600_000, 5_200_000)] {
                for edge in [false, true] {
                    let (mut project, mut sources) = fixture();
                    let id = project.tracks[0].clips[0].id.clone();
                    project.apply(EditCmd::SplitClip { clip_id: id, at_us: 5_000_000 }).unwrap();
                    for clip in project.tracks[0].clips.clone() {
                        project
                            .apply(
                                serde_json::from_value(json!({"type":"updateClip","clipId":clip.id,"speed":speed}))
                                    .unwrap(),
                            )
                            .unwrap();
                    }
                    let mut words =
                        vec![Word { start_us: word_start, end_us: word_end, text: "whole".into(), probability: 1.0 }];
                    if !edge {
                        words.insert(
                            0,
                            Word { start_us: 4_000_000, end_us: 4_400_000, text: "before".into(), probability: 1.0 },
                        );
                    }
                    sources.insert("talk".into(), words);
                    let derived = Derived::new(&project, sources, vec![]);
                    if word_start == 4_800_000 {
                        assert_eq!(derived.words.last().unwrap().start_us, (5_000_000.0 / speed) as i64);
                    }
                    let ranges =
                        tight_ranges(&project, &derived, None, Tightness::pauses(DEFAULT_PAUSE_US), true, &[]).unwrap();
                    let protected = TimeRange {
                        start_us: (word_start as f64 / speed) as i64,
                        end_us: (word_end as f64 / speed) as i64,
                    };
                    assert!(
                        ranges.iter().all(|r| r.end_us <= protected.start_us || r.start_us >= protected.end_us),
                        "{speed} {edge}: {ranges:?}"
                    );
                    project.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
                    let audible_us: i64 = project.tracks[0]
                        .clips
                        .iter()
                        .map(|c| {
                            let ClipContent::Media { source_in_us, speed, .. } = c.content else { return 0 };
                            let start = source_in_us.max(word_start);
                            let end =
                                (source_in_us + (c.duration_us as f64 * f64::from(speed)).round() as i64).min(word_end);
                            (end - start).max(0)
                        })
                        .sum();
                    assert_eq!(audible_us, 600_000);
                }
            }
        }
    }

    #[test]
    fn captions_for_some_clips_keep_the_captions_of_the_others() {
        let (mut project, sources) = fixture();
        let id = project.tracks[0].clips[0].id.clone();
        project.apply(EditCmd::SplitClip { clip_id: id, at_us: 4_000_000 }).unwrap();
        let second = project.tracks[0].clips[1].id.clone();
        let words = map_words(&project, &sources);
        let grouping = CaptionGrouping { max_words: 2, ..CaptionGrouping::default() };
        let make = |project: &Project, clips: &[String]| {
            let scope = clip_ranges(project, clips).unwrap();
            caption_edit_in(
                &words,
                &[],
                project,
                crate::params::default_look(),
                grouping,
                Some(&scope),
                TransformPatch::default(),
            )
            .unwrap()
            .0
        };
        let captions = |p: &Project| p.tracks.iter().find(|t| t.is_captions()).unwrap().clips.clone();
        project.apply(caption_edit(&words, &[], &project, crate::params::default_look(), grouping).unwrap().0).unwrap();
        // The first clip's captions, one edited by hand and the last one reaching into the second clip.
        let mine: Vec<_> = captions(&project).into_iter().filter(|c| c.start_us < 4_000_000).collect();
        let theirs: Vec<_> =
            captions(&project).iter().filter(|c| c.start_us >= 4_000_000).map(|c| c.id.clone()).collect();
        let edited = serde_json::json!({"type": "updateClip", "clipId": mine[0].id, "text": "Hello"});
        project.apply(serde_json::from_value(edited).unwrap()).unwrap();
        project.apply(EditCmd::DeleteClips { clip_ids: theirs }).unwrap();
        let last = mine.last().unwrap();
        let reach = EditCmd::TrimClip {
            clip_id: last.id.clone(),
            start_us: last.start_us,
            duration_us: 4_700_000 - last.start_us,
            source_in_us: None,
        };
        project.apply(reach).unwrap();
        let before: Vec<_> = captions(&project).into_iter().filter(|c| c.start_us < 4_000_000).collect();

        project.apply(make(&project, std::slice::from_ref(&second))).unwrap();
        let after = captions(&project);
        assert_eq!(after.iter().filter(|c| c.start_us < 4_000_000).cloned().collect::<Vec<_>>(), before);
        let new: Vec<_> = after.iter().filter(|c| c.start_us >= 4_000_000).collect();
        assert!(
            !new.is_empty() && new[0].start_us >= 4_700_000,
            "{:?}",
            new.iter().map(|c| c.start_us).collect::<Vec<_>>()
        );
        assert!(new.iter().all(|c| c.end_us() <= 10_000_000));
        let text = |c: &Clip| match &c.content {
            ClipContent::Text { text, .. } => text.clone(),
            _ => unreachable!(),
        };
        assert_eq!(new.iter().map(|c| text(c)).collect::<Vec<_>>().join(" "), "word4 word5. word6 word7");
        // Made again, the second clip's captions replace each other instead of piling up.
        project.apply(make(&project, &[second])).unwrap();
        assert_eq!(captions(&project).len(), after.len());
    }

    #[test]
    fn captions_group_by_clip_and_skip_subframe_clips() {
        let (mut project, _) = fixture();
        let mut short = project.tracks[0].clips[0].clone();
        short.id = "short".into();
        short.duration_us = 10_000;
        project.tracks[0].clips[0].start_us = short.end_us();
        project.tracks[0].clips.insert(0, short);
        let words: Vec<_> = project.tracks[0]
            .clips
            .iter()
            .map(|clip| TimelineWord {
                start_us: clip.start_us,
                end_us: clip.start_us + 5_000,
                text: clip.id.clone(),
                probability: 1.0,
                clip_id: clip.id.clone(),
                asset_id: "talk".into(),
                source_start_us: 0,
            })
            .collect();
        let (edit, count) =
            caption_edit(&words, &[], &project, crate::params::default_look(), CaptionGrouping::default()).unwrap();
        assert_eq!(count, 1);
        let EditCmd::AddCaptions { segments, .. } = &edit else { panic!() };
        assert_eq!(segments[0].text, words[1].text);
        assert!(segments[0].start_us >= 10_000);
        project.apply(edit).unwrap();
        let captions = &project.tracks.iter().find(|t| t.name == "Captions").unwrap().clips;
        assert_eq!(captions.len(), 1);
        assert!(captions[0].start_us >= 10_000);
        assert!(
            caption_edit(&words[..1], &[], &project, crate::params::default_look(), CaptionGrouping::default())
                .unwrap_err()
                .to_string()
                .contains("NO_CAPTIONS")
        );
    }

    #[test]
    fn reject_overlapping_speech_instead_of_cutting_a_word() {
        let (project, mut sources) = fixture();
        let words = sources.get_mut("talk").unwrap();
        words[0].end_us = words[1].start_us + 1;
        let derived = Derived::new(&project, sources, vec![]);
        assert!(
            tight_ranges(&project, &derived, Some(&[[1, 1]]), Tightness::pauses(300_000), true, &[])
                .unwrap_err()
                .to_string()
                .contains("OVERLAPPING_SPEECH")
        );
    }

    #[test]
    fn one_recognition_at_a_time_and_waiting_stays_cancellable() {
        use std::sync::{Arc, mpsc};
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("recognition-slot-{}", nuzky_engine::edit::new_id()));
        let lock = dir.join(".recognition.lock");
        let first = recognition_slot(&lock, &AtomicBool::new(false), |_| panic!("the slot was free")).unwrap();
        assert!(first.is_some());
        let waiter = |cancel: Arc<AtomicBool>| {
            let (tx, rx) = mpsc::channel();
            let lock = lock.clone();
            let worker = std::thread::spawn(move || {
                recognition_slot(&lock, &cancel, |waiting| tx.send(waiting).unwrap()).map(|slot| slot.is_some())
            });
            (rx, worker)
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (waiting, worker) = waiter(cancel.clone());
        assert!(waiting.recv_timeout(Duration::from_secs(2)).unwrap());
        cancel.store(true, Ordering::Relaxed);
        assert!(worker.join().unwrap().unwrap_err().to_string().starts_with("CANCELLED"));
        let (waiting, worker) = waiter(Arc::new(AtomicBool::new(false)));
        assert!(waiting.recv_timeout(Duration::from_secs(2)).unwrap());
        drop(first);
        assert!(!waiting.recv_timeout(Duration::from_secs(2)).unwrap());
        assert!(worker.join().unwrap().unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn correction(start_us: i64, original: &str, text: &str) -> EditCmd {
        EditCmd::CorrectWords {
            corrections: vec![WordCorrection {
                asset_id: "talk".into(),
                source_start_us: start_us,
                original: original.into(),
                text: text.into(),
            }],
        }
    }

    /// The words with their texts, where they are heard and what they were recognised as.
    fn read(project: &Project, sources: &HashMap<String, Vec<Word>>) -> Vec<(String, i64, Option<String>)> {
        let derived = Derived::new(project, sources.clone(), vec![]);
        derived.words.iter().map(|w| (w.text.clone(), w.start_us, derived.original(w).map(str::to_owned))).collect()
    }

    /// Plans the corrections as the app and the MCP tool do and applies them.
    fn correct(
        project: &mut Project,
        sources: &HashMap<String, Vec<Word>>,
        fixes: &[(usize, &str)],
    ) -> Result<Correction> {
        let derived = Derived::new(project, sources.clone(), vec![]);
        let fixes: Vec<_> = fixes.iter().map(|(i, text)| (*i, text.to_string(), None)).collect();
        let plan = plan_correction(project, &derived, &fixes)?;
        for edit in plan.edits.clone() {
            project.apply(edit)?;
        }
        Ok(plan)
    }

    fn caption_texts(project: &Project) -> Vec<String> {
        project
            .tracks
            .iter()
            .filter(|t| t.is_captions())
            .flat_map(|t| &t.clips)
            .map(|c| match &c.content {
                ClipContent::Text { text, .. } => text.clone(),
                ClipContent::Media { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => {
                    unreachable!()
                }
            })
            .collect()
    }

    fn add_captions(project: &mut Project, segments: &[(i64, i64, &str)]) {
        let segments = segments
            .iter()
            .map(|&(start_us, end_us, text)| nuzky_engine::edit::CaptionSegment {
                start_us,
                end_us,
                text: text.into(),
                words: vec![],
                reading: None,
            })
            .collect();
        project
            .apply(EditCmd::AddCaptions {
                segments,
                style: crate::params::default_look().style,
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap();
    }

    #[test]
    fn a_correction_follows_cuts_speed_and_duplicates_and_changes_the_key() {
        let (mut project, sources) = fixture();
        let key = |p: &Project| word_key(p, &Derived::new(p, sources.clone(), vec![]).words);
        let before = key(&project);
        project.apply(correction(3_500_000, "word3", "fixed")).unwrap();
        let words = read(&project, &sources);
        assert_eq!(words[3], ("fixed".into(), 3_500_000, Some("word3".into())));
        assert!(words.iter().enumerate().all(|(i, w)| i == 3 || (w.0.starts_with("word") && w.2.is_none())));
        assert_ne!(key(&project), before, "a correction changes the word indices' key");
        // Cut word1 and word2: the correction stays with its word, now at 1.5 s.
        project
            .apply(EditCmd::RippleDeleteRanges {
                ranges: vec![TimeRange { start_us: 1_000_000, end_us: 3_000_000 }],
                keep_track_ids: None,
            })
            .unwrap();
        let words = read(&project, &sources);
        assert_eq!(words[1], ("fixed".into(), 1_500_000, Some("word3".into())));
        // Double speed on the clip after the cut, then a copy of it: heard twice, corrected in both places.
        let clip = project.tracks[0].clips[1].id.clone();
        project
            .apply(serde_json::from_value(json!({"type":"updateClip","clipId":clip.clone(),"speed":2})).unwrap())
            .unwrap();
        project.apply(EditCmd::DuplicateClip { clip_id: clip }).unwrap();
        let fixed: Vec<_> = read(&project, &sources).into_iter().filter(|w| w.2.is_some()).collect();
        assert_eq!(
            fixed.iter().map(|w| (w.0.as_str(), w.1)).collect::<Vec<_>>(),
            [("fixed", 1_250_000), ("fixed", 4_750_000)]
        );
    }

    #[test]
    fn correcting_a_word_updates_the_captions_that_show_it() {
        let (mut project, sources) = fixture();
        add_captions(
            &mut project,
            &[(0, 3_000_000, "word0 word1 word2."), (3_000_000, 6_000_000, "WORD3! word4 word5.")],
        );
        let before = project.tracks.last().unwrap().clips.clone();
        let plan = correct(&mut project, &sources, &[(3, "fixed"), (5, "five.")]).unwrap();
        assert_eq!(plan.words, [(3, "word3".into(), "fixed".into()), (5, "word5.".into(), "five.".into())]);
        assert_eq!(plan.captions, [before[1].id.clone()]);
        // A caption word edited by hand keeps its capital and its punctuation around the correction.
        assert_eq!(caption_texts(&project), ["word0 word1 word2.", "Fixed! word4 five."]);
        let after = &project.tracks.last().unwrap().clips[1];
        assert_eq!((after.start_us, after.duration_us), (before[1].start_us, before[1].duration_us));
        let look = |c: &nuzky_engine::model::Clip| match &c.content {
            ClipContent::Text { style, transform, .. } => (style.clone(), transform.clone()),
            ClipContent::Media { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => unreachable!(),
        };
        assert_eq!(look(after), look(&before[1]));
        // A caption that no longer shows the word is left alone.
        let mut project = fixture().0;
        add_captions(&mut project, &[(3_000_000, 6_000_000, "something else")]);
        let plan = correct(&mut project, &sources, &[(3, "fixed")]).unwrap();
        assert!(plan.captions.is_empty());
        assert_eq!(caption_texts(&project), ["something else"]);
        assert_eq!(project.word_corrections.len(), 1);

        // The captions of a timeline that is not open say the word too.
        let mut project = fixture().0;
        add_captions(&mut project, &[(3_000_000, 6_000_000, "word3 word4 word5.")]);
        let first = project.open_timeline().0.to_owned();
        let copy = EditCmd::DuplicateTimeline { timeline_id: first.clone(), name: None, width: None, height: None };
        project.apply(copy).unwrap();
        let open = project.open_timeline().0.to_owned();
        correct(&mut project, &sources, &[(3, "fixed")]).unwrap();
        assert_eq!(project.open_timeline().0, open);
        for id in [open, first] {
            assert_eq!(caption_texts(&project.viewing(&id).unwrap()), ["fixed word4 word5."]);
        }

        // Without spaces a corrected word may become several phrases of its caption, and is still found when corrected again.
        let (mut project, mut sources) = fixture();
        let said = ["今天", "产品", "很好。"].into_iter().zip(0..);
        let said = said.map(|(text, i)| Word {
            start_us: 500_000 * i,
            end_us: 500_000 * (i + 1),
            text: text.into(),
            probability: 1.0,
        });
        sources.insert("talk".into(), said.collect());
        let derived = Derived::new(&project, sources.clone(), vec![]);
        let (look, grouping) = (crate::params::default_look(), CaptionGrouping::default());
        project.apply(caption_edit(&derived.caption_words(), &[], &project, look, grouping).unwrap().0).unwrap();
        correct(&mut project, &sources, &[(1, "新产品")]).unwrap();
        assert_eq!(caption_texts(&project).concat(), "今天新产品很好。");
        correct(&mut project, &sources, &[(1, "Nuzky")]).unwrap();
        correct(&mut project, &sources, &[(1, "NUZKY")]).unwrap();
        correct(&mut project, &sources, &[(1, "今天")]).unwrap();
        // The second of two the same changes, not the first.
        correct(&mut project, &sources, &[(1, "明天")]).unwrap();
        assert_eq!(caption_texts(&project).concat(), "今天明天很好。");
        correct(&mut project, &sources, &[(2, "很好？")]).unwrap();
        assert_eq!(caption_texts(&project).concat(), "今天明天很好？");
        correct(&mut project, &sources, &[(1, "Apple"), (2, "Watch.")]).unwrap();
        assert_eq!(caption_texts(&project).join(" "), "今天Apple Watch.");
        correct(&mut project, &sources, &[(1, "Apple,")]).unwrap();
        correct(&mut project, &sources, &[(2, "Google")]).unwrap();
        assert_eq!(caption_texts(&project).join(" "), "今天Apple, Google");
        // What the user typed beside the word stays.
        for (said, shown, at, to, corrected) in [
            (&["今日は", "晴れ", "明日は", "雨"][..], "今日は晴れ 明日は雨", 2, "明後日は", "今日は晴れ 明後日は雨"),
            (&["我", "用", "Apple", "手机"][..], "我用 Apple 手机", 2, "Google", "我用 Google 手机"),
            (&["我", "用", "苹果", "手机"][..], "我用\"苹果\"手机", 2, "Apple", "我用\"Apple\"手机"),
            (&["关注", "Apple", "吧"][..], "关注#Apple吧", 1, "Google", "关注#Google吧"),
        ] {
            let (mut project, mut sources) = fixture();
            let words = said.iter().zip(0..).map(|(text, i)| Word {
                start_us: 500_000 * i,
                end_us: 500_000 * (i + 1),
                text: (*text).into(),
                probability: 1.0,
            });
            sources.insert("talk".into(), words.collect());
            add_captions(&mut project, &[(0, 3_000_000, shown)]);
            correct(&mut project, &sources, &[(at, to)]).unwrap();
            assert_eq!(caption_texts(&project), [corrected]);
        }
    }

    #[test]
    fn a_caption_whose_sentence_lost_its_start_to_a_cut_opens_with_a_capital() {
        // `[…]` is cut out; each word takes half a second, as does each `~` of silence.
        let shown = |said: &str, corrected: Option<(&str, &str)>| {
            let (mut project, mut sources) = fixture();
            let (mut words, mut cuts, mut cut) = (Vec::new(), Vec::new(), false);
            for (i, token) in said.split_whitespace().enumerate() {
                let start_us = i as i64 * 500_000;
                cut |= token.starts_with('[');
                if cut {
                    cuts.push(TimeRange { start_us, end_us: start_us + 500_000 });
                }
                cut &= !token.ends_with(']');
                let text = token.trim_matches(['[', ']']).to_owned();
                if text == "~" {
                    continue;
                }
                words.push(Word { start_us: start_us + 50_000, end_us: start_us + 450_000, text, probability: 1.0 });
            }
            sources.insert("talk".into(), words);
            project.apply(EditCmd::RippleDeleteRanges { ranges: cuts, keep_track_ids: None }).unwrap();
            let grouping = CaptionGrouping { max_words: 3, max_chars: 100, ..CaptionGrouping::default() };
            let build = |project: &mut Project| {
                let derived = Derived::new(project, sources.clone(), vec![]);
                let look = crate::params::default_look();
                let edit = caption_edit(&derived.caption_words(), &[], project, look, grouping).unwrap().0;
                project.apply(edit).unwrap();
                caption_texts(project).join(" ")
            };
            let made = build(&mut project);
            let Some((from, to)) = corrected else { return made };
            let words = Derived::new(&project, sources.clone(), vec![]).words;
            let at = words.iter().position(|w| w.text == from).expect("the transcript keeps the word as recognised");
            correct(&mut project, &sources, &[(at, to)]).unwrap();
            let corrected = caption_texts(&project).join(" ");
            assert_eq!(build(&mut project), corrected, "made again");
            corrected
        };
        for (said, captions) in [
            ("They left. [Because in reality,] because of the light", "They left. Because of the light"),
            ("[So] what is it about? [And] it is the light", "What is it about? It is the light"),
            ("Tak jo. [Protože v podstatě] že to jde", "Tak jo. Že to jde"),
            ("[No a] úplně to stačí! [Takže] řekni mi to", "Úplně to stačí! Řekni mi to"),
            ("[So] iPhone is the one. [And] iOS is not", "iPhone is the one. iOS is not"),
            ("They left [the room] because of the light", "They left because of the light"),
            ("I saw Dr. [uh] what is it, e.g. the light", "I saw Dr. what is it, e.g. the light"),
            ("Je to např. [tady] že to je 3. [no] ledna", "Je to např. že to je 3. ledna"),
            ("I'm just hopeful. [~ ~ ~] how long is it", "I'm just hopeful. How long is it"),
            ("Tak jo. ~ ~ ~ jak to jde", "Tak jo. Jak to jde"),
            ("They left. because of the light [~ ~ ~] and it", "They left. because of the light and it"),
            ("Za pár stovek. [~] a hlavně to jde", "Za pár stovek. A hlavně to jde"),
            ("It is Dr. [~ ~ ~] what. ~ ~ ~ iPhone", "It is Dr. what. iPhone"),
            ("Je to např. [~ ~ ~] že to je 3. ~ ~ ~ ledna", "Je to např. že to je 3. ledna"),
        ] {
            assert_eq!(shown(said, None), captions);
        }
        for said in ["They left. [Because] because of the light", "They left. [~ ~ ~] because of the light"] {
            assert_eq!(shown(said, Some(("because", "cause"))), "They left. cause of the light");
            assert_eq!(shown(said, Some(("because", "because,"))), "They left. because, of the light");
        }
    }

    #[test]
    fn regenerated_captions_keep_the_correction() {
        let (mut project, sources) = fixture();
        let grouping =
            CaptionGrouping { max_words: 3, max_chars: 100, break_gap_us: 2_000_000, ..CaptionGrouping::default() };
        let derived = Derived::new(&project, sources.clone(), vec![]);
        project
            .apply(caption_edit(&derived.words, &[], &project, crate::params::default_look(), grouping).unwrap().0)
            .unwrap();
        correct(&mut project, &sources, &[(3, "fixed")]).unwrap();
        let shown = caption_texts(&project);
        assert!(shown.iter().any(|t| t.split(' ').any(|w| w == "fixed")), "{shown:?}");
        let derived = Derived::new(&project, sources.clone(), vec![]);
        project
            .apply(caption_edit(&derived.words, &[], &project, crate::params::default_look(), grouping).unwrap().0)
            .unwrap();
        assert_eq!(caption_texts(&project), shown);
    }

    #[test]
    fn a_word_timing_model_that_cannot_be_had_leaves_recognition_going_and_a_stop_ends_it() {
        let dir = std::env::temp_dir().join(format!("nuzky-aligner-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url: &'static str =
            Box::leak(format!("http://{}/model.gguf", server.local_addr().unwrap()).into_boxed_str());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut stream in server.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let model = nuzky_analysis::AlignModel {
            languages: &["cs"],
            id: "test",
            file: "model.gguf",
            url,
            size: 1024,
            sha256: "00",
        };
        let missing = aligner(&model, &dir, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(missing.is_none());
        let stopped = aligner(&model, &dir, &AtomicBool::new(true), &mut |_| {}).map(|a| a.is_some()).unwrap_err();
        assert!(stopped.to_string().starts_with("CANCELLED"), "{stopped}");
        // A file that is not a word timing model, though its checksum matched once, is no model either.
        std::fs::write(dir.join("broken.gguf"), b"not a model").unwrap();
        assert!(nuzky_analysis::Aligner::load(&dir.join("broken.gguf")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

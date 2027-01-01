//! The caption models as Settings, the phone, agents and the command line show them: how many words each gets wrong,
//! how quick it is, what it takes, which one suits this computer and the spoken language, and the one the user picked.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use nuzky_analysis::{ALIGN_MODELS, VAD_MODEL, models_dir};
use nuzky_engine::model::language_name;
use nuzky_vision::speak::Voice;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model_download::{self, Integrity, check_room, huggingface};
use crate::transcript::{MODELS, VAD_INTEGRITY, download_failed, download_speech, missing_model_bytes, model_path};

const FAST: &str = "base";
const BALANCED: &str = "small";
const MOST_ACCURATE: &str = "large-v3-turbo-q5_0";

/// Words out of 100 that Fast, Balanced and Most accurate get wrong in each language the app offers, as Nuzky itself
/// recognises them: docs/research/2026-12-23-caption-models.md.
const WORDS_WRONG: &[(&str, [f64; 3])] = &[
    ("cs", [74.9, 46.4, 14.5]),
    ("sk", [68.6, 42.9, 12.1]),
    ("en", [8.8, 6.4, 5.1]),
    ("de", [25.2, 11.3, 5.9]),
    ("pl", [38.8, 20.4, 8.6]),
    ("es", [12.9, 6.8, 3.3]),
    ("fr", [52.6, 15.3, 6.8]),
    ("it", [18.2, 6.8, 2.2]),
    ("uk", [44.3, 19.7, 7.9]),
];

/// How many times quicker than Most accurate each model is, on the graphics card and on the processor, measured there.
const QUICKER: &[(&str, [u8; 2])] = &[(FAST, [3, 6]), (BALANCED, [2, 3])];

/// A model with fewer words out of 100 wrong than this counts as good in a language.
const GOOD: f64 = 15.0;

/// A model with at least this many words out of 100 wrong writes nonsense.
const POOR: f64 = 33.0;

/// Whether recognition runs on the graphics card. With `NUZKY_TEST_SPEECH_CPU` a debug build says the processor, so the
/// UI flows check a computer without a graphics card on any machine; recognition itself does not change.
pub fn on_gpu() -> bool {
    #[cfg(debug_assertions)]
    if std::env::var_os("NUZKY_TEST_SPEECH_CPU").is_some() {
        return false;
    }
    nuzky_analysis::use_gpu()
}

/// The model for this computer and `language`: on a graphics card with enough memory the most accurate one is quick
/// enough; elsewhere a smaller one, the quickest where it is good in the language.
pub fn recommended(language: &str) -> &'static str {
    let (language, strong_card) = (likely(language), on_gpu() && !nuzky_analysis::small_card());
    let Some(fits) = FITS.get() else { return recommend(language, strong_card) };
    let best = recommend_on_phone(language, strong_card);
    let fitting = || MODELS.iter().rev().filter(|(.., file)| fits(file.size)).map(|(id, ..)| *id);
    if fitting().any(|id| id == best) { best } else { fitting().next().unwrap_or(FAST) }
}

/// A phone has no Get set up that shows the models before the first captions, so where Balanced is not good in the
/// language it gets the most accurate one also on its processor, which takes longer.
fn recommend_on_phone(language: &str, strong_card: bool) -> &'static str {
    if strong_card || words_wrong(BALANCED, language).is_some_and(|wrong| wrong >= GOOD) {
        MOST_ACCURATE
    } else {
        BALANCED
    }
}

static FITS: std::sync::OnceLock<fn(u64) -> bool> = std::sync::OnceLock::new();

/// Has Nuzky recommend models as for a phone, and only those that `fits` says it has the memory for, by the size of
/// their file.
pub fn recommend_for_phone(fits: fn(u64) -> bool) {
    FITS.set(fits).ok();
}

/// Whether this device has the memory for `model`.
pub fn fits(model: &str) -> bool {
    FITS.get().is_none_or(|fits| MODELS.iter().any(|(id, _, file)| *id == model && fits(file.size)))
}

fn recommend(language: &str, strong_card: bool) -> &'static str {
    if strong_card {
        MOST_ACCURATE
    } else if words_wrong(FAST, language).is_some_and(|wrong| wrong < GOOD) {
        FAST
    } else {
        BALANCED
    }
}

/// The language of this computer when Whisper knows it: what speech is taken for when it is not clear what is spoken.
pub fn computer_language() -> Option<&'static str> {
    static LANGUAGE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let read = || {
        let locale = sys_locale::get_locale()?;
        let language = locale.split(['-', '_', '.']).next()?.to_lowercase();
        (language != "auto" && nuzky_analysis::check_language(&language).is_ok()).then_some(language)
    };
    LANGUAGE.get_or_init(read).as_deref()
}

/// The language to get ready for: `language`, and for "auto" the computer's when the app offers it.
pub fn likely(language: &str) -> &str {
    let computer = || computer_language().filter(|code| language_name(code).is_some());
    if language == "auto" { computer().unwrap_or(language) } else { language }
}

/// Whether `model` writes nonsense in `language`.
pub fn poor(model: &str, language: &str) -> bool {
    words_wrong(model, language).is_some_and(|wrong| wrong >= POOR)
}

/// Fails with `MODEL_WEAK` when `model` writes nonsense in `language` and Nuzky recommends a better one for it here.
pub fn suits(model: &str, language: &str) -> Result<()> {
    let wrong = |id| words_wrong(id, language).unwrap_or_default();
    if !poor(model, language) || wrong(recommended(language)) >= wrong(model) {
        return Ok(());
    }
    let better = trusted(language);
    bail!(
        "MODEL_WEAK: The speech is in {}, where {} ({model}) gets about {:.0} of 100 words wrong and {} ({better}) \
         {:.0}. This file was not transcribed.",
        language_name(language).unwrap_or(language),
        name(model),
        wrong(model).round(),
        name(better),
        wrong(better).round(),
    )
}

/// What the app calls `model`.
pub fn name(model: &str) -> &str {
    MODELS.iter().find(|(id, ..)| *id == model).map_or(model, |(_, name, _)| name)
}

/// Words out of 100 `model` gets wrong in `language`, where that was measured.
pub fn words_wrong(model: &str, language: &str) -> Option<f64> {
    let at = MODELS.iter().position(|(id, ..)| *id == model)?;
    WORDS_WRONG.iter().find(|(code, _)| *code == language).map(|(_, wrong)| wrong[at])
}

/// How many times quicker than the most accurate model `model` is on this computer; none for that model.
pub fn quicker(model: &str) -> Option<u8> {
    QUICKER.iter().find(|(id, _)| *id == model).map(|(_, [gpu, processor])| if on_gpu() { *gpu } else { *processor })
}

/// The languages `model` is good in.
pub fn good_in(model: &str) -> Vec<&'static str> {
    WORDS_WRONG
        .iter()
        .map(|(language, _)| *language)
        .filter(|language| words_wrong(model, language).is_some_and(|wrong| wrong < GOOD))
        .collect()
}

/// Bytes in MB, never 0 while bytes are left, so Download stays offered for the last half MB.
pub fn mb(bytes: u64) -> u32 {
    match bytes {
        0 => 0,
        bytes => ((bytes as f64 / 1_048_576.0).round() as u32).max(1),
    }
}

/// What is left to download of model `id`'s own file.
pub fn missing(id: &str) -> u64 {
    MODELS
        .iter()
        .find(|(model, ..)| *model == id)
        .map_or(0, |(.., file)| missing_model_bytes(&model_path(id), file.size))
}

fn most_accurate_downloaded() -> Option<&'static str> {
    MODELS.iter().rev().map(|(id, ..)| *id).find(|id| missing(id) == 0)
}

/// The model captions use until the user picks one: the most accurate already downloaded, else the recommended one.
pub fn automatic(language: &str) -> &'static str {
    most_accurate_downloaded().unwrap_or_else(|| recommended(language))
}

/// The model that checks what somebody said in `language`: the most accurate downloaded of those good in it, else the most
/// accurate, still to be downloaded. The smallest heard 5 of 16 Czech refusals as a consent.
pub fn trusted(language: &str) -> &'static str {
    let good = |id: &&str| missing(id) == 0 && words_wrong(id, language).is_some_and(|wrong| wrong < GOOD);
    MODELS.iter().rev().map(|(id, ..)| *id).find(good).unwrap_or(MOST_ACCURATE)
}

/// The model an agent or the command line recognises with when none is named: the one the user picked, unless it is not
/// downloaded, else the most accurate downloaded; none when no model is.
pub fn ready() -> Option<&'static str> {
    picked().filter(|id| missing(id) == 0).or_else(most_accurate_downloaded)
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
}

fn saved() -> Saved {
    let Ok(path) = choice_path() else { return Saved::default() };
    nuzky_session::read_settings(&path, "The captions model").unwrap_or_default()
}

fn choice_path() -> Result<PathBuf> {
    Ok(nuzky_engine::data_dir()
        .context("SPEECH_MODEL_UNWRITABLE: this computer has no folder for Nuzky's data")?
        .join("speech-model.json"))
}

/// The model the user picked for captions and transcripts; none while Nuzky chooses.
pub fn picked() -> Option<&'static str> {
    let saved = saved();
    MODELS.iter().map(|(id, ..)| *id).find(|id| saved.model.as_deref() == Some(id))
}

/// The spoken language the user picked, "auto" too; none until they picked one.
pub fn picked_language() -> Option<String> {
    saved().language.filter(|language| nuzky_analysis::check_language(language).is_ok())
}

/// Keeps the spoken language the user picked, which agents and the command line recognise in too.
pub fn pick_language(language: &str) -> Result<()> {
    nuzky_analysis::check_language(language)?;
    keep(Saved { language: Some(language.to_owned()), ..saved() })
}

/// Keeps the user's pick for captions and transcripts. Picking the model Nuzky would use for `language` lets Nuzky
/// choose again, so the choice goes on following the language and what is downloaded.
pub fn pick(model: &str, language: &str) -> Result<()> {
    keep_model(Some(known(model)?).filter(|id| *id != automatic(language)))
}

fn keep_model(model: Option<&str>) -> Result<()> {
    if model == picked() {
        return Ok(());
    }
    keep(Saved { model: model.map(str::to_owned), ..saved() })
}

fn keep(choice: Saved) -> Result<()> {
    let path = choice_path()?;
    if choice == saved() {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().context("SPEECH_MODEL_UNWRITABLE: no folder for Nuzky's settings")?)
        .context("SPEECH_MODEL_UNWRITABLE: the captions model could not be saved")?;
    nuzky_session::write_json_atomic(&path, &choice)
        .context("SPEECH_MODEL_UNWRITABLE: the captions model could not be saved")
}

fn known(id: &str) -> Result<&'static str> {
    let ids = || MODELS.iter().map(|(id, ..)| *id);
    ids().find(|model| *model == id).with_context(|| {
        format!(
            "UNKNOWN_MODEL: there is no caption model {id}. The models are {}.",
            ids().collect::<Vec<_>>().join(", ")
        )
    })
}

/// Every caption model as Settings shows it for `language`, for agents and the command line.
pub fn list(language: &str) -> Result<Value> {
    nuzky_analysis::check_language(language)?;
    let recommended = recommended(language);
    let models = MODELS.iter().map(|(id, name, file)| {
        let wrong = WORDS_WRONG.iter().map(|(code, _)| (code.to_string(), json!(words_wrong(id, code))));
        json!({
            "id": id, "name": name, "size_mb": mb(file.size), "download_mb": mb(missing(id)),
            "downloaded": missing(id) == 0, "recommended": *id == recommended,
            "words_wrong_percent": wrong.collect::<serde_json::Map<_, _>>(), "good_in": good_in(id),
            "times_quicker_than_most_accurate": quicker(id),
        })
    });
    Ok(json!({
        "language": language, "recognises_on": if on_gpu() { "graphics card" } else { "processor" },
        "picked_by_user": picked(), "used_without_model": ready(), "models": models.collect::<Vec<_>>(),
    }))
}

fn missing_with_helpers(id: &str, language: &str) -> u64 {
    missing(id)
        + missing_model_bytes(&models_dir().join(VAD_MODEL), VAD_INTEGRITY.size)
        + nuzky_analysis::align_model(language)
            .map_or(0, |model| missing_model_bytes(&models_dir().join(model.file), model.size))
}

/// Checks that speech model `model` and what recognising `language` needs beside it can be downloaded and fit; answers
/// the size of the model's own file.
pub fn check_setup(model: &str, language: &str) -> Result<u64> {
    let id = known(model)?;
    nuzky_analysis::check_language(language)?;
    check_room(missing_with_helpers(id, language))?;
    Ok(MODELS.iter().find(|(model, ..)| *model == id).map_or(0, |(.., file)| file.size))
}

/// Downloads speech model `model` of `speech_size` bytes (`check_setup`), the voice detector and the word timing model
/// of `language`, as one job reports them.
pub fn download_setup(
    model: &str,
    speech_size: u64,
    language: &str,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(f32, Option<&str>),
) -> Result<()> {
    let align = nuzky_analysis::align_model(language);
    let speech_bytes = speech_size + VAD_INTEGRITY.size;
    let total = (speech_bytes + align.map_or(0, |model| model.size)) as f32;
    download_speech(model, cancel, |value, phase| {
        let (offset, size) =
            if phase == "Downloading speech model" { (0, speech_size) } else { (speech_size, VAD_INTEGRITY.size) };
        report((offset as f32 + value * size as f32) / total, Some(phase));
    })?;
    if let Some(model) = align {
        let url = huggingface(model.url);
        let integrity = Integrity { size: model.size, sha256: model.sha256 };
        model_download::download(&url, &models_dir().join(model.file), integrity, cancel, |value| {
            report((speech_bytes as f32 + value * model.size as f32) / total, Some("Downloading word timing model"));
        })
        .map_err(|error| download_failed(error, "word timing model"))?;
    }
    Ok(())
}

/// Deletes speech model `id`, and what was downloaded of it, to free its space; the next transcript with it downloads
/// it again. When the user had picked it, Nuzky chooses again. Refused while speech is recognised or a speech
/// model downloads anywhere on this computer.
pub fn remove(id: &str) -> Result<()> {
    let id = known(id)?;
    let dir = models_dir();
    let _recognition = held(
        &dir.join(".recognition.lock"),
        "MODEL_IN_USE: Wait for speech recognition to finish, then remove the model.",
    )?;
    // Any download of the setup, as the helpers go with the last model while another one may be on its way.
    let speech = MODELS.iter().map(|(id, ..)| format!("ggml-{id}.bin"));
    let helpers = ALIGN_MODELS.iter().map(|model| model.file).chain([VAD_MODEL]).map(str::to_owned);
    let downloads = speech.chain(helpers).map(|file| {
        held(
            &dir.join(format!("{file}.lock")),
            "MODEL_IN_USE: Wait for the speech model download to finish, then remove the model.",
        )
    });
    let _downloads = downloads.collect::<Result<Vec<_>>>()?;
    remove_files(&dir, id)?;
    if picked() == Some(id) {
        keep_model(None)?;
    }
    Ok(())
}

/// The lock file at `path`, held until dropped, or an error with `busy` while another process holds it. A lock that
/// cannot be opened, as before anything was downloaded, holds nothing up.
pub(crate) fn held(path: &Path, busy: &'static str) -> Result<Option<std::fs::File>> {
    let options = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(path);
    let Ok(lock) = options else { return Ok(None) };
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => bail!(busy),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// Removes speech model `id` and its partial downloads from `dir`. Once no speech model is left, the voice detector
/// and the word timing models go too: recognition downloads them again when needed.
fn remove_files(dir: &Path, id: &str) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    remove_file(dir, &format!("ggml-{id}.bin"))?;
    if !any_speech(dir) {
        remove_file(dir, VAD_MODEL)?;
    }
    remove_unneeded_timing(dir)
}

fn any_speech(dir: &Path) -> bool {
    MODELS.iter().any(|(id, ..)| dir.join(format!("ggml-{id}.bin")).exists())
}

/// Removes the word timing models once neither recognition nor a voice of nuzky-speaker has a model that uses them.
pub fn remove_unneeded_timing(dir: &Path) -> std::io::Result<()> {
    let natural = nuzky_vision::speak::VOICES.iter().filter(|voice| voice.natural());
    let mut listened = natural.flat_map(Voice::models).chain([nuzky_vision::speak::MING]);
    if any_speech(dir) || listened.any(|model| model.path(dir).exists()) {
        return Ok(());
    }
    ALIGN_MODELS.iter().try_for_each(|model| remove_file(dir, model.file))
}

/// Removes `file` from `dir` with what was downloaded of it.
fn remove_file(dir: &Path, file: &str) -> std::io::Result<()> {
    let partial = format!("{file}.");
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name == file || (name.starts_with(&partial) && name.ends_with(".part"));
        if ours && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_speech_model_frees_it_and_the_helpers_only_with_the_last_one() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp-test")
            .join(format!("speech-remove-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| std::fs::write(dir.join(name), b"model").unwrap();
        let align = ALIGN_MODELS[0].file;
        let voice = nuzky_vision::speak::voice("cs-jakub").unwrap().models()[0].file;
        for name in ["ggml-base.bin", "ggml-small.bin", "ggml-base.bin.part", VAD_MODEL, align, "person.onnx", voice] {
            file(name);
        }
        let there = |name: &str| dir.join(name).exists();

        remove_files(&dir, FAST).unwrap();
        assert!(!there("ggml-base.bin") && there("ggml-small.bin"));
        assert!(!there("ggml-base.bin.part"), "its partial download stays behind");
        assert!(there(VAD_MODEL) && there(align), "the other model still needs the helpers");

        remove_files(&dir, BALANCED).unwrap();
        assert!(!there("ggml-small.bin") && !there(VAD_MODEL), "nothing needs the voice detector any more");
        assert!(there(align), "a natural voice still listens to itself with it");
        std::fs::remove_file(dir.join(voice)).unwrap();
        remove_unneeded_timing(&dir).unwrap();
        assert!(!there(align));
        assert!(there("person.onnx"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

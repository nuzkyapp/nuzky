//! Speech recognition: its models (which are there, removing one, what setting it up downloads and whether it fits),
//! and the job that recognises the heard files and makes captions from their words.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Context;
use nuzky_analysis::{CaptionGrouping, VAD_MODEL, models_dir};
use nuzky_engine::edit::{CaptionPreset, TimeRange};
use nuzky_engine::model::{Animation, Asset, Project, TextStyle};
use nuzky_mcp::model_download::{self, Integrity, huggingface};
use nuzky_mcp::transcript::{
    self, MODELS, Timing, VAD_INTEGRITY, download_failed, download_speech, missing_model_bytes, model_path,
};
use nuzky_session::transcripts::TranscriptStore;
use serde::{Deserialize, Serialize};

use crate::jobs::{Jobs, Open, Report, check_cancelled, count_label, kind};

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModel {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: u32,
    pub downloaded: bool,
}

pub fn speech_models() -> Vec<SpeechModel> {
    speech_models_in(&models_dir())
}

fn speech_models_in(dir: &Path) -> Vec<SpeechModel> {
    MODELS
        .iter()
        .map(|(id, label, integrity)| SpeechModel {
            id,
            label,
            size_mb: mb(integrity.size),
            downloaded: std::fs::metadata(dir.join(format!("ggml-{id}.bin")))
                .is_ok_and(|file| file.is_file() && file.len() == integrity.size),
        })
        .collect()
}

/// Deletes a downloaded speech model, and what was downloaded of it, to free its space; the next transcript with it
/// downloads it again. Refused while speech is recognised, by a job of `jobs`, one of `others` (the agents' jobs) or
/// another Nuzky process, or while a model downloads.
pub fn remove_speech_model(jobs: &Jobs, others: Vec<&str>, id: &str) -> Result<Vec<SpeechModel>, String> {
    let id = MODELS.iter().find(|(model, ..)| *model == id).map(|(id, ..)| *id).ok_or("Unknown speech model")?;
    // Held while the files go, so no recognition or download in this app starts in between.
    let running = jobs.lock().unwrap();
    let mut kinds = running.keys().map(|id| kind(id)).chain(others);
    let busy = |kind: &str| {
        matches!(kind, "captions" | "transcript" | "transcribe" | "transcription" | "style" | "speech-model" | "models")
    };
    if let Some(kind) = kinds.find(|kind| busy(kind)) {
        return Err(if matches!(kind, "speech-model" | "models") {
            "MODEL_IN_USE: Wait for the speech model download to finish, then remove the model.".into()
        } else {
            "MODEL_IN_USE: Wait for speech recognition to finish, then remove the model.".into()
        });
    }
    let dir = models_dir();
    // Recognition anywhere on this computer holds this lock, the CLI's and agents' too.
    let _slot = match std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".recognition.lock"))
    {
        Ok(lock) => match lock.try_lock() {
            Ok(()) => Some(lock),
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err("MODEL_IN_USE: Wait for speech recognition to finish, then remove the model.".into());
            }
            Err(std::fs::TryLockError::Error(_)) => None,
        },
        Err(_) => None,
    };
    remove_speech_files(&dir, id).map_err(|e| format!("{e:#}"))?;
    drop(running);
    Ok(speech_models_in(&dir))
}

/// Removes speech model `id` and its partial downloads from `dir`. Once no speech model is left, the voice detector
/// and the word timing models go too: only recognition uses them, and it downloads them again when needed.
fn remove_speech_files(dir: &Path, id: &str) -> std::io::Result<()> {
    let remove = |file: &str| -> std::io::Result<()> {
        let partial = format!("{file}.");
        for entry in std::fs::read_dir(dir)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = name == file || (name.starts_with(&partial) && name.ends_with(".part"));
            if ours && entry.file_type()?.is_file() {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    };
    if !dir.is_dir() {
        return Ok(());
    }
    remove(&format!("ggml-{id}.bin"))?;
    if MODELS.iter().all(|(id, ..)| !dir.join(format!("ggml-{id}.bin")).exists()) {
        remove(VAD_MODEL)?;
        for model in nuzky_analysis::ALIGN_MODELS {
            remove(model.file)?;
        }
    }
    Ok(())
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSetupModel {
    pub id: &'static str,
    /// What is left of the model's own file.
    pub missing_mb: u32,
}

/// What `start_speech_setup` would still download in a language, part by part, so Get set up can say what its
/// Download size is made of: the model picked, the voice detector and the language's word timing model.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSetup {
    /// Recognition runs on the GPU: Metal on macOS, Vulkan on Linux and Windows.
    pub gpu: bool,
    /// That card has little memory, so a smaller model is recommended, as on the processor.
    pub small_card: bool,
    /// The graphics card crashed Nuzky while it recognised speech, so the processor does until the person asks for the
    /// card again.
    pub card_failed: bool,
    /// None when the language has no word timing model, so its word times are estimates.
    pub word_timing_mb: Option<u32>,
    pub word_timing_missing_mb: u32,
    pub voice_detector_missing_mb: u32,
    pub models: Vec<SpeechSetupModel>,
}

/// Bytes in MB, never 0 while bytes are left, so Download stays offered for the last half MB.
fn mb(bytes: u64) -> u32 {
    match bytes {
        0 => 0,
        bytes => ((bytes as f64 / 1_048_576.0).round() as u32).max(1),
    }
}

/// Where recognition runs, as Get set up shows it. With `NUZKY_TEST_SPEECH_CPU` a debug build shows the processor, so
/// the UI flows check a computer without a GPU on any machine; recognition itself does not change.
fn speech_on_gpu() -> bool {
    #[cfg(debug_assertions)]
    if std::env::var_os("NUZKY_TEST_SPEECH_CPU").is_some() {
        return false;
    }
    nuzky_analysis::use_gpu()
}

pub fn speech_setup(language: &str) -> SpeechSetup {
    let align = nuzky_analysis::align_model(language);
    SpeechSetup {
        gpu: speech_on_gpu(),
        small_card: nuzky_analysis::small_card(),
        card_failed: nuzky_analysis::card_failed(),
        word_timing_mb: align.map(|model| mb(model.size)),
        word_timing_missing_mb: align
            .map_or(0, |model| mb(missing_model_bytes(&models_dir().join(model.file), model.size))),
        voice_detector_missing_mb: mb(missing_model_bytes(&models_dir().join(VAD_MODEL), VAD_INTEGRITY.size)),
        models: MODELS
            .iter()
            .map(|(id, .., integrity)| SpeechSetupModel {
                id,
                missing_mb: mb(missing_model_bytes(&model_path(id), integrity.size)),
            })
            .collect(),
    }
}

fn missing_setup_bytes(id: &str, language: &str, model_size: u64) -> u64 {
    missing_model_bytes(&model_path(id), model_size)
        + missing_model_bytes(&models_dir().join(VAD_MODEL), VAD_INTEGRITY.size)
        + nuzky_analysis::align_model(language)
            .map_or(0, |model| missing_model_bytes(&models_dir().join(model.file), model.size))
}

/// The space left for files in `path`, or in the nearest folder above it that exists.
pub fn free_bytes(path: &Path) -> Option<u64> {
    #[cfg(debug_assertions)]
    if let Some(mb) = std::env::var("NUZKY_TEST_FREE_MB").ok().and_then(|value| value.parse::<u64>().ok()) {
        return Some(mb * 1_048_576);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let existing = path.ancestors().find(|ancestor| ancestor.exists())?;
        let path = std::ffi::CString::new(existing.as_os_str().as_bytes()).ok()?;
        let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: path is NUL-terminated and stats points to writable storage of the required size.
        if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: statvfs initialized stats on success.
        let stats = unsafe { stats.assume_init() };
        #[allow(clippy::unnecessary_cast, reason = "statvfs field widths differ between Unix targets")]
        Some(stats.f_bavail as u64 * stats.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let existing = path.ancestors().find(|ancestor| ancestor.exists())?;
        let wide: Vec<u16> = existing.as_os_str().encode_wide().chain([0]).collect();
        let mut available = 0u64;
        // SAFETY: wide is NUL-terminated, available is writable, and the two totals may be null.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(available)
    }
}

/// Checks that speech model `model` and what recognising `language` needs beside it can be downloaded and fit; answers
/// the size of the model's own file.
pub fn check_setup(model: &str, language: &str) -> Result<u64, String> {
    let Some((.., integrity)) = MODELS.iter().find(|(id, ..)| *id == model) else {
        return Err("Unknown speech model".into());
    };
    nuzky_analysis::check_language(language).map_err(|e| format!("{e:#}"))?;
    let missing = missing_setup_bytes(model, language, integrity.size);
    if let Some(free) = free_bytes(&models_dir())
        && missing > free
    {
        return Err(format!("NO_SPACE: {} MB", (missing - free).div_ceil(1_048_576)));
    }
    Ok(integrity.size)
}

/// Downloads speech model `model` of `speech_size` bytes (`check_setup`), the voice detector and the word timing model
/// of `language`, as one job reports them.
pub fn download_setup(
    model: &str,
    speech_size: u64,
    language: &str,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<()> {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionRequest {
    pub model: String,
    /// ISO code such as "cs", or "auto".
    pub language: String,
    pub style: TextStyle,
    /// Entry and exit animations of every caption, from the caption style.
    #[serde(default)]
    pub anim_in: Option<Animation>,
    #[serde(default)]
    pub anim_out: Option<Animation>,
    /// Most words on screen at once (reels use 1–3); `None` uses phrase grouping,
    /// capped by PHRASE_MAX_WORDS and PHRASE_MAX_CHARS unless a limit is supplied.
    #[serde(default)]
    pub max_words: Option<u8>,
    /// Most characters per caption; `None` uses the phrase limit of 42.
    #[serde(default)]
    pub max_chars: Option<u8>,
    /// Makes captions only over these clips, keeping the other captions; `None` captions the whole video.
    #[serde(default)]
    pub clip_ids: Option<Vec<String>>,
}

pub const PHRASE_MAX_WORDS: usize = 12;
const GONE: &str = "A selected clip was removed. Select the clips again.";
pub const PHRASE_MAX_CHARS: usize = 42;

impl CaptionRequest {
    fn grouping(&self) -> CaptionGrouping {
        grouping(self.max_words, self.max_chars)
    }
}

/// What Generate captions: the timeline ranges of the clips `clip_ids`, or the whole video, and the heard files there,
/// which it transcribes first when they have no transcript. Caption style tiles show what it would make from the same.
pub struct CaptionScope {
    pub ranges: Option<Vec<TimeRange>>,
    pub heard: HashSet<String>,
}

pub fn caption_scope(project: &Project, clip_ids: Option<&[String]>) -> anyhow::Result<CaptionScope> {
    Ok(match clip_ids {
        Some(ids) => {
            let ranges = transcript::clip_ranges(project, ids).context(GONE)?;
            CaptionScope { heard: transcript::heard_assets_in(project, &ranges), ranges: Some(ranges) }
        }
        None => CaptionScope { ranges: None, heard: transcript::heard_assets(project) },
    })
}

impl CaptionScope {
    /// Every heard file it captions has a transcript.
    pub fn ready(&self, derived: &transcript::Derived) -> bool {
        derived.untranscribed.iter().all(|id| !self.heard.contains(id))
    }
}

/// How Generate groups words into captions: at most `max_words` and `max_chars`, whole phrases without them.
pub fn grouping(max_words: Option<u8>, max_chars: Option<u8>) -> CaptionGrouping {
    CaptionGrouping {
        max_words: max_words.map(usize::from).unwrap_or(PHRASE_MAX_WORDS),
        max_chars: max_chars.map(usize::from).unwrap_or(PHRASE_MAX_CHARS),
        ..CaptionGrouping::default()
    }
}

/// What a recognition job does; captions are built from the words once they are all there.
pub struct SpeechRequest {
    pub model: String,
    pub language: String,
    /// Recognise every heard file again, not only those without a transcript.
    pub refresh: bool,
    pub timing: Timing,
    pub captions: Option<CaptionRequest>,
}

impl SpeechRequest {
    /// The job's kind: `captions` or `transcript`.
    pub fn kind(&self) -> &'static str {
        if self.captions.is_some() { "captions" } else { "transcript" }
    }

    /// What the job is called.
    pub fn label(&self) -> String {
        match self.captions.as_ref().map(|c| c.clip_ids.as_deref()) {
            Some(Some(ids)) => format!("Captions for {}", count_label(ids.len(), "clip", "clips")),
            Some(None) => "Auto captions".into(),
            None => "Transcript".into(),
        }
    }

    /// Checks the request against `project` before the job starts, and answers the heard files it recognises.
    pub fn assets(&self, project: Project) -> Result<Vec<Asset>, String> {
        let clip_ids = self.captions.as_ref().and_then(|c| c.clip_ids.as_deref());
        let heard = caption_scope(&project, clip_ids).map_err(|_| GONE.to_owned())?.heard;
        if heard.is_empty() {
            return Err(if self.captions.as_ref().is_some_and(|c| c.clip_ids.is_some()) {
                "None of the selected clips has sound to caption.".into()
            } else {
                "No video clip with sound on the timeline to transcribe.".into()
            });
        }
        Ok(project.assets.into_iter().filter(|a| heard.contains(&a.id)).collect())
    }

    /// The files of `assets` the job recognises: every one with `refresh`, else those without a transcript. One that
    /// cannot be read is left out, and the transcript says why.
    pub fn unheard(&self, store: &TranscriptStore, mut assets: Vec<Asset>) -> Vec<Asset> {
        assets.retain(|asset| store.get(asset).is_ok_and(|stored| self.refresh || stored.is_none()));
        assets
    }
}

/// Checks the model and the language of a recognition job before anything else.
pub fn check_request(request: &SpeechRequest) -> Result<(), String> {
    if !MODELS.iter().any(|(id, ..)| *id == request.model) {
        return Err("Unknown speech model".into());
    }
    nuzky_analysis::check_language(&request.language).map_err(|e| format!("{e:#}"))
}

/// Recognises `assets` of the project `open` reaches, storing each transcript in `store`, and then, for captions,
/// makes them from the words as one undo step. Answers what the job ends with.
pub fn run_speech(
    open: &impl Open,
    (store, cache): (&TranscriptStore, &Path),
    assets: Vec<Asset>,
    request: &SpeechRequest,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Option<String>> {
    const SWITCHED: &str = "Another project was opened, so the speech recognition result was not applied.";
    let estimated = recognise(store, cache, request.unheard(store, assets), request, cancel, &mut *report)?;
    check_cancelled(cancel)?;
    // Recognition goes on without the word timing model, for example offline; say so.
    let note = match request.timing {
        _ if !estimated => "",
        Timing::Installed => ". Word times are estimated: the word timing model is not downloaded",
        _ => ". Word times are estimated: the word timing model could not be loaded",
    };
    let (view, derived) = open.read(SWITCHED, &mut |host| {
        let view = host.session.state()?;
        let derived = transcript::derive(&view.project, &host.transcripts)?;
        Ok((view, derived))
    })?;
    if derived.words.is_empty() {
        anyhow::bail!(
            derived.unavailable.first().map_or("No speech was recognised.", |u| u.reason.as_str()).to_owned()
        );
    }
    let Some(captions) = &request.captions else {
        let reasons: Vec<&str> = derived.unavailable.iter().map(|u| u.reason.as_str()).collect();
        let unavailable = if reasons.is_empty() { String::new() } else { format!(". {}", reasons.join(" ")) };
        return Ok(Some(count_label(derived.words.len(), "word", "words") + note + &unavailable));
    };
    let scope = caption_scope(&view.project, captions.clip_ids.as_deref())?;
    if let Some(unavailable) = derived.unavailable.iter().find(|u| scope.heard.contains(&u.asset_id)) {
        anyhow::bail!(unavailable.reason.clone());
    }
    anyhow::ensure!(scope.ready(&derived), "A clip was added during recognition. Generate the captions again.");
    report(1.0, Some("Grouping captions"));
    let look = CaptionPreset {
        name: String::new(),
        style: captions.style.clone(),
        anim_in: captions.anim_in,
        anim_out: captions.anim_out,
    };
    let (cmd, count) =
        transcript::prepare_captions(&view, &derived, look, captions.grouping(), scope.ranges.as_deref(), cache)?;
    check_cancelled(cancel)?;
    // Edits made meanwhile that move the speech refuse the captions through the speech layout key.
    let mut cmd = Some(cmd);
    open.edit(SWITCHED, &mut |host| {
        let cmd = cmd.take().context("captions applied twice")?;
        transcript::apply_captions(&host.session, cmd, view.speech_layout_key.clone())
    })?;
    let clips = captions.clip_ids.as_ref().map(|ids| format!(" to {}", count_label(ids.len(), "clip", "clips")));
    Ok(Some(count_label(count, "caption", "captions") + &clips.unwrap_or_default() + note))
}

/// Recognises each file once, in its own time, storing every transcript as soon as it is ready.
/// True when a file's words were to be measured but kept Whisper's estimates.
fn recognise(
    store: &TranscriptStore,
    cache: &Path,
    assets: Vec<Asset>,
    request: &SpeechRequest,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<bool> {
    if assets.is_empty() {
        report(1.0, Some("Using stored transcripts"));
        return Ok(false);
    }
    let mut estimated = false;
    let models = download_speech(&request.model, cancel, |value, phase| report(value, Some(phase)))?;
    let mut recognised = HashSet::new();
    let heard = if request.timing == Timing::Off { 1.0 } else { 0.5 };
    let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
    let mut done = 0.0;
    for asset in &assets {
        check_cancelled(cancel)?;
        // The same file imported twice is recognised once.
        if !recognised.insert(store.fingerprint(asset)?) {
            done += asset.duration_us.max(1) as f64;
            continue;
        }
        let weight = asset.duration_us.max(1) as f64;
        let fraction = |part: f32| ((done + weight * f64::from(part)) / total) as f32;
        report(fraction(0.0), Some("Recognising speech"));
        let stage = |stage| match stage {
            transcript::Stage::Waiting => report(fraction(0.0), Some("Waiting for another transcription")),
            transcript::Stage::Recognising(part) => report(fraction(part * heard), Some("Recognising speech")),
            transcript::Stage::DownloadingAligner(_) => report(fraction(0.5), Some("Downloading word timing model")),
            transcript::Stage::Aligning(part) => {
                report(fraction(heard + part * (1.0 - heard)), Some("Measuring word times"))
            }
        };
        let (language, timing) = (&request.language, request.timing);
        let record =
            transcript::recognise(store, asset, cache, &request.model, &models, language, timing, cancel, stage)
                .with_context(|| format!("Transcribing {}", asset.name))?;
        done += weight;
        estimated |= timing != Timing::Off
            && record.alignment.is_none()
            && !record.words.is_empty()
            && nuzky_analysis::align_model(&record.language).is_some();
    }
    Ok(estimated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn free_space_matches_what_windows_reports() {
        let dir = std::env::current_dir().unwrap();
        let drive = dir.components().next().unwrap().as_os_str().to_string_lossy().trim_end_matches(':').to_owned();
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!("(Get-PSDrive {drive}).Free")])
            .output()
            .unwrap();
        let reported: u64 = String::from_utf8(output.stdout).unwrap().trim().parse().unwrap();
        let measured = free_bytes(&dir.join("missing-model-directory").join("models")).unwrap();
        assert!(measured.abs_diff(reported) <= 64 * 1_048_576, "measured {measured} bytes, Windows reports {reported}");
    }

    #[cfg(unix)]
    #[test]
    fn free_space_matches_df_available() {
        let dir = std::env::current_dir().unwrap();
        let output = std::process::Command::new("df").arg("-Pk").arg(&dir).output().unwrap();
        assert!(output.status.success());
        let output = String::from_utf8(output.stdout).unwrap();
        let available_kb: u64 = output.lines().last().unwrap().split_whitespace().nth(3).unwrap().parse().unwrap();
        let measured = free_bytes(&dir.join("missing-model-directory").join("models")).unwrap();
        assert!(
            measured.abs_diff(available_kb * 1024) <= 64 * 1_048_576,
            "statvfs available: {measured} bytes, df available: {} bytes",
            available_kb * 1024
        );
    }

    #[test]
    fn recognition_takes_files_without_words_or_every_readable_one_again() {
        use crate::transcript::fixtures::{file, store_words};
        use nuzky_engine::model::AssetKind;
        let dir = std::env::temp_dir().join(format!("speech-unheard-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        let files = ["heard", "new", "gone"].map(|id| file(&dir, id, AssetKind::Video));
        store_words(&store, &files[0]);
        std::fs::remove_file(dir.join("gone")).unwrap();
        let taken = |refresh| {
            let request = SpeechRequest {
                model: "small".into(),
                language: "auto".into(),
                refresh,
                timing: Timing::Installed,
                captions: None,
            };
            request.unheard(&store, files.to_vec()).into_iter().map(|a| a.id).collect::<Vec<_>>()
        };
        assert_eq!(taken(false), ["new"]);
        assert_eq!(taken(true), ["heard", "new"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn removing_a_speech_model_frees_it_and_the_helpers_only_with_the_last_one() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp-test")
            .join(format!("speech-remove-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Sparse files of the models' real sizes, so they count as downloaded without taking the space.
        let file = |name: &str, size: u64| std::fs::File::create(dir.join(name)).unwrap().set_len(size).unwrap();
        for (id, _, integrity) in &MODELS[..2] {
            file(&format!("ggml-{id}.bin"), integrity.size);
        }
        file("ggml-base.bin.part", 10);
        file(VAD_MODEL, VAD_INTEGRITY.size);
        let align = nuzky_analysis::ALIGN_MODELS[0].file;
        file(align, 10);
        file("person.onnx", 10);
        file(".recognition.lock", 0);
        let downloaded =
            || speech_models_in(&dir).into_iter().filter(|m| m.downloaded).map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(downloaded(), ["base", "small"]);

        remove_speech_files(&dir, "base").unwrap();
        assert_eq!(downloaded(), ["small"]);
        assert!(!dir.join("ggml-base.bin.part").exists(), "its partial download stays behind");
        assert!(dir.join(VAD_MODEL).exists() && dir.join(align).exists(), "the other model still needs the helpers");

        remove_speech_files(&dir, "small").unwrap();
        assert!(downloaded().is_empty());
        assert!(!dir.join(VAD_MODEL).exists() && !dir.join(align).exists(), "nothing needs the helpers any more");
        assert!(dir.join("person.onnx").exists() && dir.join(".recognition.lock").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

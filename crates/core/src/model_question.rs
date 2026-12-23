//! When an agent's job needs models that are not installed, the app asks the user whether to download them and
//! downloads them as the panels do: the speech model for a transcript, the face and person models for covers,
//! reframing and clip backgrounds, the scene model for describing clips and following what words name, the voice
//! separation model for splitting sound, the enhancing model, the object model and the voice that reads a text aloud. Jobs that need the
//! same kind meanwhile wait for the same answer. Each shell shows the question its own way.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use nuzky_analysis::models_dir;
use nuzky_engine::edit::new_id;
use nuzky_mcp::transcript::{self, download_failed, download_speech};
use nuzky_session::jobs::{Progress, check_cancel};
use nuzky_vision::models::{self, Model};
use nuzky_vision::speak::{self, Voice};
use serde::Serialize;

use crate::jobs::{Jobs, Report};
use crate::read_aloud::{VoiceInfo, download_job};

/// Where the shell shows the user a question, or closes it with none.
pub trait Ui {
    fn show(&self, kind: ModelKind, question: Option<&ModelQuestion>);
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ModelKind {
    Speech,
    Vision,
    Scene,
    Separation,
    Enhance,
    Voice,
    Object,
}

/// What the user is asked, sent as `speech-model-question`, `vision-model-question`, `scene-model-question`,
/// `separation-model-question`, `enhance-model-question`, `voice-model-question` or `object-model-question`; null closes it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModelQuestion {
    pub id: String,
    pub kind: ModelKind,
    /// What the download adds up to; for the speech model the app says it, as it picks the model and the language.
    pub size_mb: Option<u32>,
    /// The voice asked for, with the terms the user has to agree to.
    pub voice: Option<VoiceInfo>,
}

/// One question to the user and the download that follows it.
struct Round {
    question: ModelQuestion,
    voice: Option<Voice>,
    /// The face and person models, or the scene model, it downloads.
    vision: Vec<Model>,
    /// Jobs waiting for the answer; when the last one stops before the user answered, the question closes.
    waiting: usize,
    downloading: bool,
    /// How it ended, for every job that waited on it.
    outcome: Arc<OnceLock<Result<(), String>>>,
}

static ROUNDS: Mutex<[Option<Round>; 7]> = Mutex::new([None, None, None, None, None, None, None]);

impl ModelKind {
    /// The event the question goes out as.
    pub fn event(self) -> &'static str {
        match self {
            Self::Speech => "speech-model-question",
            Self::Vision => "vision-model-question",
            Self::Scene => "scene-model-question",
            Self::Separation => "separation-model-question",
            Self::Enhance => "enhance-model-question",
            Self::Voice => "voice-model-question",
            Self::Object => "object-model-question",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Self::Speech => "the speech model",
            Self::Vision => "the face and person models",
            Self::Scene => "the scene model",
            Self::Separation => "the voice separation model",
            Self::Enhance => "the enhancing model",
            Self::Voice => "the voice",
            Self::Object => "the object model",
        }
    }

    fn without_it(self) -> &'static str {
        match self {
            Self::Speech => {
                "Do not call transcribe again in this conversation. Tell the user what you can do without a \
                 transcript, such as cutting the long silences analyze kind silences finds, and that the Transcript \
                 tab downloads the model whenever they want."
            }
            Self::Vision => {
                "Do not call tools that need them again in this conversation: analyze kind thumbnail_frames, \
                 segment_subject, reframe, clip backgrounds and a person in a 3D scene; take the person out of a \
                 scene that has one. Tell the user what you can do without them, such as choosing a cover frame \
                 yourself with inspect_frames, and that Get set up downloads them whenever \
                 they want."
            }
            Self::Scene => {
                "Do not call describe_clip or track_object again in this conversation. Look at the clips yourself \
                 with frame_sheet or inspect_frames instead, and tell the user the AI asks for the scene model \
                 again with their next message."
            }
            Self::Separation => {
                "Do not call split_voice again in this conversation. Tell the user what you can do without it, such as \
                 Clean voice for steady noise, and that Split voice and background in a clip's Audio settings downloads \
                 it whenever they want."
            }
            Self::Enhance => {
                "Do not call enhance_clip again in this conversation. Go on with the clip as recorded, and tell the \
                 user that Enhance in a clip's Video tab downloads it whenever they want."
            }
            Self::Object => {
                "Do not call mark_object again in this conversation. Go on with the clip as recorded, and tell the \
                 user that Cut out object in a clip's Video tab downloads it whenever they want."
            }
            Self::Voice => {
                "Do not ask for a voice again in this conversation. Offer the user the text as a script to read \
                 themselves, put in the voiceover panel with setScript, and tell them that Voiceover › Read aloud \
                 downloads a voice whenever they want."
            }
        }
    }

    fn close(self, ui: &dyn Ui) {
        ui.show(self, None);
    }
}

/// Blocks an agent's transcription job until the speech model is installed, asking the user first.
pub fn ask_speech(ui: &dyn Ui, cancel: &AtomicBool, progress: &Progress) -> anyhow::Result<()> {
    let installed = || transcript::models(transcript::best_model()).is_ok();
    // Installed meanwhile, by another agent's answer or a panel.
    if installed() {
        return Ok(());
    }
    ask(ui, ModelKind::Speech, None, Vec::new(), None, &installed, cancel, progress)
}

/// Blocks an agent's job until the face and person models, or the scene model, it needs are installed, asking the
/// user first.
pub fn ask_vision(ui: &dyn Ui, needed: &[Model], cancel: &AtomicBool, progress: &Progress) -> anyhow::Result<()> {
    let voice = speak::voice_of(needed).cloned();
    let all_of = |set: &[Model]| needed.iter().all(|m| set.contains(m));
    let kind = match needed {
        _ if all_of(models::SCENE) => ModelKind::Scene,
        _ if all_of(models::SEPARATION) => ModelKind::Separation,
        _ if needed.contains(&models::ENLARGER) => ModelKind::Enhance,
        _ if all_of(models::OBJECT) => ModelKind::Object,
        _ if voice.is_some() => ModelKind::Voice,
        _ => ModelKind::Vision,
    };
    // A question open for another tool's models may download fewer than this one needs; then it asks again.
    loop {
        let missing = models::missing(needed, &models_dir());
        if missing.is_empty() {
            return Ok(());
        }
        let size_mb = missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000) as u32;
        let installed = || models::missing(needed, &models_dir()).is_empty();
        ask(ui, kind, voice.clone(), missing, Some(size_mb), &installed, cancel, progress)?;
    }
}

#[allow(clippy::too_many_arguments)]
fn ask(
    ui: &dyn Ui,
    kind: ModelKind,
    voice: Option<Voice>,
    vision: Vec<Model>,
    size_mb: Option<u32>,
    installed: &dyn Fn() -> bool,
    cancel: &AtomicBool,
    progress: &Progress,
) -> anyhow::Result<()> {
    let slot = kind as usize;
    let outcome = {
        let mut rounds = ROUNDS.lock().unwrap();
        if let Some(round) = rounds[slot].as_mut() {
            round.waiting += 1;
            round.outcome.clone()
        } else {
            let question = ModelQuestion { id: new_id(), kind, size_mb, voice: voice.as_ref().map(VoiceInfo::from) };
            ui.show(kind, Some(&question));
            let outcome = Arc::default();
            rounds[slot] =
                Some(Round { question, voice, vision, waiting: 1, downloading: false, outcome: Arc::clone(&outcome) });
            outcome
        }
    };
    loop {
        if let Some(result) = outcome.get() {
            return result.clone().map_err(anyhow::Error::msg);
        }
        let downloading = {
            let mut rounds = ROUNDS.lock().unwrap();
            let ours = rounds[slot].as_mut().filter(|round| Arc::ptr_eq(&round.outcome, &outcome));
            if cancel.load(Ordering::Relaxed) {
                // A download the user started goes on; a question nobody needs the answer to goes away.
                let unneeded = ours.is_some_and(|ours| {
                    ours.waiting -= 1;
                    ours.waiting == 0 && !ours.downloading
                });
                if unneeded && let Some(ours) = rounds[slot].take() {
                    let _ = ours.outcome.set(Err("CANCELLED: job cancelled".into()));
                    kind.close(ui);
                }
                return check_cancel(cancel);
            }
            let downloading = ours.is_some_and(|ours| ours.downloading);
            // Downloaded meanwhile by a panel, Get set up or the cover editor: nothing is left to ask.
            if !downloading
                && installed()
                && let Some(ours) = rounds[slot].take_if(|r| Arc::ptr_eq(&r.outcome, &outcome))
            {
                let _ = ours.outcome.set(Ok(()));
                kind.close(ui);
                continue;
            }
            downloading
        };
        // The download's own job shows its percentage; this one's would make remaining_s the download's alone.
        let phase = match kind {
            ModelKind::Speech => "downloading_speech_model",
            ModelKind::Vision => "downloading_vision_models",
            ModelKind::Scene => "downloading_scene_model",
            ModelKind::Separation => "downloading_separation_model",
            ModelKind::Enhance => "downloading_enhancing_model",
            ModelKind::Voice => "downloading_voice",
            ModelKind::Object => "downloading_object_model",
        };
        progress.set(if downloading { phase } else { "waiting_for_user" }, None);
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A download the user answered Download to: the shell runs it as a job with Stop, then tells the waiting jobs how it
/// ended with `finish`.
pub struct Download {
    pub kind: ModelKind,
    /// The job's id, already registered with the cancel flag `cancel`.
    pub job_id: String,
    pub cancel: Arc<AtomicBool>,
    question: String,
    voice: Option<Voice>,
    vision: Vec<Model>,
    model: Option<String>,
}

impl Download {
    /// The job's kind and label, as the shell shows the download.
    pub fn job(&self) -> (&'static str, &'static str) {
        match self.kind {
            ModelKind::Speech => ("speech-model", "Speech model"),
            ModelKind::Vision => ("vision-models", "Face and person models"),
            ModelKind::Scene => ("scene-model", "Scene model"),
            ModelKind::Separation => ("separation-model", "Voice separation model"),
            ModelKind::Enhance => ("enhance-model", "Enhancing model"),
            ModelKind::Voice => ("voice-model", "Voice"),
            ModelKind::Object => ("object-model", "Object model"),
        }
    }

    /// The face and person models, or the scene model, it downloads; none for the speech model.
    pub fn models(&self) -> &[Model] {
        &self.vision
    }

    /// Downloads the models the question was about, for the speech model the one the app named.
    pub fn run(&self, report: Report) -> anyhow::Result<()> {
        let progress = |value: f32, phase: &str| report(value, Some(phase));
        match self.kind {
            ModelKind::Speech => {
                download_speech(self.model.as_deref().unwrap_or_default(), &self.cancel, progress).map(|_| ())
            }
            ModelKind::Vision => nuzky_mcp::vision_models::download_models(
                &self.vision,
                false,
                "Downloading face and person models",
                &self.cancel,
                progress,
            )
            .map_err(|error| download_failed(error, "face and person models")),
            ModelKind::Scene => nuzky_mcp::vision_models::download_models(
                &self.vision,
                false,
                "Downloading the scene model",
                &self.cancel,
                progress,
            )
            .map_err(|error| download_failed(error, "the scene model")),
            ModelKind::Separation => nuzky_mcp::vision_models::download_models(
                &self.vision,
                false,
                "Downloading the voice separation model",
                &self.cancel,
                progress,
            )
            .map_err(|error| download_failed(error, "the voice separation model")),
            ModelKind::Enhance => nuzky_mcp::vision_models::download_models(
                &self.vision,
                false,
                "Downloading the enhancing model",
                &self.cancel,
                progress,
            )
            .map_err(|error| download_failed(error, "the enhancing model")),
            ModelKind::Object => nuzky_mcp::vision_models::download_models(
                &self.vision,
                false,
                "Downloading the object model",
                &self.cancel,
                progress,
            )
            .map_err(|error| download_failed(error, "the object model")),
            ModelKind::Voice => {
                let voice = self.voice.as_ref().ok_or_else(|| anyhow::anyhow!("The question names no voice"))?;
                nuzky_mcp::read_aloud::download(voice, &self.cancel, progress)
            }
        }
    }

    /// Tells the jobs waiting on the question how the download ended: `failed` with why, or done.
    pub fn finish(self, failed: Option<String>) {
        let (what, without_it) = (self.kind.what(), self.kind.without_it());
        let outcome = match failed {
            None => Ok(()),
            Some(_) if self.cancel.load(Ordering::Relaxed) => {
                Err(format!("MODEL_DECLINED: the user stopped downloading {what}. {without_it}"))
            }
            Some(error) => Err(format!("MODEL_MISSING: {what} could not be downloaded ({error}). {without_it}")),
        };
        if let Some(round) =
            ROUNDS.lock().unwrap()[self.kind as usize].take_if(|round| round.question.id == self.question)
        {
            let _ = round.outcome.set(outcome);
        }
    }
}

impl ModelKind {
    /// Tells the jobs waiting on the question of this kind that its download could not start, for `message`.
    pub fn not_started(self, message: &str) {
        if let Some(round) = ROUNDS.lock().unwrap()[self as usize].take() {
            let _ = round.outcome.set(Err(format!("MODEL_MISSING: {message}. {}", self.without_it())));
        }
    }
}

/// The user's answer to question `id`: Not now tells the agents; Download registers the download in `jobs` and
/// answers it for the shell to run. For the speech model Download names the `model` the app uses. Nothing when the
/// question was answered already or no agent waits for it any more.
pub fn answer(
    ui: &dyn Ui,
    jobs: &Jobs,
    id: &str,
    download: bool,
    model: Option<String>,
) -> Result<Option<Download>, String> {
    let mut rounds = ROUNDS.lock().unwrap();
    let Some(slot) = rounds.iter().position(|r| r.as_ref().is_some_and(|r| r.question.id == id && !r.downloading))
    else {
        return Ok(None);
    };
    let current = rounds[slot].as_mut().unwrap();
    let kind = current.question.kind;
    let (what, without_it) = (kind.what(), kind.without_it());
    if !download {
        kind.close(ui);
        let _ = current
            .outcome
            .set(Err(format!("MODEL_DECLINED: the user chose not to download {what} now. {without_it}")));
        rounds[slot] = None;
        return Ok(None);
    }
    let voice = current.voice.clone();
    if let Some(voice) = &voice
        && !nuzky_mcp::read_aloud::agreed(voice)
    {
        return Err(format!("TERMS_NOT_AGREED: Agree to the terms of the voice {} first.", voice.name));
    }
    let (job_id, busy) = match kind {
        ModelKind::Speech => (format!("speech-model:{id}"), "The speech model is already downloading"),
        ModelKind::Vision => (format!("vision-models:{id}"), "The face and person models are already downloading"),
        ModelKind::Scene => (format!("scene-model:{id}"), "The scene model is already downloading"),
        ModelKind::Separation => {
            (format!("separation-model:{id}"), "The voice separation model is already downloading")
        }
        ModelKind::Enhance => (format!("enhance-model:{id}"), "The enhancing model is already downloading"),
        ModelKind::Object => (format!("object-model:{id}"), "The object model is already downloading"),
        ModelKind::Voice => (
            voice.as_ref().map_or_else(|| format!("voice-model:{id}"), download_job),
            "The voice is already downloading",
        ),
    };
    // Another download of the same models runs, e.g. the cover editor's: the question stays until it ends.
    let Some(cancel) = jobs.register(&job_id) else {
        ui.show(kind, Some(&current.question));
        if kind == ModelKind::Voice && !jobs.lock().unwrap().contains_key(&job_id) {
            return Err("Another voice is downloading. Answer again once it is done.".into());
        }
        return Err(format!("{busy}. The AI goes on once it is done."));
    };
    kind.close(ui);
    current.downloading = true;
    let vision = current.vision.clone();
    Ok(Some(Download { kind, job_id, cancel, question: id.to_owned(), voice, vision, model }))
}

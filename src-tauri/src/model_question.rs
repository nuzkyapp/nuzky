//! The questions an agent's job asks when it needs models that are not installed (`nuzky_core::model_question`),
//! shown in the window as `speech-model-question`, `vision-model-question` or `scene-model-question`, and the
//! download the user's answer starts as a job.

use std::sync::atomic::{AtomicBool, Ordering};

use nuzky_core::model_question::{ModelKind, Ui};
use nuzky_session::jobs::Progress;
use nuzky_vision::models::Model;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;
use crate::jobs::{Reporter, ensure_mattes, unregister};

pub use nuzky_core::model_question::ModelQuestion;

/// The window, where the questions show.
struct Window<'a>(&'a AppHandle);

impl Ui for Window<'_> {
    fn show(&self, kind: ModelKind, question: Option<&ModelQuestion>) {
        self.0.emit(kind.event(), question).ok();
    }
}

/// Blocks an agent's transcription job until the speech model is installed, asking the user first.
pub fn ask_speech(app: &AppHandle, cancel: &AtomicBool, progress: &Progress) -> anyhow::Result<()> {
    nuzky_core::model_question::ask_speech(&Window(app), cancel, progress)
}

/// Blocks an agent's job until the face and person models, or the scene model, it needs are installed, asking the
/// user first.
pub fn ask_vision(app: &AppHandle, needed: &[Model], cancel: &AtomicBool, progress: &Progress) -> anyhow::Result<()> {
    nuzky_core::model_question::ask_vision(&Window(app), needed, cancel, progress)
}

/// The user's answer to question `id`: Download starts the download as a job with Stop; Not now tells the agents. For
/// the speech model Download names the `model` the app uses.
#[tauri::command]
pub fn answer_model_question(app: AppHandle, id: String, download: bool, model: Option<String>) -> Result<(), String> {
    let jobs = &app.state::<AppState>().jobs;
    let Some(download) = nuzky_core::model_question::answer(&Window(&app), jobs, &id, download, model)? else {
        return Ok(());
    };
    let (job_id, model_kind) = (download.job_id.clone(), download.kind);
    let worker_app = app.clone();
    let spawned = std::thread::Builder::new().name("model-question".into()).spawn(move || {
        let (kind, label) = download.job();
        let mut rep = Reporter::new(&worker_app, &download.job_id, kind, label.into());
        let result = download.run(&mut |p, phase| rep.progress(p, phase));
        let failed = result.as_ref().err().map(|error| format!("{error:#}"));
        rep.finish(result.map(|()| None), download.cancel.load(Ordering::Relaxed));
        // Clip backgrounds that waited for the person model find the person now.
        let state = worker_app.state::<AppState>();
        if matches!(download.kind, ModelKind::Vision | ModelKind::Enhance | ModelKind::Object)
            && failed.is_none()
            && let Ok(open) = state.project()
        {
            ensure_mattes(&state, &open);
        }
        unregister(&worker_app, &download.job_id);
        download.finish(failed);
    });
    if let Err(error) = spawned {
        unregister(&app, &job_id);
        let message = format!("Starting the download: {error}");
        model_kind.not_started(&message);
        return Err(message);
    }
    Ok(())
}

//! The face and person models agents' tools need, and how the open app gets them: it asks the user while the tool's
//! job waits. Without the app, as in a headless bridge where nobody can be asked, the tools answer MODEL_MISSING.
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Result, bail};
use nuzky_analysis::models_dir;
use nuzky_engine::model::Project;
use nuzky_session::jobs::Progress;
use nuzky_vision::models::{self, Model};

type AskForModels = dyn Fn(&[Model], &AtomicBool, &Progress) -> Result<()> + Send + Sync;
static ASK_FOR_MODELS: OnceLock<Box<AskForModels>> = OnceLock::new();

/// Why this agent cannot have the models: the user said not now, stopped the download or it failed.
pub(crate) type Refused = Arc<Mutex<Option<String>>>;

/// How the app gets the models a tool needs: it asks the user and downloads them when they agree, blocking until
/// they are installed, and fails with what the agent should do when they do not.
pub fn ask_for_models_with(ask: impl Fn(&[Model], &AtomicBool, &Progress) -> Result<()> + Send + Sync + 'static) {
    let _ = ASK_FOR_MODELS.set(Box::new(ask));
}

/// Before a tool starts its job: with the app, missing models are asked for inside the job, unless the user
/// already refused them to this agent.
pub(crate) fn check(needed: &[Model], refused: &Refused) -> Result<()> {
    let dir = nuzky_analysis::models_dir();
    if ASK_FOR_MODELS.get().is_none() {
        return models::require(needed, &dir);
    }
    nuzky_vision::runtime::require()?;
    if !models::missing(needed, &dir).is_empty()
        && let Some(reason) = refused.lock().unwrap().clone()
    {
        bail!(reason);
    }
    Ok(())
}

/// Inside the job: waits while the app asks the user for the missing models and downloads them.
pub(crate) fn ensure(needed: &[Model], refused: &Refused, cancel: &AtomicBool, progress: &Progress) -> Result<()> {
    let Some(ask) = ASK_FOR_MODELS.get() else { return Ok(()) };
    if models::missing(needed, &nuzky_analysis::models_dir()).is_empty() {
        return Ok(());
    }
    if let Some(reason) = refused.lock().unwrap().clone() {
        bail!(reason);
    }
    ask(needed, cancel, progress).inspect_err(|error| {
        if !error.to_string().starts_with("CANCELLED") {
            *refused.lock().unwrap() = Some(format!("{error:#}"));
        }
    })
}

/// Finds the person in the frames the project's clip backgrounds show, follows the objects cut out of clips and measures the eyes its clips with eye
/// contact show and copies its enhanced clips, getting the models first; a person in a 3D scene does without the subject
/// model.
pub(crate) fn prepare_mattes(
    project: &Project,
    cache: &Path,
    refused: &Refused,
    cancel: &AtomicBool,
    progress: &Progress,
) -> Result<()> {
    if nuzky_engine::matte::prepared(cache, project) {
        return Ok(());
    }
    if !nuzky_engine::matte::missing(cache, project).is_empty() {
        let held = nuzky_engine::matte::held_unseen(cache, project);
        let asked = ensure(if held { models::PERSON } else { models::BACKGROUND }, refused, cancel, progress);
        if asked.is_err() && !models::missing(models::BACKGROUND, &nuzky_analysis::models_dir()).is_empty() {
            asked?;
        }
    }
    let objects = !nuzky_engine::object::missing(cache, project).is_empty();
    if objects {
        ensure(models::OBJECT, refused, cancel, progress)?;
    }
    if !nuzky_engine::eyes::missing(cache, project).is_empty() {
        ensure(models::EYES, refused, cancel, progress)?;
    }
    let models = nuzky_analysis::models_dir();
    let rest = nuzky_engine::enhance::off(project);
    let phase = if objects { "following_the_object" } else { "finding_the_person" };
    nuzky_vision::matte::prepare(&rest, cache, &models, cancel, &mut |p| progress.set(phase, Some(p)))?;
    if !nuzky_engine::enhance::missing(cache, project).is_empty() {
        ensure(models::ENHANCE, refused, cancel, progress)?;
    }
    nuzky_vision::matte::prepare(project, cache, &models, cancel, &mut |p| progress.set("enhancing", Some(p)))
}

/// Downloads the models that are missing, each checked against its pinned SHA-256. `repair` checks the
/// installed ones too and downloads again any whose contents are damaged.
pub fn download_models(
    list: &[Model],
    repair: bool,
    phase: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32, &str),
) -> anyhow::Result<()> {
    let dir = models_dir();
    let missing = if repair { list.to_vec() } else { models::missing(list, &dir) };
    let total = missing.iter().map(|m| m.size).sum::<u64>().max(1) as f32;
    let mut before = 0;
    for model in &missing {
        let integrity = crate::model_download::Integrity { size: model.size, sha256: model.sha256 };
        if repair {
            crate::model_download::doubt(&model.path(&dir));
        }
        crate::model_download::download(
            &crate::model_download::huggingface(&crate::model_download::github(model.url)),
            &model.path(&dir),
            integrity,
            cancel,
            |part| progress((before as f32 + part * model.size as f32) / total, phase),
        )?;
        before += model.size;
    }
    nuzky_engine::matte::look_again();
    Ok(())
}

//! The face and person models and the work that reads them: getting them, finding the person behind clip
//! backgrounds before an export, Reframe, following what the user boxed and the face check.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use nuzky_analysis::models_dir;
use nuzky_engine::model::Project;
use nuzky_mcp::transcript::download_failed;
use nuzky_session::{Expect, SessionState, Stamp};
use nuzky_vision::models::{self as vision, Model};
use serde::Serialize;

use crate::jobs::{Open, Report, check_cancelled};

/// The models exporting the open project downloads before it renders: the person model of its clip backgrounds, the
/// face models of its eye contact, the model of its split sound and their size. Neither when ONNX Runtime cannot load, as the export then downloads
/// nothing and fails saying why.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportModels {
    pub background: bool,
    pub eyes: bool,
    /// The model that splits the sound of clips playing the voice or the background alone.
    pub separation: bool,
    pub size_mb: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VisionModels {
    /// Download size of what is missing.
    pub size_mb: u64,
    pub downloaded: bool,
    /// Why covers cannot run on this computer at all, so nothing should be downloaded.
    pub unavailable: Option<String>,
}

/// The models of a set: "background" for a clip's background, "person" for a person in a 3D scene, "eyes" for eye
/// contact, "separation" for splitting sound, otherwise every model, which covers need.
pub fn set(set: Option<&str>) -> &'static [Model] {
    match set {
        Some("background") => vision::BACKGROUND,
        Some("person") => vision::PERSON,
        Some("eyes") => vision::EYES,
        Some("separation") => vision::SEPARATION,
        _ => vision::ALL,
    }
}

/// What a download of a set is called, and the phase it reports.
pub fn set_label(set: Option<&str>) -> (&'static str, &'static str) {
    match set {
        Some("background") => ("Person model", "Downloading the person model"),
        Some("person") => ("Person models", "Downloading the person models"),
        Some("eyes") => ("Face models", "Downloading the face models"),
        Some("separation") => ("Voice separation model", "Downloading the voice separation model"),
        _ => ("Cover models", "Downloading cover models"),
    }
}

/// The face and subject models covers need, or the person model of a clip's background: whether they can run,
/// are installed and what is left to get.
pub fn vision_models(name: Option<&str>) -> VisionModels {
    let missing = vision::missing(set(name), &models_dir());
    VisionModels {
        size_mb: missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000),
        downloaded: missing.is_empty(),
        unavailable: nuzky_vision::runtime::require().err().map(|e| format!("{e:#}")),
    }
}

/// Downloads the missing models of the set, each checked against its pinned SHA-256; `repair` also downloads again
/// the installed ones whose contents are damaged.
pub fn download(name: Option<&str>, repair: bool, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    let (label, phase) = set_label(name);
    nuzky_mcp::vision_models::download_models(set(name), repair, phase, cancel, |value, phase| {
        report(value, Some(phase))
    })
    .map_err(|error| download_failed(error, &label.to_lowercase()))
}

/// The sets of models that finding the person behind the project's clip backgrounds and measuring the eyes of its
/// clips with eye contact still need, with what they are called: each set whose work is not done and that is not
/// installed.
fn models_to_get(project: &Project, cache: &Path) -> Vec<(&'static [Model], &'static str)> {
    let dir = models_dir();
    let mattes = !nuzky_engine::matte::missing(cache, project).is_empty();
    let eyes = !nuzky_engine::eyes::missing(cache, project).is_empty();
    let held = nuzky_engine::matte::held_unseen(cache, project);
    [
        (mattes, vision::BACKGROUND, "person model"),
        (held, vision::MASK, "subject model"),
        (eyes, vision::EYES, "face models"),
    ]
    .into_iter()
    .filter(|&(needed, set, _)| needed && !vision::missing(set, &dir).is_empty())
    .map(|(_, set, what)| (set, what))
    .collect()
}

/// Finds the person behind whom the project's clip backgrounds go and measures the eyes of its clips with eye
/// contact and the camera's motion of its stabilized ones, downloading the person and face models first when they need
/// them, so an export or a cover has them as the preview shows them. A person in a 3D scene does without what they hold
/// when the subject model cannot be had.
pub fn prepare_mattes(project: &Project, cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    if nuzky_engine::matte::prepared(cache, project) && !nuzky_engine::matte::held_unseen(cache, project) {
        return Ok(());
    }
    let mut sets = models_to_get(project, cache);
    // Models that could not run are not worth downloading.
    if !sets.is_empty()
        && let Err(error) = nuzky_vision::runtime::require()
    {
        sets.retain(|(set, _)| *set != vision::MASK);
        if !sets.is_empty() {
            return Err(error);
        }
    }
    for (set, what) in sets {
        let phase = format!("Downloading the {what}");
        let got = nuzky_mcp::vision_models::download_models(set, false, &phase, cancel, |value, phase| {
            report(value, Some(phase))
        });
        match got {
            Err(error) if set == vision::MASK && !cancel.load(Ordering::Relaxed) => {
                log::warn!("Going on without the subject model: {error:#}");
            }
            got => got.map_err(|error| download_failed(error, what))?,
        }
    }
    nuzky_engine::matte::look_again();
    let person = !nuzky_engine::matte::missing(cache, project).is_empty()
        || !nuzky_engine::eyes::missing(cache, project).is_empty();
    let phase = if person { "Finding the person" } else { "Measuring the camera's motion" };
    nuzky_vision::matte::prepare(project, cache, &models_dir(), cancel, &mut |p| report(p, Some(phase)))
}

/// How stabilizing the clips of a project is getting on.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stabilizing {
    /// Files whose camera motion waits to be measured, whether or not a job works on them now.
    pub waiting: Vec<String>,
    /// What came of the clips asked for that are stabilized and measured, by clip.
    pub clips: std::collections::HashMap<String, nuzky_engine::stabilize::Stabilized>,
}

pub fn stabilizing(project: &Project, cache: &Path, clip_ids: &[String]) -> Stabilizing {
    let mut cameras = nuzky_engine::stabilize::Cameras::new(cache.to_owned());
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| clip_ids.contains(&c.id));
    Stabilizing {
        clips: clips.filter_map(|c| Some((c.id.clone(), cameras.result(project, c)?))).collect(),
        waiting: nuzky_engine::stabilize::missing(cache, project).into_iter().map(|(asset, _)| asset.path).collect(),
    }
}

/// What an export of `project` would download first, for the export dialog to say so.
pub fn export_models(project: &Project, cache: &Path) -> ExportModels {
    let mut sets = models_to_get(project, cache);
    if nuzky_engine::stems::available().is_ok()
        && !nuzky_engine::stems::missing(cache, project).is_empty()
        && !vision::missing(vision::SEPARATION, &models_dir()).is_empty()
    {
        sets.push((vision::SEPARATION, "voice separation model"));
    }
    if sets.is_empty() || nuzky_vision::runtime::require().is_err() {
        return ExportModels::default();
    }
    let dir = models_dir();
    let bytes: u64 = sets.iter().flat_map(|(set, _)| vision::missing(set, &dir)).map(|m| m.size).sum();
    ExportModels {
        background: sets.iter().any(|(set, _)| *set == vision::BACKGROUND || *set == vision::MASK),
        eyes: sets.iter().any(|(set, _)| *set == vision::EYES),
        separation: sets.iter().any(|(set, _)| *set == vision::SEPARATION),
        size_mb: bytes.div_ceil(1_000_000),
    }
}

/// Gets the face model Reframe, following a face and the face check read, as one job does.
pub fn download_face_model(cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    nuzky_mcp::vision_models::download_models(
        vision::REFRAME,
        false,
        "Downloading the face model",
        cancel,
        |value, phase| report(value, Some(phase)),
    )
}

/// An edit a job made on the project it was started for.
pub struct Placed<T> {
    pub found: T,
    /// The step to undo, or none when the clips were already placed so.
    pub step: Option<Stamp>,
}

/// Applies `commands` worked out from `view` as one undo step, refused when the project changed since (`changed`).
fn place(
    open: &impl Open,
    view: &SessionState,
    commands: Vec<nuzky_engine::edit::EditCmd>,
    switched: &str,
    changed: &str,
) -> anyhow::Result<Option<Stamp>> {
    let mut commands = Some(commands);
    let edited = open.edit(switched, &mut |host| {
        let expect = Expect { revision: Some(view.stamp.revision), speech_layout_key: None };
        host.session.edit(commands.take().unwrap_or_default(), None, expect).map_err(|error| {
            if error.to_string().starts_with("STALE_REVISION") { anyhow::anyhow!("{changed}") } else { error }
        })
    })?;
    Ok((edited.stamp.revision != view.stamp.revision).then_some(edited.stamp))
}

/// Places the clips `clip_ids`, or every clip, to keep the speaker's face in a `width`×`height` canvas, as one undo
/// step on the project of `view`. The face model is there already (`download_face_model`).
pub fn reframe(
    open: &impl Open,
    view: &SessionState,
    (width, height): (u32, u32),
    clip_ids: Option<&[String]>,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Placed<nuzky_vision::reframe::Reframe>> {
    let switched = "Another project was opened, so the reframe result was not applied.";
    let cache = open.read(switched, &mut |host| Ok(host.cache_dir.clone()))?;
    let models = models_dir();
    let mut result =
        nuzky_vision::reframe::reframe(&view.project, &models, (width, height), clip_ids, &cache, cancel, &mut |p| {
            report(p, Some("Following the face"))
        })?;
    check_cancelled(cancel)?;
    let changed = "The project changed while following the face. Reframe again.";
    let step = place(open, view, std::mem::take(&mut result.commands), switched, changed)?;
    Ok(Placed { found: result, step })
}

/// Follows what the user boxed in a video clip's picture at `at_us` (`region` in fractions of the upright picture)
/// and places the clip to keep it in the frame, as one undo step on the project of `view`.
pub fn follow(
    open: &impl Open,
    view: &SessionState,
    clip_id: &str,
    at_us: i64,
    region: [f32; 4],
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Placed<nuzky_vision::follow::Followed>> {
    let switched = "Another project was opened, so the clip was not moved.";
    let cache = open.read(switched, &mut |host| Ok(host.cache_dir.clone()))?;
    let mut followed = nuzky_vision::follow::follow(&view.project, clip_id, at_us, region, &cache, cancel, &mut |p| {
        report(p, Some("Following"))
    })?;
    check_cancelled(cancel)?;
    let changed = "The project changed while following. Follow it again.";
    let step = place(open, view, std::mem::take(&mut followed.commands), switched, changed)?;
    Ok(Placed { found: followed, step })
}

/// The faces covered by something drawn over them in `project`, as the face check reports them. The face model is
/// there already (`download_face_model`).
pub fn face_check(
    project: &Project,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Vec<nuzky_vision::covered::Covered>> {
    let covered = nuzky_vision::covered::covered_faces(project, &models_dir(), cancel, &mut |p| {
        report(p, Some("Looking for faces"))
    })?;
    check_cancelled(cancel)?;
    Ok(covered)
}

//! What reads the face and person models on the phone: getting them, reframing clips to follow a face, a cover's
//! best frames and the mask of its person, and the person's outline in clips with a background. Each is a job that
//! downloads the models it lacks first, as on the desktop.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, anyhow, ensure};
use nuzky_analysis::models_dir;
use nuzky_engine::edit::new_id;
use nuzky_engine::gpu::Image;
use nuzky_engine::model::{Project, ThumbnailFormat};
use nuzky_engine::render::{Renderer, Wait};
use nuzky_engine::thumbnail::picture;
use nuzky_mcp::transcript::download_failed;
use nuzky_mcp::vision_models::download_models;
use nuzky_session::Expect;
use nuzky_session::host::Host;
use nuzky_vision::mask::Phase;
use nuzky_vision::models::{self, Model};
use serde_json::{Value, json};

use crate::jobs::{self, Report};
use crate::work::write_png;

fn set(name: &str) -> &'static [Model] {
    match name {
        "background" => models::BACKGROUND,
        _ => models::ALL,
    }
}

/// The size of each set of models and what of it is not on the phone yet, in bytes: `all` is what Get set up
/// offers, the others what one feature reads.
pub fn models() -> Value {
    let dir = models_dir();
    let sizes = |set: &[Model]| {
        json!({
            "bytes": set.iter().map(|m| m.size).sum::<u64>(),
            "missing": models::missing(set, &dir).iter().map(|m| m.size).sum::<u64>(),
        })
    };
    json!({
        "all": sizes(models::ALL), "reframe": sizes(models::REFRAME), "frames": sizes(models::FRAMES),
        "mask": sizes(models::MASK), "background": sizes(models::BACKGROUND),
    })
}

fn get(set: &[Model], cancel: &AtomicBool, report: Report) -> Result<()> {
    download_models(set, false, "Downloading the face models", cancel, |part, phase| report(part, phase))
        .map_err(|error| download_failed(error, "face models"))
}

/// Downloads the models of `name` (`all` or `background`) that are missing, each checked against its pinned
/// SHA-256, continuing where a download stopped.
pub fn download(name: &str) -> Result<Value> {
    let set = set(name);
    jobs::spawn("vision-models", move |cancel, report| {
        get(set, cancel, report)?;
        Ok(models())
    })
}

/// Finds the person in every frame the project's clip backgrounds show that is not found yet, which an export
/// needs first.
pub fn mattes(project: &Project, cache: &Path, cancel: &AtomicBool, report: Report) -> Result<()> {
    if nuzky_engine::matte::prepared(cache, project) {
        return Ok(());
    }
    if !nuzky_engine::matte::missing(cache, project).is_empty() {
        get(models::BACKGROUND, cancel, report)?;
    }
    if !nuzky_engine::eyes::missing(cache, project).is_empty() {
        get(models::EYES, cancel, report)?;
    }
    nuzky_vision::matte::prepare(project, cache, &models_dir(), cancel, &mut |part| report(part, "Finding the person"))
}

/// The mask of the person in a cover's `frame`, from the cache or made now.
pub fn mask(frame: &Image, cache: &Path, cancel: &AtomicBool, report: Report) -> Result<Vec<u8>> {
    get(models::MASK, cancel, report)?;
    let size = (frame.width, frame.height);
    Ok(nuzky_vision::subject_alpha(&frame.data, size, &models_dir(), cache, cancel, &mut finding(report))?.0)
}

/// Changes the canvas to `width`×`height` and places every clip to keep the speaker's face in it, as one undo step.
pub fn reframe(host: Arc<Host>, width: u32, height: u32) -> Result<Value> {
    nuzky_vision::runtime::require()?;
    let view = host.session.state()?;
    jobs::spawn("reframe", move |cancel, report| {
        get(models::REFRAME, cancel, report)?;
        let found =
            nuzky_vision::reframe::reframe(&view.project, &models_dir(), (width, height), None, cancel, &mut |part| {
                report(part, "Following the face")
            })?;
        jobs::check(cancel)?;
        ensure!(crate::is_open(&host), "Another project was opened, so the reframe result was not applied.");
        let expect = Expect { revision: Some(view.stamp.revision), speech_layout_key: None };
        let edited = host.session.edit(found.commands, None, expect).map_err(|error| {
            if error.to_string().starts_with("STALE_REVISION") {
                anyhow!("The project changed while following the face. Reframe again.")
            } else {
                error
            }
        })?;
        // The step to undo, or none when the clips were already placed so.
        let step = (edited.stamp.revision != view.stamp.revision).then_some(edited.stamp.revision);
        Ok(json!({ "followed": found.followed.len(), "centred": found.centred.len(), "revision": step }))
    })
}

fn finding(report: Report<'_>) -> impl FnMut(Phase) + '_ {
    |phase| report(0.0, if phase == Phase::Waiting { "Waiting for another mask" } else { "Finding the person" })
}

/// Cuts the person out of the timeline's frame at `time_us`, or of the project image `image` a cover is made from,
/// into the cache, where `look::cover` finds the mask.
pub fn cover_mask(project: Project, time_us: i64, image: Option<String>, cache: PathBuf) -> Result<Value> {
    nuzky_vision::runtime::require()?;
    if image.is_none() {
        let past = "The cover's frame is past the end of the video. Choose its frame again.";
        ensure!((0..project.duration_us()).contains(&time_us), past);
    }
    jobs::spawn("cover-mask", move |cancel, report| {
        get(models::MASK, cancel, report)?;
        let dir = models_dir();
        let mask = match image {
            Some(id) => {
                let still = Renderer::new().context("Starting the cover renderer")?.still(&project, &id)?;
                let size = (still.width, still.height);
                let rgba = Arc::unwrap_or_clone(still.data);
                nuzky_vision::segment_picture(rgba, size, &dir, &cache, cancel, &mut finding(report))?
            }
            None => nuzky_vision::segment_subject(&project, time_us, &dir, &cache, cancel, &mut finding(report))?,
        };
        Ok(json!({ "person": mask.person, "found": mask.subject_box.is_some() }))
    })
}

/// About 240 pixels on the long side, in the canvas's shape.
fn still_size(project: &Project) -> (u32, u32) {
    let (w, h) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let k = 240.0 / w.max(h);
    ((((w * k).round() as u32).max(16)) & !1, (((h * k).round() as u32).max(16)) & !1)
}

/// The frames of the whole timeline that suit a cover of `format` best, best first, each with a small picture in
/// the cache.
pub fn cover_pick(project: Project, format: ThumbnailFormat, cache: PathBuf) -> Result<Value> {
    ensure!(project.duration_us() > 0, "Add a video to the timeline first.");
    nuzky_vision::runtime::require()?;
    jobs::spawn("cover-pick", move |cancel, report| {
        get(models::FRAMES, cancel, report)?;
        let vision = match format {
            ThumbnailFormat::Cover9x16 => nuzky_vision::Format::Vertical,
            ThumbnailFormat::Youtube16x9 => nuzky_vision::Format::Wide,
        };
        // Which frame suits a cover does not depend on what is behind the person.
        let plain = nuzky_engine::matte::without_backgrounds(&project);
        let found = nuzky_vision::thumbnail_frames(&plain, &models_dir(), Some(vision), cancel, &mut |phase, done| {
            let label = match phase {
                nuzky_vision::thumbnails::Phase::Looking => "Looking through the video",
                nuzky_vision::thumbnails::Phase::Scoring => "Scoring frames",
            };
            report(done, label)
        })?;
        let dir = cache.join("cover-picks");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir)?;
        let shown = picture(&project);
        let mut renderer = crate::work::renderer(&cache)?;
        let (w, h) = still_size(&project);
        let mut candidates = Vec::with_capacity(found.len());
        for candidate in &found {
            let rgba = renderer.render_until(&shown, candidate.time_us, w, h, Wait::Exact, false, cancel)?;
            jobs::check(cancel)?;
            let still = dir.join(format!("{}.png", new_id()));
            write_png(&still, w, h, &rgba)?;
            candidates.push(json!({
                "timeUs": candidate.time_us, "score": candidate.score, "face": !candidate.faces.is_empty(),
                "still": still,
            }));
        }
        Ok(json!({ "format": format, "candidates": candidates }))
    })
}

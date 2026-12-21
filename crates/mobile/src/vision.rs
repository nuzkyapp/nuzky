//! What reads the face and person models on the phone: getting them, reframing clips to follow a face, a cover's
//! best frames and the mask of its person, and the person's outline in clips with a background. Each is a job that
//! downloads the models it lacks first, as on the desktop.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail, ensure};
use nuzky_analysis::models_dir;
use nuzky_core::cover::MaskOf;
use nuzky_core::jobs::Open;
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{Project, ThumbnailFormat};
use nuzky_mcp::transcript::download_failed;
use nuzky_mcp::vision_models::download_models;
use nuzky_session::host::Host;
use nuzky_vision::models::{self, Model};
use serde_json::{Value, json};

use crate::jobs::{self, Report};
use crate::work::{check_room, write_png};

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
        "mask": sizes(models::MASK), "background": sizes(models::BACKGROUND), "eyes": sizes(models::EYES),
    })
}

/// Downloads the models of `set` the phone lacks.
pub fn get(set: &[Model], cancel: &AtomicBool, report: Report) -> Result<()> {
    let dir = models_dir();
    check_room(models::missing(set, &dir).iter().map(|model| (model.path(&dir), model.size)))?;
    download_models(set, false, "Downloading the face models", cancel, |part, phase| report(part, phase))
        .map_err(|error| download_failed(error, "face models"))
}

/// Downloads the models of `name` (`all`, `background` or `eyes`) that are missing, each checked against its pinned
/// SHA-256, continuing where a download stopped. What the open project's clips waited for them to find starts then.
pub fn download(name: &str) -> Result<Value> {
    let set = nuzky_core::vision::set(Some(name));
    let id = format!("vision-models:{}", new_id());
    let work = move |cancel: &AtomicBool, report: Report| {
        get(set, cancel, report)?;
        Ok(models())
    };
    jobs::spawn_as(id.clone(), id, "vision-models", work, crate::prepare::go_on)
}

/// The open project, as a job started for it reaches it: while it is still the open one.
pub struct Opened(pub Arc<Host>);

impl Open for Opened {
    fn read<T>(&self, switched: &str, read: &mut dyn FnMut(&Host) -> Result<T>) -> Result<T> {
        ensure!(crate::is_open(&self.0), "{switched}");
        read(&self.0)
    }

    fn edit<T>(&self, switched: &str, edit: &mut dyn FnMut(&Host) -> Result<T>) -> Result<T> {
        self.read(switched, edit)
    }
}

/// Changes the canvas to `size` and places the clips `clip_ids`, or every one, to keep the speaker's face in it, as one
/// undo step.
pub fn reframe(host: Arc<Host>, size: (u32, u32), clip_ids: Option<Vec<String>>) -> Result<Value> {
    nuzky_vision::runtime::require()?;
    let view = host.session.state()?;
    let open = Opened(host);
    jobs::spawn("reframe", move |cancel, report| {
        get(models::REFRAME, cancel, report)?;
        let placed = nuzky_core::vision::reframe(&open, &view, size, clip_ids.as_deref(), cancel, &mut |p, phase| {
            report(p, phase.unwrap_or_default())
        })?;
        let step = placed.step.map(|stamp| stamp.revision);
        Ok(json!({ "followed": placed.found.followed.len(), "centred": placed.found.centred.len(), "revision": step }))
    })
}

/// Cuts the person out of the timeline's frame at `time_us`, or of the project image `image` a cover is made from,
/// into the cache, where `look::cover` finds the mask.
pub fn cover_mask(project: Project, time_us: i64, image: Option<String>, cache: PathBuf) -> Result<Value> {
    nuzky_core::cover::check_project(&project)?;
    let of = match image {
        Some(id) => MaskOf::Image(id),
        None => MaskOf::Frame(time_us),
    };
    nuzky_core::cover::check_mask(&project, &of).map_err(anyhow::Error::msg)?;
    jobs::spawn("cover-mask", move |cancel, report| {
        get(models::MASK, cancel, report)?;
        nuzky_core::cover::mask(&project, &of, (&cache, false), cancel, &mut |p, phase| {
            report(p, phase.unwrap_or_default())
        })
    })
}

/// The frames of the whole timeline that suit a cover of `format` best, best first, each with a small picture in
/// the cache.
pub fn cover_pick(project: Project, format: ThumbnailFormat, cache: PathBuf) -> Result<Value> {
    nuzky_core::cover::check_project(&project)?;
    if let Some(name) = nuzky_core::cover::missing(&project, None).first() {
        bail!("MEDIA_MISSING: {name}");
    }
    jobs::spawn("cover-pick", move |cancel, report| {
        get(models::FRAMES, cancel, report)?;
        let dir = cache.join("cover-picks");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir)?;
        let mut still = |w, h, rgba: Vec<u8>| {
            let path = dir.join(format!("{}.png", new_id()));
            write_png(&path, w, h, &rgba)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        Ok(json!(nuzky_core::cover::pick(&project, format, (&cache, false), cancel, report, &mut still)?))
    })
}

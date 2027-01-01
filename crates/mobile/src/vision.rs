//! The face and person models on the phone: getting them, and reframing clips to follow a face, a job that downloads
//! the models it lacks first, as on the desktop.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, anyhow, ensure};
use nuzky_analysis::models_dir;
use nuzky_core::jobs::Open;
use nuzky_engine::edit::new_id;
use nuzky_mcp::transcript::download_failed;
use nuzky_mcp::vision_models::download_models;
use nuzky_session::host::Host;
use nuzky_vision::models::{self, Model};
use serde_json::{Value, json};

use crate::jobs::{self, Report};
use crate::platform;
use crate::work::check_room;

/// What the engine holds at most while an object is marked and followed through a 1080p video, its frames looked at on
/// the processor: 1.7 GB for one frame and 2.3 GB for the whole way, far more than the 69 MB of the model.
const OBJECT_HOLDS: u64 = 2_300_000_000;

/// Why no object can be marked on this phone, when it lacks the memory.
pub fn require_object_memory() -> Result<()> {
    match platform::lacks_memory(OBJECT_HOLDS) {
        Some(gb) => Err(anyhow!("Cutting out an object needs a phone with {gb} GB of memory.")),
        None => Ok(()),
    }
}

/// The size of each set of models and what of it is not on the phone yet, in bytes: `frames` is what Get set up
/// offers, the others but `all` what one feature reads; `splitNeedsGb` and the object's `needsGb` are the memory
/// splitting sound and marking an object need when this phone has less.
pub fn models() -> Value {
    let dir = models_dir();
    let sizes = |set: &[Model]| {
        json!({
            "bytes": set.iter().map(|m| m.size).sum::<u64>(),
            "missing": models::missing(set, &dir).iter().map(|m| m.size).sum::<u64>(),
        })
    };
    let mut models = json!({
        "all": sizes(models::ALL), "reframe": sizes(models::REFRAME), "frames": sizes(models::FRAMES),
        "mask": sizes(models::MASK), "background": sizes(models::BACKGROUND), "person": sizes(models::PERSON), "eyes": sizes(models::EYES),
        "object": sizes(models::OBJECT), "separation": sizes(models::SEPARATION),
        "splitNeedsGb": platform::lacks_memory(nuzky_vision::separate::PHONE_MEMORY),
    });
    models["object"]["needsGb"] = json!(platform::lacks_memory(OBJECT_HOLDS));
    models
}

/// What the phone calls the face models, and the phase their download reports.
pub const FACES: (&str, &str) = ("Face models", "Downloading the face models");

/// Downloads the models of `set` the phone lacks, called `label` and reporting `phase`.
pub fn get(set: &[Model], (label, phase): (&str, &str), cancel: &AtomicBool, report: Report) -> Result<()> {
    let dir = models_dir();
    check_room(models::missing(set, &dir).iter().map(|model| (model.path(&dir), model.size)))?;
    download_models(set, false, phase, cancel, |part, phase| report(part, phase))
        .map_err(|error| download_failed(error, &label.to_lowercase()))
}

/// Downloads the models of `name` (`all`, `frames`, `background`, `person`, `eyes`, `object` or `separation`) that are missing, each checked against its pinned
/// SHA-256, continuing where a download stopped. What the open project's clips waited for them to find starts then.
pub fn download(name: &str) -> Result<Value> {
    let set = nuzky_core::vision::set(Some(name));
    let called = if name == "all" { FACES } else { nuzky_core::vision::set_label(Some(name)) };
    let id = format!("vision-models:{}", new_id());
    let work = move |cancel: &AtomicBool, report: Report| {
        get(set, called, cancel, report)?;
        Ok(models())
    };
    let cancel = jobs::JOBS.register(&id).ok_or_else(|| anyhow!(jobs::refused("vision-models")))?;
    jobs::run(cancel, id.clone(), id, "vision-models", Some(called.1), work, crate::prepare::go_on)
}

/// The open project, as a job started for it reaches it: while it is still the open one.
pub struct Opened {
    host: Arc<Host>,
    timeline: String,
}

impl Opened {
    pub fn of(host: Arc<Host>) -> Self {
        let timeline = host.session.timeline().0;
        Self { host, timeline }
    }
}

impl Open for Opened {
    fn read<T>(&self, switched: &str, read: &mut dyn FnMut(&Host) -> Result<T>) -> Result<T> {
        ensure!(crate::is_open(&self.host), "{switched}");
        read(&self.host)
    }

    fn edit<T>(&self, switched: &str, edit: &mut dyn FnMut(&Host) -> Result<T>) -> Result<T> {
        self.read(switched, edit)
    }

    fn timeline(&self) -> &str {
        &self.timeline
    }
}

/// Changes the canvas to `size` and places the clips `clip_ids`, or every one, to keep the speaker's face in it, as one
/// undo step.
pub fn reframe(host: Arc<Host>, size: (u32, u32), clip_ids: Option<Vec<String>>) -> Result<Value> {
    nuzky_vision::runtime::require()?;
    let view = host.session.state()?;
    let open = Opened::of(host);
    jobs::spawn("reframe", move |cancel, report| {
        get(models::REFRAME, FACES, cancel, report)?;
        let placed = nuzky_core::vision::reframe(&open, &view, size, clip_ids.as_deref(), cancel, &mut |p, phase| {
            report(p, phase.unwrap_or_default())
        })?;
        let step = placed.step.map(|stamp| stamp.revision);
        Ok(json!({ "followed": placed.found.followed.len(), "centred": placed.found.centred.len(), "revision": step }))
    })
}

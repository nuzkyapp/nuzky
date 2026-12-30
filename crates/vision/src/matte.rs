//! The person mattes of clips with a background (`nuzky_engine::matte`), found by two models together
//! (`crate::cutout`): the engine decodes and stores them, this runs the models.
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use anyhow::Result;
use nuzky_engine::{Project, matte, model::Asset};

use crate::cutout::Cutout;
use crate::mask::Subjects;
use crate::models;
use crate::nets::check_cancel;

/// Makes every matte the project's backgrounds show that is not made yet and follows the objects cut out of its clips
/// (`crate::object`), then measures the eyes its clips with eye
/// contact show (`crate::eyes`) the camera motion of its stabilized clips and the copies of its enhanced ones, file by file; `progress` gets 0..1.
/// Fails with `MODEL_MISSING` before a file's work when the person, object or face models are not installed.
pub fn prepare(
    project: &Project,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let mattes = matte::missing(cache_dir, project);
    let eyes = nuzky_engine::eyes::missing(cache_dir, project);
    let motion = nuzky_engine::stabilize::missing(cache_dir, project);
    let copies = nuzky_engine::enhance::missing(cache_dir, project);
    let objects = nuzky_engine::object::missing(cache_dir, project);
    let files = (mattes.len() + objects.len() + eyes.len() + motion.len() + copies.len()) as f32;
    for (i, (asset, chunks)) in mattes.iter().enumerate() {
        prepare_file(asset, chunks, cache_dir, models_dir, cancel, &mut |p| progress((i as f32 + p) / files))?;
    }
    for (i, (asset, tracks)) in objects.iter().enumerate() {
        let done = (mattes.len() + i) as f32;
        crate::object::prepare_file(asset, tracks, cache_dir, models_dir, cancel, &mut |p| {
            progress((done + p) / files)
        })?;
    }
    for (i, (asset, chunks)) in eyes.iter().enumerate() {
        let done = (mattes.len() + objects.len() + i) as f32;
        crate::eyes::prepare_file(asset, chunks, cache_dir, models_dir, cancel, &mut |p| progress((done + p) / files))?;
    }
    for (i, (asset, chunks)) in motion.iter().enumerate() {
        let done = (mattes.len() + objects.len() + eyes.len() + i) as f32;
        nuzky_engine::stabilize::prepare(cache_dir, asset, chunks, &mut |p| {
            check_cancel(cancel)?;
            progress((done + p) / files);
            Ok(())
        })?;
    }
    let _awaiting = (!copies.is_empty()).then(|| crate::enhance::Awaiting::start(&copies));
    for (i, (asset, chunks)) in copies.iter().enumerate() {
        let done = files - (copies.len() - i) as f32;
        let mut told = |p| {
            progress((done + p) / files);
            Ok(())
        };
        crate::enhance::make_file(asset, chunks, cache_dir, models_dir, cancel, &mut told)?;
    }
    Ok(())
}

/// How many pictures wait for mattes made ahead of the rest (`prepare_at`).
static GLANCES: AtomicUsize = AtomicUsize::new(0);

struct Glancing;

impl Glancing {
    fn start() -> Self {
        GLANCES.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Glancing {
    fn drop(&mut self) {
        GLANCES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The frame of a file, by its path and source time, that one picture finds the person in while others that show it too,
/// such as those of several agents, wait for it.
struct Claim((String, i64));

impl Claim {
    fn take(asset: &Asset, at_us: i64) -> Option<Self> {
        let frame = (asset.path.clone(), at_us);
        Self::taken().insert(frame.clone()).then(|| Self(frame))
    }

    fn taken() -> MutexGuard<'static, BTreeSet<(String, i64)>> {
        static TAKEN: Mutex<BTreeSet<(String, i64)>> = Mutex::new(BTreeSet::new());
        TAKEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        Self::taken().remove(&self.0);
    }
}

/// Leaves the processor to the pictures someone waits for.
pub(crate) fn give_way(cancel: &AtomicBool) -> Result<()> {
    while GLANCES.load(Ordering::SeqCst) > 0 {
        check_cancel(cancel)?;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    check_cancel(cancel)
}

/// Makes only the mattes the timeline's frames at `times` show, while the rest, made meanwhile, waits for them.
pub fn prepare_at(
    project: &Project,
    times: &[i64],
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let files = matte::missing_at(cache_dir, project, times);
    let objects = nuzky_engine::object::missing_at(cache_dir, project, times);
    for (i, (asset, tracks)) in objects.iter().enumerate() {
        crate::object::prepare_file(asset, tracks, cache_dir, models_dir, cancel, &mut |p| {
            progress((i as f32 + p) / objects.len() as f32)
        })?;
    }
    if files.is_empty() {
        return Ok(());
    }
    models::require(models::BACKGROUND, models_dir)?;
    let _first = Glancing::start();
    // A look takes about as long as the mattes of two or three frames with those before them.
    const LOOK: usize = 3;
    let all: usize = files.iter().map(|file| file.at_us.len() + file.looks.len() * (LOOK + 1)).sum();
    let mut done = 0;
    let mut step = |by: usize| {
        done += by;
        progress(done as f32 / all as f32);
    };
    let mut frames: Vec<(&Asset, i64)> = Vec::new();
    for file in &files {
        let looks = file.looks.iter().map(|&look| matte::held_at_us(&file.asset, look));
        frames.extend(file.at_us.iter().copied().chain(looks).map(|at| (&file.asset, at)));
    }
    let mut model = None;
    let mut segment = |pictures: &[Vec<u8>], size, first| {
        let model = match &mut model {
            Some(model) => model,
            None => model.insert(Cutout::load(models_dir)?),
        };
        model.alphas(pictures, size, first, cancel)
    };
    while !frames.is_empty() {
        let mut others = Vec::new();
        for (asset, at) in frames {
            check_cancel(cancel)?;
            let Some(_claim) = Claim::take(asset, at) else {
                others.push((asset, at));
                continue;
            };
            // One that another picture made meanwhile is there already.
            matte::glance(cache_dir, asset, at, &mut segment, &mut || check_cancel(cancel))?;
            step(1);
        }
        frames = others;
        if !frames.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    drop(model);
    let mut subjects = Subjects::default();
    for file in &files {
        for &look in &file.looks {
            find_held(&file.asset, look, &mut subjects, cache_dir, models_dir, cancel)?;
            step(LOOK);
        }
    }
    Ok(())
}

/// Makes the `chunks` of one file's matte, as `nuzky_engine::matte::missing` names them.
pub fn prepare_file(
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    models::require(models::BACKGROUND, models_dir)?;
    let held: Vec<i64> = chunks.iter().filter_map(|&part| matte::held_look(part)).collect();
    // What the person holds is told from them, so their outline there comes first.
    let outlines: BTreeSet<i64> = chunks
        .iter()
        .copied()
        .filter(|&c| c >= 0)
        .chain(held.iter().map(|&look| matte::held_outline(asset, look)))
        .collect();
    let share = if held.is_empty() { 1.0 } else { 0.6 };
    {
        let mut model = Cutout::load(models_dir)?;
        let mut segment = |pictures: &[Vec<u8>], size, first| model.alphas(pictures, size, first, cancel);
        matte::prepare(cache_dir, asset, &outlines, &mut segment, &mut |p| {
            give_way(cancel)?;
            progress(p * share);
            Ok(())
        })?;
    }
    let mut subjects = Subjects::default();
    for (k, &look) in held.iter().enumerate() {
        if GLANCES.load(Ordering::SeqCst) > 0 {
            // Its memory goes to the picture that is waited for.
            subjects = Subjects::default();
        }
        give_way(cancel)?;
        find_held(asset, look, &mut subjects, cache_dir, models_dir, cancel)?;
        progress(share + (1.0 - share) * (k + 1) as f32 / held.len() as f32);
    }
    Ok(())
}

/// Finds what the person holds in one look, where this computer can.
fn find_held(
    asset: &Asset,
    look: i64,
    subjects: &mut Subjects,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancel(cancel)?;
    let able = subjects.loaded()
        || models::require(models::MASK, models_dir).is_ok() && crate::runtime::room_for_the_subject_model();
    let mut subject = |rgba: &[u8], size| {
        if !able {
            return Ok(None);
        }
        match subjects.alpha(rgba, size, models_dir, cache_dir, cancel) {
            Ok(alpha) => Ok(Some(alpha)),
            Err(error) => {
                check_cancel(cancel)?;
                log::error!("Finding what the person holds failed: {error:#}");
                Ok(None)
            }
        }
    };
    matte::prepare_held(cache_dir, asset, look, &mut subject)
}

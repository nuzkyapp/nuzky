//! The person mattes of clips with a background (`nuzky_engine::matte`), made with Robust Video Matting: the engine
//! decodes and stores them, this runs the model.
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nuzky_engine::{Project, matte, model::Asset};

use crate::models;
use crate::nets::{Matting, check_cancel};

/// Makes every matte the project's backgrounds show that is not made yet, then measures the eyes its clips with eye
/// contact show (`crate::eyes`), file by file; `progress` gets 0..1. Fails with `MODEL_MISSING` before a file's work
/// when the person or face models are not installed.
pub fn prepare(
    project: &Project,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let mattes = matte::missing(cache_dir, project);
    let eyes = nuzky_engine::eyes::missing(cache_dir, project);
    let files = (mattes.len() + eyes.len()) as f32;
    for (i, (asset, chunks)) in mattes.iter().enumerate() {
        prepare_file(asset, chunks, cache_dir, models_dir, cancel, &mut |p| progress((i as f32 + p) / files))?;
    }
    for (i, (asset, chunks)) in eyes.iter().enumerate() {
        let done = (mattes.len() + i) as f32;
        crate::eyes::prepare_file(asset, chunks, cache_dir, models_dir, cancel, &mut |p| progress((done + p) / files))?;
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
        let mut model = Matting::load(models_dir)?;
        let mut segment = |rgba: &[u8], size, first| model.alpha(rgba, size, first, cancel);
        matte::prepare(cache_dir, asset, &outlines, &mut segment, &mut |p| {
            check_cancel(cancel)?;
            progress(p * share);
            Ok(())
        })?;
    }
    let able = models::require(models::MASK, models_dir).is_ok() && crate::runtime::room_for_the_subject_model();
    for (k, &look) in held.iter().enumerate() {
        check_cancel(cancel)?;
        let mut subject = |rgba: &[u8], size| {
            if !able {
                return Ok(None);
            }
            match crate::mask::subject_alpha(rgba, size, models_dir, cache_dir, cancel, &mut |_| {}) {
                Ok((alpha, _)) => Ok(Some(alpha)),
                Err(error) => {
                    check_cancel(cancel)?;
                    log::error!("Finding what the person holds failed: {error:#}");
                    Ok(None)
                }
            }
        };
        matte::prepare_held(cache_dir, asset, look, &mut subject)?;
        progress(share + (1.0 - share) * (k + 1) as f32 / held.len() as f32);
    }
    Ok(())
}

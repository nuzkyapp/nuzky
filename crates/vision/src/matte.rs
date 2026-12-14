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

/// Makes the `chunks` of one file's matte, as `nuzky_engine::matte::needed` names them.
pub fn prepare_file(
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    models::require(models::BACKGROUND, models_dir)?;
    let mut model = Matting::load(models_dir)?;
    let mut segment = |rgba: &[u8], size, first| model.alpha(rgba, size, first, cancel);
    matte::prepare(cache_dir, asset, chunks, &mut segment, &mut |p| {
        check_cancel(cancel)?;
        progress(p);
        Ok(())
    })
}

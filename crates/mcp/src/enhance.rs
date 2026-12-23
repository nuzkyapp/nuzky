//! Enhancing small or old clips (`nuzky_engine::enhance`) as agents and the app ask for it.
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use nuzky_analysis::models_dir;
use nuzky_engine::effects::source_time;
use nuzky_engine::model::{Asset, Clip, ClipContent, Project};
use nuzky_vision::enhance::{Compared, compare};

/// A clip and its file.
pub(crate) fn clip<'a>(project: &'a Project, clip_id: &str) -> Result<(&'a Clip, &'a Asset)> {
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id).context("Unknown clip")?;
    let asset = match &clip.content {
        ClipContent::Media { asset_id, .. } => project.asset(asset_id),
        _ => None,
    };
    Ok((clip, asset.context("Only video and image clips can be enhanced")?))
}

/// The picture the clip shows at `at_us` of the timeline, before and after.
pub fn look(project: &Project, cache: &Path, clip_id: &str, at_us: i64, cancel: &AtomicBool) -> Result<Compared> {
    let (clip, asset) = clip(project, clip_id)?;
    ensure!(clip.contains(at_us), "INVALID_RANGE: the clip shows from {} to {} us", clip.start_us, clip.end_us());
    compare(asset, source_time(clip, at_us), cache, &models_dir(), cancel)
}

pub(crate) fn hundredths(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

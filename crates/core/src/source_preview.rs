//! Playing a file of the project without adding it to the timeline.

use anyhow::Result;
use nuzky_engine::Project;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::model::{Asset, AssetKind};

/// A project of only `asset`, on a canvas of its own size and frame rate, or of 1280×720 for a sound.
pub fn project(asset: Asset) -> Result<Project> {
    let mut project = Project::new(&asset.name);
    let (width, height) = if asset.kind == AssetKind::Audio { (1280, 720) } else { (asset.width, asset.height) };
    project.canvas.width = width.max(2) & !1;
    project.canvas.height = height.max(2) & !1;
    if asset.fps > 0.0 {
        project.canvas.fps = asset.fps.round().clamp(1.0, 120.0) as u32;
    }
    let asset_id = asset.id.clone();
    project.apply(EditCmd::AddAssets { assets: vec![asset] })?;
    project.apply(EditCmd::AddClip { asset_id, start_us: Some(0), track_id: None })?;
    Ok(project)
}

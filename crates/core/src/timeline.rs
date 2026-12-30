//! What the timeline and the preview ask about a project without changing it: how it would look with an edit that is
//! still under the finger, which layers are where on the picture, and the versions that are kept.

use anyhow::Result;
use nuzky_engine::Project;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::text::TextRenderer;
use nuzky_session::ProjectSession;
use serde::Serialize;

/// `project` with `cmds` applied, or why they would not apply.
pub fn with_edits(project: &Project, cmds: Vec<EditCmd>) -> Result<Project> {
    let mut changed = project.clone();
    let applied = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        cmds.into_iter().try_for_each(|cmd| changed.apply(cmd).map(drop))?;
        nuzky_session::validate(&changed)
    }));
    applied.unwrap_or_else(|_| anyhow::bail!("the edits failed"))?;
    Ok(changed)
}

/// Where a visual layer sits on the canvas at a given time, for selecting and dragging
/// layers directly in the preview.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerBounds {
    clip_id: String,
    /// Top-left, top-right, bottom-right, bottom-left of the visible part in canvas pixels.
    corners: [[f32; 2]; 4],
    /// The same corners of the whole layer, before its crop.
    frame: [[f32; 2]; 4],
}

impl LayerBounds {
    /// The clip the layer shows.
    pub fn clip_id(&self) -> &str {
        &self.clip_id
    }
}

/// Layers the preview shows at `t_us`, bottom to top, with animations and keyframes applied.
pub fn layers(project: &Project, t_us: i64, text: &mut TextRenderer) -> Vec<LayerBounds> {
    nuzky_engine::render::layer_bounds(project, nuzky_preview::last_frame_at_end(project, t_us), text)
        .into_iter()
        .map(|(clip_id, corners, frame)| LayerBounds { clip_id, corners, frame })
        .collect()
}

/// A kept version of the open project, for the editor's list of versions.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectVersion {
    /// Stays with the version across restarts.
    index: u64,
    label: String,
    /// Unix time in milliseconds.
    at_ms: u64,
    /// The AI agent's run that made it; none for the user's own steps.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    run_id: Option<String>,
    /// The project is this version now; only the newest version with its contents says so.
    current: bool,
}

/// The newest `limit` versions, newest first.
pub fn versions(session: &ProjectSession, limit: usize) -> Result<Vec<ProjectVersion>> {
    let list = session.list_history(limit.clamp(1, nuzky_session::MAX_VERSIONS))?;
    let mut found = false;
    Ok(list
        .versions
        .into_iter()
        .map(|version| {
            let current = !found && version.hash == list.current_hash;
            found |= current;
            ProjectVersion {
                index: version.index,
                label: version.label,
                at_ms: version.at_ms,
                run_id: version.run_id,
                current,
            }
        })
        .collect())
}

//! Zoom on clicks: clips of a screen recording zoom in where the user clicked while recording, as one user edit
//! planned as for agents (`zoom_on_clicks`). Clips placed on the timeline get it at once; the inspector does it again.
use anyhow::Result;
use nuzky_engine::{
    model::{AssetKind, ClipContent},
    pointer::Pointer,
};
use nuzky_session::{Expect, host::Host};
use nuzky_vision::clicks;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, Snapshot};

/// A video of the project recorded with its clicks.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedClicks {
    asset_id: String,
    clicks: usize,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoomedOnClicks {
    /// None when nothing changed, so there is nothing to undo.
    snapshot: Option<Snapshot>,
    /// Zooms the clips have now, and the clicks they show; with no snapshot, the zooms they already had.
    zooms: usize,
    clicks: usize,
}

fn recorded(host: &Host) -> Result<Vec<RecordedClicks>> {
    let project = host.session.state()?.project;
    Ok(project
        .assets
        .iter()
        .filter(|a| a.kind == AssetKind::Video)
        .filter_map(|a| Pointer::of(a).map(|p| RecordedClicks { asset_id: a.id.clone(), clicks: clicks::count(a, &p) }))
        .collect())
}

/// Zooms the clips in on their clicks as one user edit. `fresh` zooms only clips without keyframes, as just placed,
/// and leaves the rest alone; otherwise each clip must be a recording with clicks and its keyframes are replaced.
fn zoom(host: &Host, clip_ids: &[String], fresh: bool) -> Result<(bool, usize, usize)> {
    let state = host.session.state()?;
    let recordings = clicks::recorded(&state.project);
    let mut commands = Vec::new();
    let (mut zooms, mut shown) = (0, 0);
    for id in clip_ids {
        let clip = state.project.tracks.iter().flat_map(|t| &t.clips).find(|c| &c.id == id);
        if fresh && !(recordings.contains(id) && clip.is_some_and(|c| c.keyframes.is_empty())) {
            continue;
        }
        let plan = match clicks::plan(&state.project, id, None, None) {
            Ok(plan) => plan,
            Err(_) if fresh => continue,
            Err(error) => return Err(error),
        };
        if plan.keyframes.is_empty() {
            continue;
        }
        zooms += plan.zooms.len();
        shown += plan.zooms.iter().map(|z| z.clicks).sum::<usize>();
        let same = clip.is_some_and(|c| {
            c.keyframes == plan.keyframes
                && matches!(&c.content, ClipContent::Media { transform, .. } if *transform == plan.transform)
        });
        if !same {
            commands.extend(plan.commands);
        }
    }
    if commands.is_empty() {
        return Ok((false, zooms, shown));
    }
    let edited = host.session.edit(commands, None, Expect::default())?;
    Ok((edited.stamp.revision != state.stamp.revision, zooms, shown))
}

#[tauri::command]
pub async fn recorded_clicks(app: AppHandle) -> CmdResult<Vec<RecordedClicks>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        recorded(&host).map_err(crate::err)
    })
    .await
    .map_err(crate::err)?
}

/// `fresh`: clips just placed on the timeline, zoomed only when they are recordings with clicks and no keyframes; any
/// other clip, or one gone meanwhile, is left alone.
#[tauri::command]
pub async fn zoom_on_clicks(
    app: AppHandle,
    clip_ids: Vec<String>,
    fresh: bool,
    expected_epoch: Option<String>,
) -> CmdResult<ZoomedOnClicks> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let (changed, zooms, clicks) = zoom(&current.host, &clip_ids, fresh).map_err(crate::err)?;
        let snapshot = if changed { Some(current.snapshot(Vec::new())?) } else { None };
        Ok(ZoomedOnClicks { snapshot, zooms, clicks })
    })
    .await
    .map_err(crate::err)?
}

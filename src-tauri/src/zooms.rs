//! Suggested zooms in the Transcript panel; what they do is `nuzky_core::zooms`, which the phone shares.

use nuzky_core::zooms::{self, ZoomSuggestions, explain};
use nuzky_mcp::zooms::WordZoom;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, Snapshot};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoomsApplied {
    snapshot: Snapshot,
    /// False when every clip in reach has keyframes, so nothing changed and there is nothing to undo.
    changed: bool,
    /// Clips with keyframes the zooms left alone.
    skipped: usize,
}

#[tauri::command]
pub async fn suggest_zooms(app: AppHandle) -> CmdResult<ZoomSuggestions> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        zooms::suggest(&host).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

#[tauri::command]
pub async fn apply_zooms(
    app: AppHandle,
    key: String,
    zooms: Vec<WordZoom>,
    expected_epoch: Option<String>,
) -> CmdResult<ZoomsApplied> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let (changed, skipped) = zooms::apply(&current.host, &key, &zooms).map_err(explain)?;
        Ok(ZoomsApplied { snapshot: current.snapshot(Vec::new())?, changed, skipped })
    })
    .await
    .map_err(crate::err)?
}

//! The Transcript panel's suggested B-roll (`nuzky_core::broll`) as commands.

use nuzky_core::broll::{self, BrollChoice, BrollSuggestions};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, Snapshot};

#[tauri::command]
pub async fn suggest_broll(app: AppHandle) -> CmdResult<BrollSuggestions> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        broll::suggest(&host).map_err(broll::explain)
    })
    .await
    .map_err(crate::err)?
}

#[tauri::command]
pub async fn add_broll(
    app: AppHandle,
    key: String,
    choices: Vec<BrollChoice>,
    expected_epoch: Option<String>,
) -> CmdResult<Snapshot> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let select = broll::add(&current.host, &key, &choices).map_err(broll::explain)?;
        current.snapshot(select)
    })
    .await
    .map_err(crate::err)?
}

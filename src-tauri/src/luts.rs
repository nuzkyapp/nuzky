//! The user's LUT library (`nuzky_core::luts`) as commands; a removed LUT goes to the system Trash.

use std::path::Path;

use nuzky_core::library::TRASH;
use nuzky_core::luts::{self, Look, LutInfo};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, err};

#[tauri::command]
pub async fn list_luts() -> CmdResult<Vec<LutInfo>> {
    let dir = luts::dir()?;
    tauri::async_runtime::spawn_blocking(move || luts::list(&dir)).await.map_err(err)?
}

/// The ids of every LUT clips can play with here, those of teams included.
#[tauri::command]
pub async fn kept_luts() -> CmdResult<Vec<String>> {
    let dir = luts::dir()?;
    tauri::async_runtime::spawn_blocking(move || luts::kept(&dir)).await.map_err(err)
}

/// A paused preview draws again, so a clip whose LUT just came or went shows as the export will.
fn redraw(app: &AppHandle) {
    app.state::<AppState>().engine.send(crate::engine::Msg::Redraw);
}

#[tauri::command]
pub async fn import_lut(app: AppHandle, path: String) -> CmdResult<LutInfo> {
    log::info!(target: "action", "import a LUT");
    let dir = luts::dir()?;
    let info =
        tauri::async_runtime::spawn_blocking(move || luts::import(&dir, Path::new(&path))).await.map_err(err)??;
    redraw(&app);
    Ok(info)
}

/// Moves the LUT's file to the Trash and takes it off the list; clips that use it draw without it.
#[tauri::command]
pub async fn remove_lut(app: AppHandle, id: String) -> CmdResult<()> {
    log::info!(target: "action", "remove a LUT");
    let dir = luts::dir()?;
    let removed = tauri::async_runtime::spawn_blocking(move || {
        luts::remove(&dir, &id, |file| {
            crate::library::to_trash(file).map_err(|e| format!("Couldn't move the LUT to the {TRASH}: {e}."))
        })
    })
    .await
    .map_err(err)?;
    redraw(&app);
    removed
}

#[tauri::command]
pub async fn color_previews(
    app: AppHandle,
    asset_id: String,
    looks: Vec<Look>,
) -> CmdResult<Option<Vec<Option<String>>>> {
    let state = app.state::<AppState>();
    let Some(asset) = state.project()?.asset(&asset_id).cloned() else { return Ok(None) };
    let cache = state.cache_dir.clone();
    tauri::async_runtime::spawn_blocking(move || luts::previews(&cache, &asset, &looks).map_err(err))
        .await
        .map_err(err)?
}

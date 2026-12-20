//! Pictures of tiles drawn by the renderer the preview and the export use (`nuzky_core::tiles`), for the panels that
//! show looks, animations and caption styles.

use tauri::{AppHandle, Manager};

pub use nuzky_core::tiles::{TileFrame, TileRequest, Tiles};

use crate::{AppState, CmdResult, err};

/// The still pictures of `requests` (`TileRequest`s), in order; `None` for one that cannot be drawn, as of a missing
/// file, or that is not a request, so one tile never takes the others down with it.
#[tauri::command]
pub async fn tile_frames(
    app: AppHandle,
    requests: Vec<serde_json::Value>,
    expected_epoch: Option<String>,
) -> CmdResult<Vec<Option<TileFrame>>> {
    let requests = requests
        .into_iter()
        .map(|r| serde_json::from_value(r).inspect_err(|e| log::warn!("Not a tile request: {e}")).ok())
        .collect();
    draw(&app, requests, false, expected_epoch.as_deref()).await
}

/// The pictures a tile plays while pointed at.
#[tauri::command]
pub async fn tile_motion(
    app: AppHandle,
    request: TileRequest,
    expected_epoch: Option<String>,
) -> CmdResult<Option<TileFrame>> {
    Ok(draw(&app, vec![Some(request)], true, expected_epoch.as_deref()).await?.pop().flatten())
}

async fn draw(
    app: &AppHandle,
    requests: Vec<Option<TileRequest>>,
    motion: bool,
    expected_epoch: Option<&str>,
) -> CmdResult<Vec<Option<TileFrame>>> {
    let state = app.state::<AppState>();
    let (project, store) = {
        let current = crate::lock_session(&state.session, expected_epoch)?;
        (current.host.session.state().map_err(err)?.project, current.host.transcripts.clone())
    };
    let answer = state.tiles.draw(project, store, state.cache_dir.clone(), requests, motion);
    tauri::async_runtime::spawn_blocking(move || {
        answer.recv().map_err(|_| "Tile pictures could not be drawn".to_owned())
    })
    .await
    .map_err(err)?
}

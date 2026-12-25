//! The open project as a timeline for another editor, from the export dialog (`nuzky_mcp::editors`).
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult};
use nuzky_mcp::editors::{self, Exported, Format};

/// What exporting the open project for `format` to `path` would write and leave out, without writing anything.
#[tauri::command]
pub async fn timeline_export_plan(app: AppHandle, format: Format, path: String) -> CmdResult<Exported> {
    tauri::async_runtime::spawn_blocking(move || {
        run(&app, None, |project, folder, speech| editors::plan(project, folder, format, Path::new(&path), speech))
    })
    .await
    .map_err(crate::err)?
}

/// Writes the open project for `format` to `path`, with its captions beside it as `.srt`. The file is replaced only
/// with `replace_timeline`, as when the save dialog asked, and the captions files only with `replace_captions`;
/// otherwise OUTPUT_EXISTS names the files there.
#[tauri::command]
pub async fn export_timeline(
    app: AppHandle,
    format: Format,
    path: String,
    replace_timeline: bool,
    replace_captions: bool,
    expected_epoch: Option<String>,
) -> CmdResult<Exported> {
    log::info!(target: "action", "export timeline");
    tauri::async_runtime::spawn_blocking(move || {
        run(&app, expected_epoch.as_deref(), |project, folder, speech| {
            let path = Path::new(&path);
            editors::export(project, folder, format, path, speech, replace_timeline, replace_captions)
        })
    })
    .await
    .map_err(crate::err)?
}

fn run(
    app: &AppHandle,
    expected_epoch: Option<&str>,
    work: impl FnOnce(&nuzky_engine::Project, &Path, Option<&str>) -> anyhow::Result<Exported>,
) -> CmdResult<Exported> {
    let state = app.state::<AppState>();
    let (host, path) = {
        let session = crate::lock_session(&state.session, expected_epoch)?;
        (session.host.clone(), session.path.clone())
    };
    let project = host.session.state().map_err(crate::err)?.project;
    let folder = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    // Unknown, as when a file moved, only leaves the language out of the captions' names.
    let speech = nuzky_mcp::transcript::heard_language(&project, &host.transcripts).unwrap_or_else(|e| {
        log::warn!("The language of the speech is unknown: {e:#}");
        None
    });
    work(&project, &folder, speech.as_deref()).map_err(|e| format!("{e:#}"))
}

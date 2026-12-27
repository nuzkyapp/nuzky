//! Settings' storage in the app: what the app's state says may be using the cache, for the groups and the clearing
//! in `nuzky_core::storage`.

use std::path::PathBuf;

use nuzky_core::storage::{self, Blocked, Busy, StorageGroupId, StorageUsage};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, err};

#[tauri::command]
pub async fn storage_usage(app: AppHandle) -> CmdResult<StorageUsage> {
    let (cache, blocked, keep) = look(&app)?;
    tauri::async_runtime::spawn_blocking(move || storage::measure_all(&cache, &blocked, &keep)).await.map_err(err)
}

/// Clears one group Nuzky makes again by itself and returns the usage after it. `STORAGE_BUSY:` says what to wait
/// for; files another program holds open, as Windows refuses to remove, stay and are still counted.
#[tauri::command]
pub async fn clear_storage(app: AppHandle, group: StorageGroupId) -> CmdResult<StorageUsage> {
    let (cache, blocked, keep) = look(&app)?;
    storage::check_free(group, &blocked)?;
    tauri::async_runtime::spawn_blocking(move || storage::clear_group(&cache, group, &blocked, &keep))
        .await
        .map_err(err)
}

/// What is needed from the app's state, taken at once: the cache, why each group cannot be cleared now, and the file
/// name prefixes of what the open project uses.
type Look = (PathBuf, Blocked, Vec<String>);

fn look(app: &AppHandle) -> CmdResult<Look> {
    let state = app.state::<AppState>();
    let host = state.session.lock().unwrap().host.clone();
    let editing = host.session.state().is_ok_and(|s| s.open_run.is_some())
        || app.state::<crate::agent_panel::AgentPanel>().working();
    let jobs = state.running_kinds();
    let blocked = storage::blocked(&Busy {
        editing,
        jobs: &jobs,
        downloading_sound: !state.sounds.idle(),
        youtube_open: !state.youtube.idle(),
    });
    let cache = state.cache_dir.clone();
    let keep = state.project().map(|project| storage::kept(&cache, &project.assets)).unwrap_or_default();
    Ok((cache, blocked, keep))
}

/// Removes what was prepared from media of deleted projects and preview copies unused for long, beside the start of the
/// app.
pub(crate) fn sweep(app: AppHandle) {
    std::thread::spawn(move || {
        match storage::sweep(&app.state::<AppState>().cache_dir, nuzky_core::library::known_projects) {
            Ok(0) => {}
            Ok(bytes) => log::info!("freed {bytes} bytes of prepared media no project uses"),
            Err(error) => log::warn!("Prepared media no project uses stays: {error:#}"),
        }
        trim_copies(&app);
    });
}

/// Removes the preview copies unused for the longest (`nuzky_core::storage::trim_copies`), never the open project's.
pub(crate) fn trim_copies(app: &AppHandle) {
    let state = app.state::<AppState>();
    let keep = || Some(storage::kept(&state.cache_dir, &state.project().ok()?.assets));
    storage::trim_copies(&state.cache_dir, keep);
}

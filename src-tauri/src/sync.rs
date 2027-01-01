//! The commands behind syncing with the Nuzky account (`nuzky_core::sync`), and the events it sends the window.

use nuzky_account::{Account, Revision};
use nuzky_core::sync::{self as core, RevisionView, SyncStatus, Window};
use tauri::{AppHandle, Emitter};

use crate::{CmdResult, err};

pub use nuzky_core::sync::nudge;

/// The window came to the front, where the user may have come from another device.
pub fn came_to_front() {
    core::came_to_front();
    nuzky_core::team_sync::came_to_front();
}

struct Events(AppHandle);

impl Window for Events {
    fn status_changed(&self, status: &SyncStatus) {
        self.0.emit("sync-changed", status).ok();
    }

    fn captions_changed(&self) {
        self.0.emit("caption-styles-changed", ()).ok();
    }
}

/// Syncs on its own thread from now on, first at once.
pub fn start(app: AppHandle, account: impl Fn() -> Account + Send + 'static) {
    core::start(Events(app), account);
}

#[tauri::command]
pub fn sync_status() -> SyncStatus {
    core::status()
}

#[tauri::command]
pub fn sync_now() {
    nudge();
}

/// The revisions of Your style (`style`) or My caption styles (`caption-styles`) the account keeps.
#[tauri::command]
pub async fn sync_history(kind: String) -> CmdResult<Vec<Revision>> {
    tauri::async_runtime::spawn_blocking(move || core::history(&kind)).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub async fn sync_revision(kind: String, revision: u64) -> CmdResult<RevisionView> {
    tauri::async_runtime::spawn_blocking(move || core::revision(&kind, revision)).await.map_err(err)?.map_err(err)
}

/// Makes a revision the style or My caption styles again, as a change of this computer's, which then
/// syncs to the others.
#[tauri::command]
/// Answers the restore's number, which its Undo names.
pub async fn sync_restore(app: AppHandle, kind: String, revision: u64, seen: String) -> CmdResult<u64> {
    tauri::async_runtime::spawn_blocking(move || {
        core::restore(&kind, revision, &seen, || Events(app).captions_changed())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Puts back what restore `number` replaced on this computer, also what had not synced yet, while
/// it is the last restore.
#[tauri::command]
pub async fn sync_undo_restore(app: AppHandle, number: u64) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || core::undo_restore(number, || Events(app).captions_changed()))
        .await
        .map_err(err)?
        .map_err(err)
}

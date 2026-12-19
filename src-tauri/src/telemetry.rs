//! The commands behind Help improve Nuzky (`nuzky_core::telemetry`), and what the desktop tells it of itself.

use nuzky_core::telemetry as core;
use tauri::AppHandle;

use crate::{CmdResult, diagnostics, err, updates};

pub use nuzky_core::telemetry::{AiTurn, TelemetryStatus, booted, forget_names, quit, status};

/// Before anything logs, so a panic at start counts.
pub fn init() {
    core::init(format!("{} ({})", env!("CARGO_PKG_VERSION"), env!("NUZKY_COMMIT")));
}

/// Starts sending once the app knows its version.
pub fn start(app: &AppHandle) {
    core::start(format!("{} ({})", app.package_info().version, env!("NUZKY_COMMIT")), diagnostics::computer);
}

/// A job that ended. A failed one adds the project's file formats.
pub(crate) fn job(app: &AppHandle, kind: &'static str, status: &'static str, seconds: f64, error: Option<String>) {
    let app = app.clone();
    core::job(kind, status, seconds, error, move || diagnostics::file_lines(&app));
}

#[tauri::command]
pub fn telemetry_status() -> TelemetryStatus {
    status()
}

/// The answer to the question, or a switch in Settings › Privacy. What waits of one turned off is dropped.
#[tauri::command]
pub fn set_telemetry(problems: bool, conversations: bool) -> CmdResult<TelemetryStatus> {
    core::set(problems, conversations).map_err(err)
}

/// Don't share: the question does not come back by itself.
#[tauri::command]
pub fn telemetry_not_now() -> CmdResult<()> {
    core::not_now().map_err(err)
}

/// Deletes everything this install sent from the server, then goes on as a new install with both off.
#[tauri::command]
pub async fn delete_telemetry() -> CmdResult<TelemetryStatus> {
    tauri::async_runtime::spawn_blocking(core::delete).await.map_err(err)?.map_err(err)
}

/// Shows the newest batches sent, as they went, in the file manager.
#[tauri::command]
pub fn show_telemetry(app: AppHandle) -> CmdResult<()> {
    let sent = core::sent_dir().map_err(err)?;
    std::fs::create_dir_all(&sent).map_err(err)?;
    updates::open(&app, &sent.to_string_lossy())
}

/// The bug report, sent at once to Nuzky's author whether or not Problems and usage is on: the person asked.
#[tauri::command]
pub async fn send_report(app: AppHandle, description: String) -> CmdResult<()> {
    let report = diagnostics::diagnostics(app).await?;
    tauri::async_runtime::spawn_blocking(move || core::send_report(&report, &description))
        .await
        .map_err(err)?
        .map_err(err)
}

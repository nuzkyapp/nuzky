//! Dubbing the open project into another language on the user's ElevenLabs account (`nuzky_core::dub`).
use nuzky_mcp::dub::{DubPlan, Request};
use tauri::{AppHandle, Manager, State};

use crate::jobs::{Opened, start_job};
use crate::{AppState, CmdResult, err, lock_session};

/// What dubbing the open timeline takes, for the dialog that asks first.
#[tauri::command]
pub fn dub_plan(state: State<'_, AppState>, expected_epoch: Option<String>) -> CmdResult<DubPlan> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    let project = current.host.session.state().map_err(err)?.project;
    nuzky_mcp::dub::plan(&project, &current.host.transcripts).map_err(err)
}

/// Dubs the open timeline as the job `dub`, whose output names the timeline it added.
#[tauri::command]
pub fn start_dub(app: AppHandle, request: Request, expected_epoch: Option<String>) -> CmdResult<String> {
    let state = app.state::<AppState>();
    let open = Opened::of(&app, &lock_session(&state.session, expected_epoch.as_deref())?.host);
    let cache = state.cache_dir.clone();
    let label = format!("Dubbing into {}", nuzky_mcp::dub::language_name(&request.to).map_err(err)?);
    let busy = ("A video is already being dubbed", "Starting to dub");
    start_job(&app, "dub", label, busy, move |cancel, report| {
        let added = nuzky_core::dub::add(&open, &request, &cache, cancel, report)?;
        Ok(Some(
            serde_json::json!({ "revision": added.step.revision, "sessionEpoch": added.step.session_epoch,
                "timelineId": added.timeline_id, "name": added.name, "voiceReplaced": added.voice_replaced })
            .to_string(),
        ))
    })
}

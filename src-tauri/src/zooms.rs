//! Suggested zooms in the Transcript panel; what they do is `nuzky_core::zooms`, which the phone shares.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{anyhow, ensure};
use nuzky_core::zooms::{self, explain};
use nuzky_engine::edit::new_id;
use nuzky_mcp::zooms::WordZoom;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::jobs::{Reporter, catching, check_cancelled, register, unregister};
use crate::{AppState, CmdResult, Snapshot};

const FINDING: &str = "Finding moments";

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
pub fn start_zoom_suggestions(app: AppHandle, expected_epoch: Option<String>) -> CmdResult<String> {
    let state = app.state::<AppState>();
    let (host, project, epoch, transcripts, cache) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let view = current.host.session.state().map_err(crate::err)?;
        (
            Arc::downgrade(&current.host),
            view.project,
            view.stamp.session_epoch,
            current.host.transcripts.clone(),
            current.host.cache_dir.clone(),
        )
    };
    let id = format!("zooms:{}", new_id());
    let cancel = register(&app, &id).ok_or("Moments to zoom on are already being found")?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("zooms".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "zooms", "Finding moments to zoom on".into());
        let result = catching(|| {
            rep.progress(0.0, Some(FINDING));
            let stop = || cancel.load(Ordering::Relaxed);
            let found = zooms::suggest_cancellable(&project, &transcripts, &cache, epoch, stop, |p| {
                rep.progress(p, Some(FINDING))
            })
            .map_err(|error| anyhow!(explain(error)))?;
            check_cancelled(&cancel)?;
            let state = worker.state::<AppState>();
            let current = state.session.lock().unwrap();
            ensure!(
                host.ptr_eq(&Arc::downgrade(&current.host)),
                "Another project was opened, so the moments found are not shown."
            );
            Ok(Some(serde_json::to_string(&found)?))
        });
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Starting to find moments: {error}"));
    }
    Ok(id)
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

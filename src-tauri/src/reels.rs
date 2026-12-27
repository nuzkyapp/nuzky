//! Finding reels in a long video without an AI, and making the ones the user picked, the same way agents do with
//! make_reels.

use nuzky_engine::{edit::new_id, model::ReelCandidate};
use nuzky_mcp::reels::{Finish, Framing};
use std::sync::{Arc, atomic::Ordering};
use tauri::{AppHandle, Emitter, Manager};

use crate::jobs::{Opened, Reporter, check_cancelled, crashed, register, start_job, unregister};
use crate::{AppState, CmdResult};

#[tauri::command]
pub async fn reel_bounds(app: AppHandle, id: String, from: usize, to: usize) -> CmdResult<ReelCandidate> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        nuzky_core::reels::bounds(&host, &id, from, to).map_err(crate::err)
    })
    .await
    .map_err(crate::err)?
}

/// Puts the reels found in the words and sound of the open project in the place of those not made yet; the job's output
/// says how many.
#[tauri::command]
pub fn start_find_reels(app: AppHandle, expected_epoch: Option<String>) -> CmdResult<String> {
    let state = app.state::<AppState>();
    let (open, view, transcripts, cache) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let host = &current.host;
        let view = host.session.state().map_err(crate::err)?;
        (Opened::of(&app, host), view, host.transcripts.clone(), host.cache_dir.clone())
    };
    let busy = ("Reels are already being found", "Starting to find reels");
    start_job(&app, "reels-find", "Finding reels".into(), busy, move |cancel, report| {
        let stop = || cancel.load(Ordering::Relaxed);
        let found = nuzky_core::reels::find(&open, &view, (&transcripts, &cache), &stop, report)?;
        Ok(Some(found.to_string()))
    })
}

#[tauri::command]
pub fn start_make_reels(
    app: AppHandle,
    ids: Vec<String>,
    canvas: Option<Framing>,
    finish: Option<Finish>,
    expected_epoch: Option<String>,
) -> CmdResult<String> {
    let state = app.state::<AppState>();
    let (host, view) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        (Arc::downgrade(&current.host), current.host.session.state().map_err(crate::err)?)
    };
    let id = format!("reels:{}", new_id());
    let cancel = register(&app, &id).ok_or("Reels are already being made")?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("reels".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "reels", "Making reels".into());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            const SWITCHED: &str = "Another project was opened, so the reels were not applied.";
            let source = host.upgrade().ok_or_else(|| anyhow::anyhow!(SWITCHED))?;
            let made = nuzky_core::reels::make(
                &source,
                &view,
                &ids,
                (canvas.unwrap_or_default(), finish.unwrap_or_default()),
                &mut |i| {
                    check_cancelled(&cancel)?;
                    rep.progress(i as f32 / ids.len() as f32, Some(&format!("Making reel {} of {}", i + 1, ids.len())));
                    Ok(())
                },
                &|| cancel.load(Ordering::Relaxed),
                |edits, expect| {
                    check_cancelled(&cancel)?;
                    let state = worker.state::<AppState>();
                    let current = state.session.lock().unwrap();
                    anyhow::ensure!(host.ptr_eq(&Arc::downgrade(&current.host)), SWITCHED);
                    current.host.session.edit(edits, None, expect)?;
                    if let Ok(snap) = current.snapshot(Vec::new()) {
                        worker.emit("project-changed", snap).ok();
                    }
                    Ok(())
                },
            )?;
            // The reels are made either way; the user hears when the home screen will not list them.
            let listed = worker.state::<AppState>().library.remember_reels(&source.session.path(), &made);
            let unlisted = listed.err().map(|error| format!("{error:#}"));
            Ok(Some(serde_json::json!({ "reels": made, "unlisted": unlisted }).to_string()))
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Starting reels: {error}"));
    }
    Ok(id)
}

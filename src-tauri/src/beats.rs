//! Beat cuts in the music clip's inspector (`nuzky_core::beats`) as commands: the song's beat found as a job, the
//! rhythms planned and the cut made.

use std::sync::atomic::Ordering;

use nuzky_core::beats::{self, BeatPlans, Rhythm};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::jobs::{Reporter, check_cancelled, crashed, register, unregister};
use crate::{AppState, CmdResult, Snapshot};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BeatCutDone {
    snapshot: Snapshot,
    clips: usize,
    repeated: usize,
    captions_removed: usize,
}

/// Finds the beat of the song under `clip_id` as a `beats:<asset>` job: prepares its sound if needed, then listens.
/// Returns the job, or null when the beat is already known.
#[tauri::command]
pub fn find_beats(app: AppHandle, clip_id: String, expected_epoch: Option<String>) -> CmdResult<Option<String>> {
    let state = app.state::<AppState>();
    let project = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        current.host.session.state().map_err(crate::err)?.project
    };
    let asset = beats::song(&project, &clip_id).map_err(beats::explain)?;
    let cache = state.cache_dir.clone();
    if state.beat_cuts.beats(&cache, &asset).is_some() {
        return Ok(None);
    }
    let id = format!("beats:{}", asset.id);
    // Already listening to this song: the same job.
    let Some(cancel) = register(&app, &id) else { return Ok(Some(id)) };
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("beats".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "beats", format!("Finding the beat in {}", asset.name));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let found = beats::find(
                &cache,
                &asset,
                |p| {
                    rep.progress(p, None);
                    check_cancelled(&cancel)
                },
                || cancel.load(Ordering::Relaxed),
            )?;
            check_cancelled(&cancel)?;
            worker.state::<AppState>().beat_cuts.remember(&cache, &asset, found);
            Ok(None)
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Finding the beat: {error}"));
    }
    Ok(Some(id))
}

/// What each rhythm would cut; null while the song's beat is not known yet.
#[tauri::command]
pub async fn beat_plans(
    app: AppHandle,
    clip_id: String,
    expected_epoch: Option<String>,
) -> CmdResult<Option<BeatPlans>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = crate::lock_session(&state.session, expected_epoch.as_deref())?.host.clone();
        beats::plans(&state.beat_cuts, &host, &clip_id).map_err(beats::explain)
    })
    .await
    .map_err(crate::err)?
}

#[tauri::command]
pub async fn cut_to_beat(
    app: AppHandle,
    clip_id: String,
    rhythm: Rhythm,
    keep_video_sound: bool,
    expected_epoch: Option<String>,
) -> CmdResult<BeatCutDone> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let cut =
            beats::cut(&state.beat_cuts, &current.host, &clip_id, rhythm, keep_video_sound).map_err(beats::explain)?;
        Ok(BeatCutDone {
            snapshot: current.snapshot(vec![clip_id])?,
            clips: cut.clips,
            repeated: cut.repeated,
            captions_removed: cut.captions_removed,
        })
    })
    .await
    .map_err(crate::err)?
}

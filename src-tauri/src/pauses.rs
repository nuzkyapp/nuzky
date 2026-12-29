//! The next cuts drawn on the timeline (`nuzky_core::pauses`) as commands: the pauses found as a job, and what the
//! timeline draws now.

use std::sync::Arc;

use nuzky_core::pauses::{CaptionGhost, PausesView, caption_ghosts, caption_place, with_caption_ghosts};
use nuzky_core::tiles::TileLook;
use nuzky_core::timeline::{LayerBounds, layers};
use nuzky_core::transcript::explain;
use nuzky_mcp::transcript::cut_level;
use nuzky_preview::Msg;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::jobs::{Reporter, crashed, register, unregister};
use crate::{AppState, CmdResult};

const JOB: &str = "pauses";

/// Listens to the files of the main track not heard yet, as a `pauses` job. `pauses-changed` with the project's epoch
/// says each time that more ghosts are known, the first ones before the job is done. Returns the job, or null when
/// every file is heard already.
#[tauri::command]
pub fn find_pauses(app: AppHandle, expected_epoch: Option<String>) -> CmdResult<Option<String>> {
    let state = app.state::<AppState>();
    let (project, epoch) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let view = current.host.session.state().map_err(crate::err)?;
        (view.project, view.stamp.session_epoch)
    };
    let cache = state.cache_dir.clone();
    let files = state.pauses.unheard(&project, &cache);
    if files.is_empty() {
        return Ok(None);
    }
    let id = format!("{JOB}:{epoch}");
    let Some(cancel) = register(&app, &id) else { return Ok(Some(id)) };
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name(JOB.into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, JOB, "Listening for silence".into());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let state = worker.state::<AppState>();
            for (n, asset) in files.iter().enumerate() {
                state.pauses.listen(&cache, asset, &cancel, |part| {
                    rep.progress((n as f32 + part) / files.len() as f32, None);
                    worker.emit("pauses-changed", &epoch).ok();
                })?;
            }
            Ok(None)
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(std::sync::atomic::Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Listening for silence: {error}"));
    }
    Ok(Some(id))
}

/// The pauses with the revision of the project they lie on, so the timeline never draws them on another one.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawnPauses {
    #[serde(flatten)]
    view: PausesView,
    revision: u64,
}

/// The pauses to draw at step `level` of the cut slider, as far as the files are heard.
#[tauri::command]
pub async fn pauses_view(app: AppHandle, level: u8, expected_epoch: Option<String>) -> CmdResult<DrawnPauses> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = crate::lock_session(&state.session, expected_epoch.as_deref())?.host.clone();
        let now = host.session.state().map_err(explain)?;
        let view = state.pauses.view(&now.project, &state.cache_dir, cut_level(level).map_err(explain)?);
        Ok(DrawnPauses { view, revision: now.stamp.revision })
    })
    .await
    .map_err(crate::err)?
}

/// The captions the transcribed words would get.
#[tauri::command]
pub async fn caption_ghosts_view(app: AppHandle, expected_epoch: Option<String>) -> CmdResult<Vec<CaptionGhost>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = crate::lock_session(&app.state::<AppState>().session, expected_epoch.as_deref())?.host.clone();
        caption_ghosts(&host).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// Finds the height the captions go at, which looks at the video, before they are drawn. Kept for the session: a cut
/// leaves the same picture under them.
#[tauri::command]
pub async fn place_captions(app: AppHandle, expected_epoch: Option<String>) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || caption_height(&app.state::<AppState>(), expected_epoch).map(drop))
        .await
        .map_err(crate::err)?
}

fn caption_height(state: &AppState, epoch: Option<String>) -> CmdResult<Option<f32>> {
    let mut known = state.caption_height.lock().unwrap();
    if let Some((of, y)) = known.as_ref()
        && *of == epoch
    {
        return Ok(*y);
    }
    let host = crate::lock_session(&state.session, epoch.as_deref())?.host.clone();
    let y = caption_place(&host).map_err(explain)?;
    *known = Some((epoch, y));
    Ok(y)
}

/// Draws the open project in the preview with the captions its words would get in `look` without an edit, until
/// `preview_edits` shows it as it is; `id` is that command's. They are see-through, or `solid` while they are being made.
/// With `stand_in` nothing is transcribed yet, and it is said at `at_us`.
#[tauri::command]
pub async fn preview_captions(
    app: AppHandle,
    id: u64,
    look: TileLook,
    stand_in: Option<String>,
    at_us: i64,
    solid: bool,
    expected_epoch: Option<String>,
) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let y = if stand_in.is_some() { None } else { caption_height(&state, expected_epoch.clone())? };
        let host = crate::lock_session(&state.session, expected_epoch.as_deref())?.host.clone();
        let said = (stand_in.as_deref().unwrap_or_default(), at_us);
        let shown = with_caption_ghosts(&host, &look, y, said, solid).map_err(explain)?;
        let _current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let mut last = state.edit_preview.lock().unwrap();
        if id <= *last {
            return Ok(());
        }
        *last = id;
        let shown = Arc::new(shown);
        *state.caption_preview.lock().unwrap() = Some((expected_epoch, shown.clone()));
        state.engine.send(Msg::Project(shown));
        Ok(())
    })
    .await
    .map_err(crate::err)?
}

/// Where the caption `preview_captions` drew last shows at `t_us`; none between captions.
#[tauri::command]
pub async fn preview_caption_bounds(
    app: AppHandle,
    t_us: i64,
    expected_epoch: Option<String>,
) -> CmdResult<Option<LayerBounds>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let Some((epoch, project)) = state.caption_preview.lock().unwrap().clone() else { return Ok(None) };
        if epoch != expected_epoch {
            return Ok(None);
        }
        let captions: Vec<&str> = project
            .tracks
            .iter()
            .filter(|t| t.is_speech_captions())
            .flat_map(|t| &t.clips)
            .map(|c| c.id.as_str())
            .collect();
        let mut text = state.bounds_text.lock().unwrap();
        let text = text.get_or_insert_with(nuzky_engine::text::TextRenderer::new);
        Ok(layers(&project, t_us, text).into_iter().find(|layer| captions.contains(&layer.clip_id())))
    })
    .await
    .map_err(crate::err)?
}

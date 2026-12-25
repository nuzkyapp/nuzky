//! Covers and YouTube thumbnails in the app: the cover the editor shows and the jobs that pick its frame, mask the
//! person and export it (`nuzky_core::cover`). Each job reports through `job` events like the others.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use nuzky_core::cover::{CoverExport, MaskOf};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{Project, Thumbnail, ThumbnailFormat};
use nuzky_engine::thumbnail::{ImageKind, RenderedThumbnail};
use nuzky_vision::models;
use tauri::{AppHandle, Manager};

use crate::jobs::{Reporter, crashed, register, unregister};
use crate::{AppState, CmdResult, err};

pub use nuzky_core::cover::Covers;

/// The cover of `format` `width` pixels wide, as the export draws it: a little-endian u32 with the
/// length of the `CoverView` JSON, the JSON, then straight RGBA. `draft` draws a cover that is not in
/// the project, such as the one the editor offers before there is any. `refresh_mask` looks for the
/// mask in the cache again, once a job made it.
#[tauri::command]
pub async fn cover_view(
    app: AppHandle,
    format: ThumbnailFormat,
    width: u32,
    refresh_mask: bool,
    draft: Option<Thumbnail>,
) -> CmdResult<tauri::ipc::Response> {
    let mut project = app.state::<AppState>().project()?;
    if let Some(draft) = draft {
        project = nuzky_core::cover::with_draft(project, format, draft).map_err(err)?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut covers = state.covers.lock().unwrap();
        let (view, rgba) = covers.view(&project, format, width, refresh_mask, &state.cache_dir).map_err(err)?;
        let info = serde_json::to_vec(&view).map_err(err)?;
        let mut bytes = Vec::with_capacity(4 + info.len() + rgba.len());
        bytes.extend((info.len() as u32).to_le_bytes());
        bytes.extend(info);
        bytes.extend(rgba);
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(err)?
}

/// Frees the cover renderer when the cover editor closes. Off the UI thread: a cover still rendering holds the
/// renderer, and dropping it joins its decoders.
#[tauri::command]
pub async fn cover_close(app: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        let covers = std::mem::take(&mut *app.state::<AppState>().covers.lock().unwrap());
        drop(covers);
    })
    .await
    .ok();
}

/// The project as it is now, for a job; every file of its pictures must be there.
fn job_project(app: &AppHandle, expected_epoch: Option<&str>) -> CmdResult<Project> {
    let state = app.state::<AppState>();
    let project = crate::lock_session(&state.session, expected_epoch)?.host.session.state().map_err(err)?.project;
    nuzky_core::cover::check_project(&project).map_err(err)?;
    Ok(project)
}

/// Spawns a cover job: `run` gets the cancel flag and the reporter and returns the job's output.
fn spawn(
    app: &AppHandle,
    kind: &str,
    label: String,
    busy: &str,
    run: impl FnOnce(&AtomicBool, &mut Reporter) -> anyhow::Result<Option<String>> + Send + 'static,
) -> CmdResult<String> {
    let id = format!("{kind}:{}", new_id());
    let cancel = register(app, &id).ok_or_else(|| busy.to_owned())?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name(kind.into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "cover", label);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&cancel, &mut rep)))
            .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(app, &id);
        return Err(format!("Starting the cover job: {error}"));
    }
    Ok(id)
}

fn download(set: &[nuzky_vision::models::Model], cancel: &AtomicBool, rep: &mut Reporter) -> anyhow::Result<()> {
    nuzky_mcp::vision_models::download_models(set, false, "Downloading cover models", cancel, |value, phase| {
        rep.progress(value, Some(phase))
    })
}

/// Pick for me: downloads the models on first use, picks the best frames of the whole timeline for
/// `format` and masks the person in the best one, so text can go behind them at once.
#[tauri::command]
pub fn start_cover_pick(app: AppHandle, format: ThumbnailFormat, expected_epoch: Option<String>) -> CmdResult<String> {
    let project = job_project(&app, expected_epoch.as_deref())?;
    if let Some(name) = nuzky_core::cover::missing(&project, None).first() {
        return Err(format!("MEDIA_MISSING: {name}"));
    }
    let cache = app.state::<AppState>().cache_dir.clone();
    spawn(
        &app,
        "cover-pick",
        "Picking a cover frame".into(),
        "A cover frame is already being picked",
        move |cancel, rep| {
            download(models::ALL, cancel, rep)?;
            let report = &mut |p, phase: Option<&str>| rep.progress(p, phase);
            let pick = nuzky_core::cover::pick(&project, format, (&cache, true), cancel, report, &mut jpeg_url)?;
            if let Some(best) = pick.candidates.first() {
                nuzky_core::cover::mask(&project, &MaskOf::Frame(best.time_us), (&cache, false), cancel, report)?;
            }
            Ok(Some(serde_json::to_string(&pick)?))
        },
    )
}

fn jpeg_url(width: u32, height: u32, rgba: Vec<u8>) -> anyhow::Result<String> {
    let rendered = RenderedThumbnail {
        width,
        height,
        rgba,
        hidden: Vec::new(),
        bounds: Vec::new(),
        frame_bounds: [[[0.0; 2]; 4]; 2],
        overlay_bounds: Vec::new(),
    };
    let bytes = nuzky_engine::thumbnail::encode(&rendered, ImageKind::Jpeg)?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Masks the person in the timeline frame at `time_us`, or in the project image `image` a cover is made
/// from, downloading the mask model on first use.
#[tauri::command]
pub fn start_cover_mask(
    app: AppHandle,
    time_us: i64,
    image: Option<String>,
    expected_epoch: Option<String>,
) -> CmdResult<String> {
    let project = job_project(&app, expected_epoch.as_deref())?;
    let of = match image {
        Some(id) => MaskOf::Image(id),
        None => MaskOf::Frame(time_us),
    };
    nuzky_core::cover::check_mask(&project, &of)?;
    let cache = app.state::<AppState>().cache_dir.clone();
    spawn(&app, "cover-mask", "Finding the person".into(), "The person is already being found", move |cancel, rep| {
        download(models::MASK, cancel, rep)?;
        let mask =
            nuzky_core::cover::mask(&project, &of, (&cache, true), cancel, &mut |p, phase| rep.progress(p, phase))?;
        Ok(Some(mask.to_string()))
    })
}

/// Writes the cover of `format` at its full size to `path` (`.png`, `.jpg` or `.jpeg`). Without
/// `replace_existing` an existing file is kept and this fails with DESTINATION_EXISTS.
#[tauri::command]
pub fn start_cover_export(
    app: AppHandle,
    format: ThumbnailFormat,
    path: String,
    replace_existing: bool,
    expected_epoch: Option<String>,
) -> CmdResult<String> {
    let out = PathBuf::from(path);
    let kind = ImageKind::of(&out).ok_or("Save the cover as a .png or .jpg file.")?;
    crate::jobs::check_destination(&out, replace_existing)?;
    let project = crate::lock_session(&app.state::<AppState>().session, expected_epoch.as_deref())?
        .host
        .session
        .state()
        .map_err(err)?
        .project;
    let export = CoverExport::checked(project, format, out, kind, replace_existing)?;
    let cache = app.state::<AppState>().cache_dir.clone();
    let name = export.out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    spawn(&app, "cover-export", format!("Exporting {name}"), "A cover is already being exported", move |cancel, rep| {
        let written = export.run(&cache, cancel, &mut |p, phase| rep.progress(p, phase))?;
        rep.note(written.note);
        Ok(Some(export.out.to_string_lossy().into_owned()))
    })
}

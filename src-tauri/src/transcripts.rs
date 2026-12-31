//! The Transcript panel's commands; what they do is `nuzky_core::transcript`, which the phone shares.

use std::path::PathBuf;

use nuzky_core::transcript::{self, PauseSpeed, Target, TranscriptView, explain};
use nuzky_engine::chapters::ChapterList;
use nuzky_mcp::cut_level::CutLevel;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, Snapshot};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptCut {
    snapshot: Snapshot,
    /// Where the first cut starts, which is now where what followed it plays.
    start_us: i64,
    removed_us: i64,
}

#[tauri::command]
pub async fn transcript_view(app: AppHandle, level: u8, speed: PauseSpeed) -> CmdResult<TranscriptView> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        transcript::view(&host, level, speed).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// The transcript as text, for the clipboard.
#[tauri::command]
pub async fn transcript_text(app: AppHandle, timed: bool, expected_epoch: Option<String>) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = crate::lock_session(&app.state::<AppState>().session, expected_epoch.as_deref())?.host.clone();
        let project = host.session.state().map_err(explain)?.project;
        transcript::text(&project, &host.transcripts, timed).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// Saves the transcript as a text file at `path`.
#[tauri::command]
pub async fn save_transcript(
    app: AppHandle,
    path: String,
    timed: bool,
    replace_existing: bool,
    expected_epoch: Option<String>,
) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = crate::lock_session(&app.state::<AppState>().session, expected_epoch.as_deref())?.host.clone();
        transcript::save(&host, PathBuf::from(path), timed, replace_existing).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// The project's chapters where the video plays them now, and the list YouTube takes from them.
#[tauri::command]
pub async fn chapter_list(app: AppHandle) -> CmdResult<ChapterList> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        transcript::chapters(&host).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// The language most heard files of the timeline were recognised in, to name the captions of the speech; `None`
/// before anything is recognised.
#[tauri::command]
pub async fn speech_language(app: AppHandle) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        let project = host.session.state().map_err(explain)?.project;
        nuzky_mcp::transcript::heard_language(&project, &host.transcripts).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

#[tauri::command]
pub async fn cut_words(
    app: AppHandle,
    key: String,
    delete: Vec<[usize; 2]>,
    hesitations: Vec<usize>,
    level: u8,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    apply_cut(app, key, Target::Words { delete, hesitations }, level, None, expected_epoch).await
}

/// Cuts pauses, or with `speed` plays them that many times faster; `sped` cuts pauses already sped up.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn remove_pauses(
    app: AppHandle,
    key: String,
    level: u8,
    only: Option<Vec<usize>>,
    hesitations: Vec<usize>,
    sped: Vec<usize>,
    speed: PauseSpeed,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    apply_cut(app, key, Target::Pauses { only, hesitations, sped }, level, speed, expected_epoch).await
}

#[tauri::command]
pub async fn remove_retakes(
    app: AppHandle,
    key: String,
    level: u8,
    speed: PauseSpeed,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    apply_cut(app, key, Target::Retakes, level, speed, expected_epoch).await
}

/// The slider's step in use in the open project and where it comes from.
#[tauri::command]
pub fn cut_level(state: tauri::State<AppState>) -> CmdResult<CutLevel> {
    let (project, path) = open_project(&state, None)?;
    nuzky_mcp::cut_level::of(&project, &path).map_err(crate::err)
}

/// Keeps the step the creator moved the slider to: for every personal project, or in one of a team for it alone.
#[tauri::command]
pub fn set_cut_level(state: tauri::State<AppState>, level: u8, expected_epoch: Option<String>) -> CmdResult<CutLevel> {
    let (project, path) = open_project(&state, expected_epoch.as_deref())?;
    nuzky_mcp::cut_level::set(&project, &path, level).map_err(crate::err)
}

fn open_project(state: &AppState, epoch: Option<&str>) -> CmdResult<(nuzky_engine::Project, std::path::PathBuf)> {
    let current = crate::lock_session(&state.session, epoch)?;
    Ok((current.host.session.state().map_err(crate::err)?.project, current.path.clone()))
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeChosen {
    snapshot: Snapshot,
    /// Where the chosen take starts now.
    start_us: i64,
    /// How long what came back and what went are.
    restored_us: i64,
    removed_us: i64,
}

#[tauri::command]
pub async fn choose_take(
    app: AppHandle,
    key: String,
    group: usize,
    take: usize,
    level: u8,
    speed: PauseSpeed,
    expected_epoch: Option<String>,
) -> CmdResult<TakeChosen> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let tightness = nuzky_mcp::transcript::cut_level(level).map_err(explain)?;
        let (select, start_us, restored_us, removed_us) =
            transcript::choose(&current.host, &key, group, take, tightness, speed).map_err(explain)?;
        Ok(TakeChosen { snapshot: current.snapshot(select)?, start_us, restored_us, removed_us })
    })
    .await
    .map_err(crate::err)?
}

#[derive(Deserialize)]
pub struct WordFix {
    i: usize,
    text: String,
    /// The word as the view showed it, so a view that went stale cannot correct another word.
    expected: String,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordsCorrected {
    snapshot: Snapshot,
    /// Caption clips that now show the corrected words.
    captions: usize,
}

#[tauri::command]
pub async fn correct_words(
    app: AppHandle,
    key: String,
    corrections: Vec<WordFix>,
    expected_epoch: Option<String>,
) -> CmdResult<WordsCorrected> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let fixes: Vec<_> = corrections.into_iter().map(|f| (f.i, f.text, Some(f.expected))).collect();
        let captions = transcript::correct(&current.host, &key, &fixes).map_err(explain)?;
        Ok(WordsCorrected { snapshot: current.snapshot(Vec::new())?, captions })
    })
    .await
    .map_err(crate::err)?
}

async fn apply_cut(
    app: AppHandle,
    key: String,
    target: Target,
    level: u8,
    speed: PauseSpeed,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let tightness = nuzky_mcp::transcript::cut_level(level).map_err(explain)?;
        let (select, start_us, removed_us) =
            transcript::cut(&current.host, &key, target, tightness, speed).map_err(explain)?;
        Ok(TranscriptCut { snapshot: current.snapshot(select)?, start_us, removed_us })
    })
    .await
    .map_err(crate::err)?
}

//! The Audio panel's sound library: search, preview, add at the playhead, credits and the Freesound
//! setting. Searching and downloading live in `nuzky_mcp::sounds`, shared with agents.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nuzky_mcp::elevenlabs::{self, Account};
use nuzky_mcp::sounds::{self, Kind, MakerName, Page, Sound};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, CmdResult, Snapshot, err, lock_session};
use nuzky_preview::AudioOut;

/// The preview playing, and the downloads running, by sound id: setting a flag stops it.
#[derive(Default)]
pub struct Sounds {
    preview: Mutex<Option<Arc<AtomicBool>>>,
    downloads: Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>,
}

impl Sounds {
    /// No sound is being downloaded to be added.
    pub fn idle(&self) -> bool {
        self.downloads.lock().unwrap().is_empty()
    }
}

const EVENT: &str = "sound-progress";
/// How much a song goes down while someone speaks, as Lower under speech in the inspector sets it.
const UNDER_SPEECH_DB: f32 = 12.0;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    id: &'a str,
    progress: f32,
}

pub(crate) fn progress<'a>(app: &'a AppHandle, event: &'a str, id: &'a str) -> impl FnMut(f32) + 'a {
    let mut last = -1.0f32;
    move |p| {
        if p - last >= 0.02 || p >= 1.0 {
            last = p;
            app.emit(event, Progress { id, progress: p }).ok();
        }
    }
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(err)?.map_err(err)
}

/// The sound effects and songs built into Nuzky; `kind` tells them apart.
#[tauri::command]
pub fn sound_library() -> Vec<Sound> {
    sounds::built_in("")
}

#[tauri::command]
pub async fn sound_downloaded() -> CmdResult<Vec<Sound>> {
    blocking(|| Ok(sounds::downloaded())).await
}

/// Copies the user's own sound files into the library as music or effects.
#[tauri::command]
pub async fn sound_import(paths: Vec<PathBuf>, kind: Kind) -> CmdResult<sounds::Import> {
    blocking(move || sounds::import(&paths, kind, &AtomicBool::new(false))).await
}

/// Takes a sound the user added off the library's list, or puts it back; projects that use it keep it.
#[tauri::command]
pub async fn sound_list_own(id: String, listed: bool) -> CmdResult<()> {
    blocking(move || sounds::list_own(&id, listed)).await
}

/// Has ChatGPT or ElevenLabs make the sound `description` asks for, into the library; `sound_cancel("make-sound")` stops
/// it.
#[tauri::command]
pub async fn sound_make(
    app: AppHandle,
    maker: MakerName,
    description: String,
    kind: Kind,
    seconds: f64,
) -> CmdResult<Sound> {
    const ID: &str = "make-sound";
    let state = app.state::<AppState>();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = state.sounds.downloads.lock().unwrap();
        if downloads.contains_key(ID) {
            return Err("BUSY: another sound is being made".into());
        }
        downloads.insert(ID.into(), cancel.clone());
    }
    let maker = match maker {
        MakerName::ElevenLabs => sounds::Maker::ElevenLabs,
        _ => sounds::Maker::ChatGpt,
    };
    let result = blocking(move || sounds::make(&description, kind, seconds, &maker, &cancel)).await;
    state.sounds.downloads.lock().unwrap().remove(ID);
    result
}

/// The ElevenLabs account the user connected, or None.
#[tauri::command]
pub async fn elevenlabs_account() -> CmdResult<Option<Account>> {
    blocking(|| elevenlabs::labs().account()).await
}

/// Keeps the user's API key once ElevenLabs accepts it. The key never comes back.
#[tauri::command]
pub async fn elevenlabs_connect(key: String) -> CmdResult<Account> {
    blocking(move || elevenlabs::connect(&key)).await
}

/// Asks ElevenLabs for the account's voices again; `voices` then lists them.
#[tauri::command]
pub async fn elevenlabs_voices() -> CmdResult<()> {
    blocking(elevenlabs::refresh_voices).await
}

#[tauri::command]
pub async fn elevenlabs_disconnect() -> CmdResult<()> {
    blocking(elevenlabs::disconnect).await
}

#[tauri::command]
pub async fn sound_search(query: String, kind: Kind, page: u32) -> CmdResult<Page> {
    blocking(move || sounds::search(&query, kind, None, page)).await
}

/// The video of a YouTube or YouTube Music link, looked up through yt-dlp, as a sound to preview and add.
#[tauri::command]
pub async fn sound_link(url: String) -> CmdResult<Sound> {
    blocking(move || sounds::link(&url)).await
}

/// Downloads yt-dlp for music from YouTube links, with `sound-progress` under the id "yt-dlp";
/// `sound_cancel("yt-dlp")` stops it.
#[tauri::command]
pub async fn install_ytdlp(app: AppHandle) -> CmdResult<()> {
    const ID: &str = "yt-dlp";
    let state = app.state::<AppState>();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = state.sounds.downloads.lock().unwrap();
        if downloads.contains_key(ID) {
            return Err("BUSY: yt-dlp is already downloading".into());
        }
        downloads.insert(ID.into(), cancel.clone());
    }
    let app2 = app.clone();
    let result = blocking(move || nuzky_mcp::youtube::install(&cancel, progress(&app2, EVENT, ID))).await;
    state.sounds.downloads.lock().unwrap().remove(ID);
    result
}

/// Whether Nuzky has its own yt-dlp.
#[tauri::command]
pub fn ytdlp_downloaded() -> bool {
    nuzky_mcp::youtube::downloaded()
}

/// The user read the notice that the rights to music from YouTube links are theirs to check.
#[tauri::command]
pub fn confirm_youtube_rights() -> CmdResult<SoundSettings> {
    nuzky_core::sounds::confirm_youtube_rights().map_err(err)
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewStarted {
    duration_us: i64,
}

/// Plays a sound through the timeline's own mixer, downloading it first when needed. A new preview,
/// `sound_stop` or the end of the sound stops it; at the end `sound-preview-ended` names it.
#[tauri::command]
pub async fn sound_preview(app: AppHandle, id: String) -> CmdResult<PreviewStarted> {
    let (app2, id2) = (app.clone(), id.clone());
    play(app, id, move |cache, stop| {
        Ok(sounds::fetch(&id2, cache, || stop.load(Ordering::Relaxed), progress(&app2, EVENT, &id2))?.0)
    })
    .await
}

/// Plays the sound in the file `find` answers as `sound_preview` does, under the name `id`.
pub(crate) async fn play(
    app: AppHandle,
    id: String,
    find: impl FnOnce(&Path, &AtomicBool) -> anyhow::Result<PathBuf> + Send + 'static,
) -> CmdResult<PreviewStarted> {
    let state = app.state::<AppState>();
    let stop = Arc::new(AtomicBool::new(false));
    if let Some(old) = state.sounds.preview.lock().unwrap().replace(stop.clone()) {
        old.store(true, Ordering::Relaxed);
    }
    let cache = state.cache_dir.clone();
    let stop2 = stop.clone();
    let (project, duration_us) = blocking(move || {
        let path = find(&cache, &stop2)?;
        nuzky_core::sounds::preview_project(&path, &cache, &stop2)
    })
    .await?;
    if stop.load(Ordering::Relaxed) {
        return Err("CANCELLED: another sound is playing".into());
    }
    let cache = state.cache_dir.clone();
    // The output stream stays on the thread that opened it.
    std::thread::Builder::new()
        .name("sound-preview".into())
        .spawn(move || {
            let out = AudioOut::start(Arc::new(Mutex::new(Arc::new(project))), 0, 1.0, cache, Default::default());
            while !stop.load(Ordering::Relaxed) && out.now_us() < duration_us + 150_000 {
                std::thread::sleep(Duration::from_millis(30));
            }
            drop(out);
            if !stop.load(Ordering::Relaxed) {
                app.emit("sound-preview-ended", &id).ok();
            }
        })
        .map_err(err)?;
    Ok(PreviewStarted { duration_us })
}

#[tauri::command]
pub fn sound_stop(state: State<'_, AppState>) {
    if let Some(stop) = state.sounds.preview.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Stops downloading a sound being added.
#[tauri::command]
pub fn sound_cancel(state: State<'_, AppState>, id: String) {
    if let Some(cancel) = state.sounds.downloads.lock().unwrap().get(&id) {
        cancel.store(true, Ordering::Relaxed);
    }
}

/// Adds the sound at `start_us` on an audio track, or puts it in place of what the clip `clip_id` plays, as one undo
/// step, downloading it first when needed.
/// A sound the project already has gets another clip of the same asset. `under_speech` lowers it whenever someone speaks.
#[tauri::command]
pub async fn sound_add(
    app: AppHandle,
    id: String,
    start_us: i64,
    under_speech: Option<bool>,
    clip_id: Option<String>,
    expected_epoch: Option<String>,
) -> CmdResult<Snapshot> {
    let state = app.state::<AppState>();
    let here = state.here()?;
    let existing = nuzky_core::sounds::existing(&state.project()?, &id);
    let asset = match existing {
        Some(_) => None,
        None => {
            let cancel = Arc::new(AtomicBool::new(false));
            if state.sounds.downloads.lock().unwrap().insert(id.clone(), cancel.clone()).is_some() {
                return Err("BUSY: this sound is already being added".into());
            }
            let (cache, app2, id2) = (state.cache_dir.clone(), app.clone(), id.clone());
            let result = blocking(move || {
                sounds::asset(&id2, &cache, || cancel.load(Ordering::Relaxed), progress(&app2, EVENT, &id2))
            })
            .await;
            state.sounds.downloads.lock().unwrap().remove(&id);
            Some(result?)
        }
    };
    let cmds = match clip_id {
        Some(clip_id) => nuzky_core::sounds::replace_edits(existing, asset, clip_id),
        None => nuzky_core::sounds::add_edits(existing, asset, start_us),
    };
    let step = (under_speech == Some(true)).then(|| format!("song:{}", nuzky_engine::edit::new_id()));
    let mut snap = state.apply_batch(cmds, step.clone(), here, expected_epoch.as_deref())?;
    if step.is_some()
        && let [clip] = snap.select.as_slice()
    {
        let lower = serde_json::json!({ "type": "updateClip", "clipId": clip, "duckDb": UNDER_SPEECH_DB });
        let lower = serde_json::from_value(lower).map_err(err)?;
        snap = state.apply_batch(vec![lower], step, state.here()?, expected_epoch.as_deref())?;
    }
    crate::jobs::prepare_media(&state, &snap.project);
    Ok(snap)
}

/// The credits the video's description needs, as export writes them beside it; none without CC BY sounds or footage.
#[tauri::command]
pub fn sound_credits(state: State<'_, AppState>, expected_epoch: Option<String>) -> CmdResult<Option<String>> {
    let project = lock_session(&state.session, expected_epoch.as_deref())?.host.session.state().map_err(err)?.project;
    Ok(nuzky_engine::credits::credits(&project))
}

pub use nuzky_core::sounds::SoundSettings;

#[tauri::command]
pub fn sound_settings() -> SoundSettings {
    nuzky_core::sounds::settings()
}

/// `key` replaces the stored Freesound key; None keeps it, empty removes it. The key never comes back.
#[tauri::command]
pub fn set_sound_settings(freesound: bool, key: Option<String>) -> CmdResult<SoundSettings> {
    nuzky_core::sounds::set_settings(freesound, key).map_err(err)
}

/// Opens a sound's page or licence in the browser; only web pages open.
#[tauri::command]
pub fn open_sound_page(app: AppHandle, url: String) -> CmdResult<()> {
    if !url.starts_with("https://") || url.contains(char::is_whitespace) {
        return Err("Only web pages open from the sound library".into());
    }
    crate::updates::open_outside(&app, &url).map_err(err)
}

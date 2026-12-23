//! A commentary read aloud from text (`nuzky_core::read_aloud`): the voices and the jobs that read a
//! text to listen to or to put on the timeline.
use nuzky_core::read_aloud::{Request, VoiceInfo};
use nuzky_mcp::read_aloud::Place;
use tauri::{AppHandle, Manager};

use crate::jobs::{Opened, start_job};
use crate::sounds::{PreviewStarted, blocking, play};
use crate::{AppState, CmdResult};

const BUSY: (&str, &str) = ("Another text is being read aloud", "Starting to read aloud");

/// The voices text can be read with; fails when none can speak on this computer.
#[tauri::command]
pub async fn voices() -> CmdResult<Vec<VoiceInfo>> {
    blocking(|| nuzky_core::read_aloud::voices().map_err(anyhow::Error::msg)).await
}

/// Reads the text aloud without adding it, as the job `speech`; its output is the name to play it by with
/// `speech_play`. Adding the same text with the same voice after that takes this very sound.
#[tauri::command]
pub fn start_speech_preview(app: AppHandle, text: String, voice: String) -> Result<String, String> {
    let cache = app.state::<AppState>().cache_dir.clone();
    let request = Request { text, voice, captions: false };
    start_job(&app, "speech", "Reading aloud".into(), BUSY, move |cancel, report| {
        let path = nuzky_core::read_aloud::listen(&request, &cache, cancel, report)?;
        let name = path.file_stem().map(|name| name.to_string_lossy().into_owned());
        Ok(Some(serde_json::json!({ "sound": name }).to_string()))
    })
}

/// Plays what `start_speech_preview` read, as `sound_preview` does under the name `id`.
#[tauri::command]
pub async fn speech_play(app: AppHandle, sound: String, id: String) -> CmdResult<PreviewStarted> {
    play(app, id, move |cache, _| nuzky_mcp::read_aloud::made(&sound, cache)).await
}

/// Reads the text aloud and puts it at `start_us`, or in the place of the clip `clip_id`, as one undo step; the voice is
/// downloaded first when it is missing.
#[tauri::command]
pub fn start_speech(
    app: AppHandle,
    text: String,
    voice: String,
    start_us: i64,
    clip_id: Option<String>,
    captions: bool,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let open = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        Opened::of(&app, &current.host)
    };
    let cache = state.cache_dir.clone();
    let request = Request { text, voice, captions };
    let place = clip_id.map_or(Place::At(start_us), Place::Instead);
    start_job(&app, "speech", "Reading aloud".into(), BUSY, move |cancel, report| {
        let added = nuzky_core::read_aloud::add(&open, &request, &place, &cache, cancel, report)?;
        Ok(Some(
            serde_json::json!({"revision": added.step.revision, "sessionEpoch": added.step.session_epoch,
                "clipId": added.clip_id, "startUs": added.start_us})
            .to_string(),
        ))
    })
}

/// Why no voice may read the text, when it is in a language none speaks.
#[tauri::command]
pub async fn no_voice_for(text: String) -> CmdResult<Option<String>> {
    blocking(move || Ok(nuzky_mcp::read_aloud::no_voice_for(&text))).await
}

/// Whether reading the clip again changes captions too: those there that say what it says.
#[tauri::command]
pub async fn speech_captioned(app: AppHandle, clip_id: String) -> CmdResult<bool> {
    let project = app.state::<AppState>().project()?;
    blocking(move || Ok(nuzky_mcp::read_aloud::captioned(&project, &clip_id))).await
}

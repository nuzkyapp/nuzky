//! Making a person's own voice for Read aloud (`nuzky_core::own_voice`): the text they read, the sample the microphone
//! keeps in memory and the jobs. Only the panel calls these; agents and the command line have no such tool.
use std::sync::atomic::Ordering;

use nuzky_core::own_voice::{self, DOWNLOAD_JOB, OwnVoiceSetup, OwnVoiceText};
use nuzky_core::read_aloud::VoiceInfo;
use tauri::{AppHandle, Manager, State};

use crate::jobs::{Reporter, register, start_job, unregister};
use crate::sounds::blocking;
use crate::{AppState, CmdResult};

/// Another text to read; only a recording of the last one becomes a voice.
#[tauri::command]
pub fn own_voice_text(state: State<AppState>) -> OwnVoiceText {
    state.own_voices.text()
}

/// What making a voice needs, and whether it can be made here.
#[tauri::command]
pub async fn own_voice_setup() -> CmdResult<OwnVoiceSetup> {
    blocking(move || Ok(own_voice::setup())).await
}

/// Downloads what making a voice needs as the job `voice-model:own`, going on where it stopped before.
#[tauri::command]
pub fn start_own_voice_download(app: AppHandle) -> Result<String, String> {
    let Some(cancel) = register(&app, DOWNLOAD_JOB) else {
        return Err("Another voice is downloading. Wait until it is done, then download this one.".into());
    };
    let worker = app.clone();
    let spawned = std::thread::Builder::new().name("voice-model".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, DOWNLOAD_JOB, "voice-model", "Your own voice".into());
        let result = own_voice::download(&cancel, &mut |p, phase| rep.progress(p, phase));
        unregister(&worker, DOWNLOAD_JOB);
        rep.finish(result.map(|()| None), cancel.load(Ordering::Relaxed));
    });
    if let Err(error) = spawned {
        unregister(&app, DOWNLOAD_JOB);
        return Err(format!("Starting the download of the voice: {error}"));
    }
    Ok(DOWNLOAD_JOB.into())
}

/// Removes the model the voices speak with; they stay, and speak again once it is back.
#[tauri::command]
pub async fn remove_own_voice_model(app: AppHandle) -> CmdResult<()> {
    blocking(move || {
        let state = app.state::<AppState>();
        let host = state.session.lock().unwrap().host.clone();
        nuzky_core::read_aloud::remove_own_model(&state.jobs, host.jobs.running())
    })
    .await
}

/// Starts keeping what the open microphone hears, in memory alone.
#[tauri::command]
pub fn own_voice_record_start(state: State<AppState>) -> CmdResult<()> {
    state.own_voices.shown()?;
    state.voiceover.start_sample()?;
    log::info!(target: "action", "own voice record");
    Ok(())
}

/// Forgets what was kept.
#[tauri::command]
pub fn own_voice_record_discard(state: State<AppState>) {
    drop(state.voiceover.end_sample());
}

/// Ends the recording and makes a voice of it as the job `own-voice`; its output is the voice as JSON.
#[tauri::command]
pub fn start_own_voice(app: AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    let sample = state.voiceover.end_sample().ok_or("NOTHING_HEARD: Nothing was recorded. Read the text again.")?;
    let (text, cache) = (state.own_voices.shown()?, state.cache_dir.clone());
    let busy = ("Another voice is being made", "Starting to make your voice");
    start_job(&app, "own-voice", "Making your voice".into(), busy, move |cancel, report| {
        let voice = own_voice::make(sample, &text, &cache, cancel, report)?;
        Ok(Some(serde_json::to_string(&VoiceInfo::from(&voice))?))
    })
}

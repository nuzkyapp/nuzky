//! Record voiceover: the microphone into a WAV file in Nuzky's folder while the timeline plays from the playhead,
//! added there as one undo step (`nuzky_core::voiceover`). The microphone is open only while the user has the voiceover
//! panel open, and agents never record.
use nuzky_core::voiceover::Recorder;
pub use nuzky_core::voiceover::VoiceoverState;
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, CmdResult, Snapshot};

pub type Voiceover = Recorder;

/// Until the user answers, the system holds every call to the microphone, so Nuzky asks first and waits.
#[cfg(target_os = "macos")]
fn allowed(app: &AppHandle) -> CmdResult<()> {
    if nuzky_preview::microphone::stand_in().is_some() {
        return Ok(());
    }
    let asked = mac::undecided();
    if asked {
        app.emit("voiceover-asking", ()).ok();
        mac::ask();
        if mac::undecided() {
            return Err(UNANSWERED.into());
        }
    }
    if mac::denied() {
        // Settings open for a refusal the user made before, not for the one they just clicked.
        if !asked {
            std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
                .spawn()
                .ok();
        }
        return Err(PERMISSION.into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
const UNANSWERED: &str =
    "MIC_PERMISSION: macOS is still asking whether Nuzky may use the microphone. Answer it, then try again.";
#[cfg(target_os = "macos")]
const PERMISSION: &str =
    "MIC_PERMISSION: Allow Nuzky in System Settings › Privacy & Security › Microphone, then open the voiceover again.";

/// Opens the microphone for the meter; recording starts with `voiceover_record_start`. Off the main thread, as the
/// system may take a moment to start the microphone.
#[tauri::command]
pub async fn voiceover_open(app: AppHandle) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || open(app)).await.map_err(crate::err)?
}

fn open(app: AppHandle) -> CmdResult<String> {
    let state = app.state::<AppState>();
    if let Some(name) = state.voiceover.microphone() {
        return Ok(name);
    }
    #[cfg(target_os = "macos")]
    allowed(&app)?;
    let (levels, lost) = (app.clone(), app.clone());
    let name = state.voiceover.open(
        move |level| {
            levels.emit("voiceover-level", level).ok();
        },
        move || {
            lost.emit("voiceover-microphone-lost", ()).ok();
        },
        None,
    )?;
    log::info!(target: "action", "voiceover microphone open");
    Ok(name)
}

/// Closes the microphone. A take still recording is deleted; stop it with `voiceover_record_stop` to keep it.
#[tauri::command]
pub fn voiceover_close(app: AppHandle) {
    app.state::<AppState>().voiceover.close();
}

#[tauri::command]
pub fn voiceover_state(app: AppHandle) -> VoiceoverState {
    app.state::<AppState>().voiceover.state()
}

/// Starts writing what the microphone hears, to go on the timeline at `start_us`.
#[tauri::command]
pub fn voiceover_record_start(app: AppHandle, start_us: i64) -> CmdResult<()> {
    let state = app.state::<AppState>();
    let (project, timeline) = {
        let current = state.session.lock().unwrap();
        (current.path.clone(), current.host.session.timeline().0)
    };
    state.voiceover.start(start_us, project, timeline)?;
    log::info!(target: "action", "voiceover record");
    Ok(())
}

/// Stops the take. `keep` puts it on the timeline where it started, with its file in Media, as one undo step;
/// otherwise it is deleted. A take the project refuses, as while the AI edits, is kept for another stop.
#[tauri::command]
pub async fn voiceover_record_stop(
    app: AppHandle,
    keep: bool,
    expected_epoch: Option<String>,
) -> CmdResult<Option<Snapshot>> {
    let take = app.state::<AppState>().voiceover.end();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let open = state.session.lock().unwrap().path.clone();
        state.voiceover.settle(
            take,
            keep,
            &open,
            || Ok(state.project()?.assets),
            |edits, there| {
                let snap = state.apply_batch(edits, None, there, expected_epoch.as_deref())?;
                crate::jobs::prepare_media(&state, &snap.project);
                Ok(snap)
            },
        )
    })
    .await
    .map_err(crate::err)?
}

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, Bool};
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: &'static NSString;
    }

    /// AVAuthorizationStatus: 0 not determined, 1 restricted, 2 denied, 3 authorized.
    fn status() -> isize {
        let Some(class) = AnyClass::get(c"AVCaptureDevice") else { return 3 };
        unsafe { msg_send![class, authorizationStatusForMediaType: AVMediaTypeAudio] }
    }

    /// The user has not been asked yet.
    pub fn undecided() -> bool {
        status() == 0
    }

    /// The user or a policy refused Nuzky the microphone.
    pub fn denied() -> bool {
        matches!(status(), 1 | 2)
    }

    /// Shows macOS's question and waits for the answer, at most two minutes.
    pub fn ask() {
        let Some(class) = AnyClass::get(c"AVCaptureDevice") else { return };
        let (answered, answer) = std::sync::mpsc::channel();
        let done = RcBlock::new(move |_: Bool| {
            answered.send(()).ok();
        });
        unsafe {
            let _: () = msg_send![class, requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*done];
        }
        answer.recv_timeout(Duration::from_secs(120)).ok();
    }
}

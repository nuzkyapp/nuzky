//! Slow work the shell starts: each runs on its own thread, reports `job` events and stops on `cancel`. Which work
//! may run beside which is `nuzky_core::jobs`, as on the desktop.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use nuzky_core::jobs::Jobs;
use nuzky_core::{diagnostics, telemetry};
use nuzky_engine::edit::new_id;
use serde_json::{Value, json};

use crate::{emit, platform};

pub static JOBS: LazyLock<Jobs> = LazyLock::new(Jobs::default);

/// The slot in `JOBS` each running job holds, by the id its events carry.
static SLOTS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

/// The open project's name, which the system shows with the work on it.
static PROJECT: Mutex<String> = Mutex::new(String::new());

/// How often the shell hears of a job's progress, as on the desktop.
const REPORT_EVERY: Duration = Duration::from_millis(100);

pub type Report<'a> = &'a mut dyn FnMut(f32, &str);

pub fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { bail!("CANCELLED") } else { Ok(()) }
}

/// Why a job of `kind` did not start: one like it is running.
pub fn refused(kind: &str) -> &'static str {
    match kind {
        "export" | "exportSound" | "exportReels" => "An export is already running",
        "captions" | "transcribe" => "Speech recognition is already running",
        "style" | "template" => "Speech is already being recognised. Try again when it is done.",
        "vision-models" => "The models are already downloading",
        "voice-model" => "The voice is already downloading",
        "signIn" => "A sign-in page is already open. Finish there or close it first.",
        "split-sound" => "Another sound is being split",
        "faces" => "Nuzky is already looking for faces",
        "speech" | "reading" => "A text is being read aloud already. Wait for it or stop it first.",
        "makeSound" => "Another sound is being made. Wait for it or stop it first.",
        _ => "This is already running",
    }
}

/// What work in the background needs most, which decides what the system lets it do there.
#[derive(Clone, Copy, PartialEq)]
enum Needs {
    Gpu,
    Processor,
    /// It downloads or waits for a service: Android has a kind of background work of its own for that.
    Network,
}

/// Work the user may leave the phone to: what the system and the projects say it does, and what it needs.
/// Its first event says so. The shell then keeps the screen on while Nuzky shows, asks the system to let the work go on
/// in the background and shows it there with Stop. iOS lets an app in the background use the GPU only on some phones;
/// elsewhere the work waits for the user to come back.
fn lasting(kind: &str) -> Option<(&'static str, Needs)> {
    Some(match kind {
        "export" => ("Exporting", Needs::Gpu),
        "exportSound" => ("Exporting the sound", Needs::Processor),
        "timelineFile" => ("Packing the timeline", Needs::Processor),
        "exportReels" => ("Exporting reels", Needs::Gpu),
        "recap" => ("Making the recap", Needs::Gpu),
        "captions" => ("Adding captions", Needs::Gpu),
        "transcribe" => ("Transcribing", Needs::Gpu),
        "style" => ("Learning your style", Needs::Gpu),
        "template" => ("Measuring the video", Needs::Gpu),
        "reframe" => ("Following the face", Needs::Processor),
        "faces" => ("Looking for faces", Needs::Processor),
        "follow" => ("Following", Needs::Gpu),
        "reels-find" => ("Finding reels", Needs::Processor),
        "reels" => ("Making reels", Needs::Processor),
        "split-sound" => ("Splitting voice and background", Needs::Processor),
        "models" | "speech-model" => ("Downloading the captions model", Needs::Network),
        "vision-models" => ("Downloading the face models", Needs::Network),
        "scene-model" => ("Downloading the scene model", Needs::Network),
        "separation-model" => ("Downloading the voice separation model", Needs::Network),
        "enhance-model" => ("Downloading the enhancing model", Needs::Network),
        "object-model" => ("Downloading the object model", Needs::Network),
        "voice-model" => ("Downloading the voice", Needs::Network),
        "makeSound" => ("Making a sound", Needs::Network),
        "speech" => ("Reading aloud", Needs::Network),
        "reading" => ("Reading aloud", Needs::Processor),
        "dub" => ("Dubbing the video", Needs::Network),
        "ai" => ("AI is editing", Needs::Network),
        _ => return None,
    })
}

/// Says that `id` runs, when the user may leave the phone to it, as `label` when its kind alone does not name it.
fn announce(id: &str, kind: &str, label: Option<&str>) {
    if let Some((usual, needs)) = lasting(kind) {
        let label = label.unwrap_or(usual);
        let title = if APP_JOBS.contains(&kind) { "Nuzky".to_owned() } else { PROJECT.lock().unwrap().clone() };
        let (gpu, network) = (needs == Needs::Gpu, needs == Needs::Network);
        let start = json!({
            "id": id, "kind": kind, "lasting": true, "gpu": gpu, "network": network, "label": label, "title": title,
        });
        emit("job", &start, &[]);
    }
}

/// Names the open project to the work started from now on.
pub fn name_project(name: &str) {
    name.clone_into(&mut PROJECT.lock().unwrap());
}

/// Runs `work` as a job and answers its id at once; its end arrives as a `job` event with `done`.
pub fn spawn(
    kind: &'static str,
    work: impl FnOnce(&AtomicBool, Report) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    let id = format!("{kind}:{}", new_id());
    spawn_as(id.clone(), id, kind, work, || {})
}

/// `spawn` holding the registry's slot `key`, running `then` once the job has ended and let go of it, so work waiting
/// for that slot can start. Its events carry `id`, new for every run, so the shell never mixes a run with an earlier
/// one of the same work; the first one names what the slot is of, such as a file's path, as `subject`.
pub fn spawn_as(
    key: String,
    id: String,
    kind: &'static str,
    work: impl FnOnce(&AtomicBool, Report) -> Result<Value> + Send + 'static,
    then: impl FnOnce() + Send + 'static,
) -> Result<Value> {
    let cancel = JOBS.register(&key).ok_or_else(|| anyhow!(refused(kind)))?;
    run(cancel, key, id, kind, None, work, then)
}

/// `spawn_as` for a job that holds its slot `key` already, with the flag `cancel` that stops it, and with the `label`
/// the system shows when the job's kind alone does not name it.
pub fn run(
    cancel: Arc<AtomicBool>,
    key: String,
    id: String,
    kind: &'static str,
    label: Option<&'static str>,
    work: impl FnOnce(&AtomicBool, Report) -> Result<Value> + Send + 'static,
    then: impl FnOnce() + Send + 'static,
) -> Result<Value> {
    SLOTS.lock().unwrap().insert(id.clone(), key.clone());
    let release = |id: &str, key: &str| {
        SLOTS.lock().unwrap().remove(id);
        JOBS.unregister(key);
    };
    let (job, slot) = (id.clone(), key.clone());
    // These are many and short: the account's calls, the library's searches that come with every few letters typed,
    // tiles drawn as they scroll into view, a cover drawn while a finger moves over it, and the size each setting of an
    // export asks for.
    let level = if matches!(
        kind,
        "library" | "objectLook" | "tiles" | "account" | "cover" | "exportFacts" | "moment" | "projectCover"
    ) {
        log::Level::Debug
    } else {
        log::Level::Info
    };
    log::log!(level, "{id} started");
    if !UNTOLD.contains(&kind) {
        log::info!(target: "action", "job {kind} started");
    }
    announce(&id, kind, label);
    if let Some((_, subject)) = key.split_once(':').filter(|_| key != id) {
        emit("job", &json!({ "id": id, "kind": kind, "subject": subject }), &[]);
    }
    let spawned = std::thread::Builder::new().name(kind.into()).spawn(move || {
        let started = Instant::now();
        let (mut last, mut last_phase) = (None::<Instant>, String::new());
        let mut rest = platform::Rest::new(kind);
        let mut report = |progress: f32, phase: &str| {
            if phase != last_phase || last.is_none_or(|at| at.elapsed() > REPORT_EVERY) {
                if phase != last_phase {
                    log::log!(level, "{job} {phase}");
                }
                (last, last_phase) = (Some(Instant::now()), phase.to_owned());
                emit("job", &json!({ "id": job, "kind": kind, "progress": progress, "phase": phase }), &[]);
            }
            rest.take();
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&cancel, &mut report)))
            .unwrap_or_else(|_| Err(anyhow!("{kind} crashed")));
        let seconds = started.elapsed().as_secs_f64();
        let end = match result {
            Ok(result) => json!({ "id": job, "kind": kind, "done": true, "result": result, "seconds": seconds }),
            Err(error) => {
                let cancelled = cancel.load(Ordering::Relaxed);
                json!({ "id": job, "kind": kind, "done": true, "cancelled": cancelled, "error": format!("{error:#}"), "seconds": seconds })
            }
        };
        let level = if end["error"].is_string() { log::Level::Info } else { level };
        log::log!(level, "{job} ended after {seconds:.1} s{}", end["error"].as_str().map(|e| format!(": {e}")).unwrap_or_default());
        if !UNTOLD.contains(&kind) {
            tell_author(kind, seconds, &end);
        }
        release(&job, &slot);
        emit("job", &end, &[]);
        then();
    });
    if let Err(error) = spawned {
        release(&id, &key);
        emit("job", &json!({ "id": id, "kind": kind, "done": true, "error": error.to_string() }), &[]);
        return Err(error.into());
    }
    Ok(json!(id))
}

/// Notes how a job ended, for the log and for what the person shares with Nuzky's author; a failed one adds the format
/// of the project's files.
fn tell_author(kind: &'static str, seconds: f64, end: &Value) {
    let error = end["error"].as_str().map(str::to_owned);
    let status = match end["cancelled"].as_bool() {
        Some(true) => "cancelled",
        _ if error.is_some() => "failed",
        _ => "done",
    };
    log::info!(target: "action", "job {kind} {status}");
    telemetry::job(kind, status, seconds, error.filter(|_| status == "failed"), || {
        let project = crate::with_open(|open, _| open.project()).and_then(Result::ok);
        project.map(|project| diagnostics::project_lines(&project, false, 0, diagnostics::describe)).unwrap_or_default()
    });
}

/// The id of the AI's work on the message `turn`.
fn ai(turn: &str) -> String {
    format!("ai:{turn}")
}

/// Says that the AI works on the message `turn`: its thread is the agent's own, and to the shell it is work like a job.
pub fn ai_started(turn: &str) {
    announce(&ai(turn), "ai", None);
}

/// The AI's answer to `turn` ended, but not the job `kind` it left running, which its work is until that ends.
pub fn ai_left(turn: &str, kind: &str, progress: &Value) {
    let label = match kind {
        "transcription" => "Transcribing",
        "export" => "Exporting",
        _ => "AI is finishing",
    };
    emit("job", &json!({ "id": ai(turn), "kind": "ai", "label": label, "progress": progress }), &[]);
}

pub fn ai_ended(turn: &str, stopped: bool) {
    emit("job", &json!({ "id": ai(turn), "kind": "ai", "done": true, "cancelled": stopped }), &[]);
}

/// The jobs that do not belong to a project and go on when it closes.
const APP_JOBS: [&str; 19] = [
    "models",
    "speech-model",
    "vision-models",
    "scene-model",
    "separation-model",
    "enhance-model",
    "object-model",
    "voice-model",
    "signIn",
    "posters",
    "moment",
    "projectCover",
    "soundSearch",
    "soundPreview",
    "makeSound",
    "library",
    "account",
    "style",
    "template",
];

/// The short calls Nuzky makes of itself, which say nothing of what the person used.
const UNTOLD: [&str; 11] = [
    "library",
    "objectLook",
    "account",
    "posters",
    "moment",
    "projectCover",
    "tiles",
    "cover",
    "exportFacts",
    "captionGhost",
    "captionGhosts",
];

/// Stops the jobs of the project that is closing, so none keeps it locked after it. An export has its own copy of the
/// project and goes on.
pub fn cancel_project() {
    JOBS.cancel_all_but(&[&APP_JOBS[..], &["export"]].concat());
}

/// Stops the job `id`, one the AI started, or the AI's work on its message.
pub fn cancel(id: &str) -> Result<Value> {
    if let Some(turn) = id.strip_prefix("ai:") {
        return crate::ai::stop_open(turn);
    }
    if let Some(job) = id.strip_prefix("agent:") {
        crate::with_open(|open, _| open.host.jobs.get(job, true).map(drop)).transpose()?;
        return Ok(Value::Null);
    }
    let slot = SLOTS.lock().unwrap().get(id).cloned().unwrap_or_else(|| id.to_owned());
    // An object the user stopped following is followed again when they say so.
    if let Some(path) = slot.strip_prefix("object:") {
        crate::with_open(|open, _| open.shared.skipped.stop_following(path));
    }
    JOBS.cancel(&slot);
    Ok(Value::Null)
}

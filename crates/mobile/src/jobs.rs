//! Slow work the shell starts: each runs on its own thread, reports `job` events and stops on `cancel`. Which work
//! may run beside which is `nuzky_core::jobs`, as on the desktop.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Result, anyhow, bail};
use nuzky_core::jobs::Jobs;
use nuzky_engine::edit::new_id;
use serde_json::{Value, json};

use crate::emit;

pub static JOBS: LazyLock<Jobs> = LazyLock::new(Jobs::default);

pub type Report<'a> = &'a mut dyn FnMut(f32, &str);

pub fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { bail!("CANCELLED") } else { Ok(()) }
}

/// Why a job of `kind` did not start: one like it is running.
fn refused(kind: &str) -> &'static str {
    match kind {
        "export" => "An export is already running",
        "captions" | "transcribe" => "Speech recognition is already running",
        "vision-models" => "The models are already downloading",
        _ => "This is already running",
    }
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
/// one of the same work.
pub fn spawn_as(
    key: String,
    id: String,
    kind: &'static str,
    work: impl FnOnce(&AtomicBool, Report) -> Result<Value> + Send + 'static,
    then: impl FnOnce() + Send + 'static,
) -> Result<Value> {
    let cancel = JOBS.register(&key).ok_or_else(|| anyhow!(refused(kind)))?;
    let (job, slot) = (id.clone(), key.clone());
    // The library's calls are many and short, and searches among them come with every few letters typed.
    let level = if kind == "library" { log::Level::Debug } else { log::Level::Info };
    log::log!(level, "{id} started");
    let spawned = std::thread::Builder::new().name(kind.into()).spawn(move || {
        let started = Instant::now();
        let (mut last, mut last_phase) = (-1.0f32, String::new());
        let mut report = |progress: f32, phase: &str| {
            if progress - last >= 0.005 || phase != last_phase {
                if phase != last_phase {
                    log::log!(level, "{job} {phase}");
                }
                (last, last_phase) = (progress, phase.to_owned());
                emit("job", &json!({ "id": job, "kind": kind, "progress": progress, "phase": phase }), &[]);
            }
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
        JOBS.unregister(&slot);
        emit("job", &end, &[]);
        then();
    });
    if let Err(error) = spawned {
        JOBS.unregister(&key);
        return Err(error.into());
    }
    Ok(json!(id))
}

/// The jobs that do not belong to a project and go on when it closes.
const APP_JOBS: [&str; 7] = ["models", "vision-models", "signIn", "posters", "soundSearch", "soundPreview", "library"];

/// Stops the jobs of the project that is closing, so none keeps it locked after it.
pub fn cancel_project() {
    JOBS.cancel_all_but(&APP_JOBS);
}

pub fn cancel(id: &str) -> Result<Value> {
    JOBS.cancel(id);
    Ok(Value::Null)
}

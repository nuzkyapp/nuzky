//! Slow work the shell starts: each runs on its own thread, reports `job` events and stops on `cancel`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Result, anyhow, bail};
use nuzky_engine::edit::new_id;
use serde_json::{Value, json};

use crate::emit;

static JOBS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

pub type Report<'a> = &'a mut dyn FnMut(f32, &str);

pub fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { bail!("CANCELLED") } else { Ok(()) }
}

/// Runs `work` as a job and answers its id at once; its end arrives as a `job` event with `done`.
pub fn spawn(
    kind: &'static str,
    work: impl FnOnce(&AtomicBool, Report) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    let id = format!("{kind}:{}", new_id());
    let cancel = Arc::new(AtomicBool::new(false));
    JOBS.lock().unwrap().get_or_insert_default().insert(id.clone(), cancel.clone());
    let job = id.clone();
    log::info!("{id} started");
    std::thread::Builder::new().name(kind.into()).spawn(move || {
        let started = Instant::now();
        let (mut last, mut last_phase) = (-1.0f32, String::new());
        let mut report = |progress: f32, phase: &str| {
            if progress - last >= 0.005 || phase != last_phase {
                if phase != last_phase {
                    log::info!("{job} {phase}");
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
        log::info!("{job} ended after {seconds:.1} s{}", end["error"].as_str().map(|e| format!(": {e}")).unwrap_or_default());
        JOBS.lock().unwrap().get_or_insert_default().remove(&job);
        emit("job", &end, &[]);
    })?;
    Ok(json!(id))
}

/// The jobs that do not belong to a project and go on when it closes.
const APP_JOBS: [&str; 6] = ["models", "vision-models", "signIn", "posters", "soundSearch", "soundPreview"];

/// Stops the jobs of the project that is closing, so none keeps it locked after it.
pub fn cancel_project() {
    for (id, flag) in JOBS.lock().unwrap().get_or_insert_default().iter() {
        if !APP_JOBS.iter().any(|kind| id.starts_with(&format!("{kind}:"))) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

pub fn cancel(id: &str) -> Result<Value> {
    if let Some(flag) = JOBS.lock().unwrap().get_or_insert_default().get(id) {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(Value::Null)
}

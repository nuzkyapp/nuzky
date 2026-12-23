//! The open project: its session, the tools agents use on it, the preview, and the events the shell hears.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use nuzky_core::library::key;
use nuzky_core::style::{LEARN_AFTER, learn_edits};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::Project;
use nuzky_mcp::{Access, Backend, Client};
use nuzky_preview::{Engine, Events, FLAG_PLAYING, FrameSink, Msg, Transport};
use nuzky_session::host::Host;
use nuzky_session::{Expect, Origin, RecoveryAction, SessionEvent, store};
use serde_json::{Value, json};

use crate::prepare::{self, Skipped};
use crate::{App, assistant, emit, jobs, platform};

pub struct Open {
    pub host: Arc<Host>,
    pub path: PathBuf,
    backend: Backend,
    pub engine: Arc<Engine>,
    pub shared: Arc<Shared>,
}

/// What the open project's event pump shares with calls: whether this project is still the open one, what is saved,
/// and the files not prepared again.
pub struct Shared {
    alive: AtomicBool,
    saved: AtomicU64,
    pub skipped: Arc<Skipped>,
    /// When the style learns from what the user changed in the AI's cut, a while after their last edit.
    learn_at: Mutex<Option<Instant>>,
}

/// Projects that were closed, each until its jobs let go of it and its lock is free.
static CLOSING: Mutex<Vec<(PathBuf, Weak<Host>)>> = Mutex::new(Vec::new());

/// Waits, a few seconds at most, until a project closed moments ago is free to open again: its jobs were told to
/// stop when it closed and hold its lock until they do.
pub fn wait_released(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let held = {
            let mut closing = CLOSING.lock().unwrap();
            closing.retain(|(_, host)| host.strong_count() > 0);
            closing.iter().any(|(closed, _)| key(closed) == key(path))
        };
        if !held || Instant::now() > deadline {
            if held {
                log::warn!("{} is still held by its jobs", path.display());
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The open project, when it is the one at `path`, however the path is written: iOS names its folders both with and
/// without `/private`.
pub fn at<'a>(app: &'a App, path: &Path) -> Option<&'a Open> {
    app.open.as_ref().filter(|open| key(&open.path) == key(path))
}

/// Closes the open project to open the one at `path`, unless that one cannot be read.
pub fn close_for(app: &mut App, path: &Path) -> Result<()> {
    store::load(path)?;
    close(app);
    Ok(())
}

/// Opens the project at `path` in place of the open one; the open one itself goes on as it is, with its work.
pub fn open(app: &mut App, path: &Path) -> Result<Value> {
    if let Some(open) = at(app, path) {
        return open.snapshot();
    }
    close(app);
    crate::work::relocate(path)?;
    let (tx, rx) = channel();
    let session = store::open(path, Some(tx))?;
    session.mark_opened().ok();
    let host = Arc::new(Host::new(session, app.cache.clone())?);
    let backend = Backend::shared(host.clone(), path, Client { id: new_id(), access: Access::Write })?;
    let project = Arc::new(host.session.state()?.project);
    log::info!(target: "action", "open project");
    nuzky_core::telemetry::forget_names(&project);
    let shared = Arc::new(Shared {
        alive: AtomicBool::new(true),
        saved: AtomicU64::new(host.session.state()?.stamp.revision),
        skipped: Arc::default(),
        learn_at: Mutex::default(),
    });
    let engine = Arc::new(Engine::start(
        Shell(shared.clone()),
        Arc::new(Shell(shared.clone())),
        project.clone(),
        app.cache.clone(),
        nuzky_preview::renderer(app.cache.clone()),
    ));
    platform::set_player(&engine);
    jobs::name_project(&project.name);
    prepare::start(&shared.skipped, &engine, &project, &app.cache);
    pump(rx, Arc::downgrade(&host), engine.clone(), shared.clone());
    let open = Open { host, path: path.to_owned(), backend, engine, shared };
    let snapshot = open.snapshot()?;
    app.open = Some(open);
    Ok(snapshot)
}

/// Lets go of the open project: its jobs finish or stop on another thread, and its edits are saved.
pub fn close(app: &mut App) {
    if let Some(open) = app.open.take() {
        log::info!("closing {}", open.path.display());
        emit("closed", &json!({ "epoch": open.host.session.stamp().session_epoch }), &[]);
        crate::ai::leave();
        jobs::cancel_project();
        crate::colour::forget_tiles();
        CLOSING.lock().unwrap().push((open.path.clone(), Arc::downgrade(&open.host)));
        open.shared.alive.store(false, Ordering::Release);
        if open.shared.learn_at.lock().unwrap().take().is_some() {
            learn_edits(&open.host);
        }
        open.backend.disconnect().ok();
        open.engine.send(Msg::Pause);
        if let Err(error) = open.host.retire() {
            log::warn!("closing the project: {error:#}");
        }
    }
}

impl Open {
    pub fn snapshot(&self) -> Result<Value> {
        snapshot(&self.host, &self.shared)
    }

    pub fn project(&self) -> Result<Project> {
        Ok(self.host.session.state()?.project)
    }

    pub fn check_epoch(&self, epoch: Option<&str>) -> Result<()> {
        let current = self.host.session.stamp().session_epoch;
        ensure!(epoch.is_none_or(|e| e == current), "EPOCH_CHANGED: another project is open now");
        Ok(())
    }

    /// Applies `cmds` as one undo step, or into the step before when it had the same `key`; the snapshot selects the
    /// clips the edit made.
    pub fn edit(&self, cmds: Vec<EditCmd>, key: Option<&str>, epoch: Option<&str>) -> Result<Value> {
        self.check_epoch(epoch)?;
        let result = self.host.session.edit(cmds, key.map(str::to_owned), Expect::default())?;
        let mut snapshot = self.snapshot()?;
        snapshot["select"] = json!(result.outcome.select);
        Ok(snapshot)
    }

    /// Takes the newest step back, or makes it again; the snapshot's `step` names it.
    pub fn undo(&self, redo: bool, epoch: Option<&str>) -> Result<Value> {
        self.check_epoch(epoch)?;
        let step = self.host.session.peek(redo);
        if redo {
            self.host.session.redo()?
        } else {
            self.host.session.undo()?
        };
        let mut snapshot = self.snapshot()?;
        snapshot["step"] = json!(step.map(|step| json!({ "label": step.label, "ai": step.ai })));
        Ok(snapshot)
    }

    /// Opens another timeline of the project, paused at its start.
    pub fn show_timeline(&self, timeline_id: &str) -> Result<Value> {
        self.host.session.open_timeline(timeline_id)?;
        self.engine.send(Msg::Pause);
        self.engine.send(Msg::Project(Arc::new(self.project()?)));
        self.engine.send(Msg::Seek(0));
        self.snapshot()
    }

    /// Answers what to do with an AI edit that did not finish: keep what it changed, or go back to before it.
    pub fn resolve_recovery(&self, restore: bool, epoch: Option<&str>) -> Result<Value> {
        self.check_epoch(epoch)?;
        let action = if restore { RecoveryAction::Restore } else { RecoveryAction::Keep };
        self.host.session.resolve_recovery(action)?;
        self.snapshot()
    }

    /// Runs one of the agents' tools for the editor, with the same checks and the same result an agent gets.
    pub fn tool(&self, name: &str, args: Value) -> Result<Value> {
        Ok(serde_json::to_value(self.backend.answer(name, args))?)
    }

    pub fn preview(&self, msg: Msg) -> Result<Value> {
        self.engine.send(msg);
        Ok(Value::Null)
    }

    /// Silences playback while its clock runs on; the project and the export keep their sound.
    pub fn mute(&self, on: bool) {
        self.engine.muted.store(on, Ordering::Relaxed);
    }
}

fn snapshot(host: &Host, shared: &Shared) -> Result<Value> {
    let mut value = serde_json::to_value(host.session.snapshot(Vec::new(), None)?)?;
    let revision = value["revision"].as_u64().unwrap_or(0);
    value["saved"] = json!(revision <= shared.saved.load(Ordering::Acquire));
    Ok(value)
}

/// Turns the session's events into the shell's: the project after every change, from the editor, a job or an
/// agent, what is saved, and the agents' jobs. Has the style learn from the user's edits once they rest.
fn pump(rx: Receiver<SessionEvent>, host: Weak<Host>, engine: Arc<Engine>, shared: Arc<Shared>) {
    let spawned = std::thread::Builder::new().name("session-events".into()).spawn(move || {
        let mut run = None;
        loop {
            let due = *shared.learn_at.lock().unwrap();
            let next = match due {
                Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let Some(host) = host.upgrade() else { break };
            let event = match next {
                Ok(event) => event,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    // Closing the project may have taken it meanwhile.
                    if shared.learn_at.lock().unwrap().take().is_some() {
                        learn_edits(&host);
                    }
                    continue;
                }
            };
            if !shared.alive.load(Ordering::Acquire) {
                continue;
            }
            if let SessionEvent::Run(Some(begun)) = &event {
                run = Some(begun.clone());
            }
            if let SessionEvent::Changed { origin, .. } = &event
                && matches!(origin, Origin::User | Origin::Undo | Origin::Redo | Origin::Restore)
            {
                *shared.learn_at.lock().unwrap() = Some(Instant::now() + LEARN_AFTER);
            }
            match event {
                SessionEvent::Changed { .. } | SessionEvent::Run(_) => {
                    if let Ok(state) = host.session.state() {
                        let project = Arc::new(state.project);
                        jobs::name_project(&project.name);
                        nuzky_core::telemetry::forget_names(&project);
                        prepare::go_on();
                        if !shared.alive.load(Ordering::Acquire) {
                            continue;
                        }
                        engine.send(Msg::Project(project));
                    }
                    if let Ok(snapshot) = snapshot(&host, &shared) {
                        emit("project", &snapshot, &[]);
                    }
                }
                SessionEvent::Saved { revision, error } => {
                    if error.is_none() {
                        shared.saved.fetch_max(revision, Ordering::AcqRel);
                    }
                    emit("saved", &json!({ "revision": revision, "error": error }), &[]);
                }
                SessionEvent::Job { id, kind, status, progress, error } => {
                    let done = status != "running";
                    if done {
                        log::info!(
                            "agent:{id} {kind} {status}{}",
                            error.as_deref().map(|e| format!(": {e}")).unwrap_or_default()
                        );
                    }
                    emit(
                        "job",
                        &json!({
                            "id": format!("agent:{id}"), "kind": kind, "progress": progress, "done": done,
                            "cancelled": status == "cancelled", "error": error,
                        }),
                        &[],
                    );
                    if kind == "export" && status == "done" {
                        assistant::exported(&host, &id);
                    }
                }
                SessionEvent::TranscriptsChanged => emit("transcripts", &Value::Null, &[]),
                SessionEvent::Tool { name } => emit("tool", &json!({ "name": name }), &[]),
                SessionEvent::RunSummary { run_id, changes, step, changed } => {
                    // None for a card already shown, whose last run the agent took back.
                    let label = run.take_if(|run| run.run_id == run_id).map(|run| run.label);
                    assistant::run_ended(&host, step, label, changes, changed);
                }
            }
        }
    });
    if let Err(error) = spawned {
        log::warn!("session events: {error}");
    }
}

/// Where the preview reports: the shell, which shows frames in a native layer.
struct Shell(Arc<Shared>);

impl Shell {
    /// The player ends on threads of its own, so it may still speak of a project that is closed.
    fn tell(&self, kind: &str, value: &Value, data: &[u8]) {
        if self.0.alive.load(Ordering::Acquire) {
            emit(kind, value, data);
        }
    }
}

impl Events for Shell {
    fn transport(&self, transport: Transport) {
        self.tell("transport", &serde_json::to_value(transport).unwrap_or_default(), &[]);
    }

    fn error(&self, error: Option<&str>) {
        self.tell("previewError", &json!({ "message": error }), &[]);
    }

    fn effects_skipped(&self, names: &[String]) {
        emit("effectsSkipped", &json!({ "names": names }), &[]);
    }
}

impl FrameSink for Shell {
    fn publish(&self, width: u32, height: u32, flags: u32, t_us: i64, due: Instant, generation: u32, rgba: &[u8]) {
        let delay = due.saturating_duration_since(Instant::now()).as_secs_f64();
        let info = json!({
            "width": width, "height": height, "tUs": t_us, "delay": delay, "generation": generation,
            "playing": flags & FLAG_PLAYING != 0,
        });
        self.tell("frame", &info, rgba);
    }
}

//! The open project: its session, the tools agents use on it, the preview, and the events the shell hears.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use nuzky_core::prepare::People;
use nuzky_engine::audio::{chains, has_audio};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::level;
use nuzky_engine::model::{ClipContent, Project};
use nuzky_mcp::{Access, Backend, Client};
use nuzky_preview::{Engine, Events, FLAG_PLAYING, FrameSink, Msg, Transport};
use nuzky_session::host::Host;
use nuzky_session::{Expect, RecoveryAction, SessionEvent, store};
use serde_json::{Value, json};

use crate::{App, emit, jobs};

pub struct Open {
    pub host: Arc<Host>,
    pub path: PathBuf,
    backend: Backend,
    engine: Arc<Engine>,
    shared: Arc<Shared>,
}

/// What the open project's event pump shares with calls: whether this project is still the open one, and what is
/// saved.
struct Shared {
    alive: AtomicBool,
    saved: AtomicU64,
    preparing: Mutex<HashSet<PathBuf>>,
    /// The files whose person could not be found, by path.
    matte_failed: Mutex<HashSet<String>>,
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
            closing.iter().any(|(closed, _)| closed == path)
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

pub fn open(app: &mut App, path: &Path) -> Result<Value> {
    close(app);
    crate::work::relocate(path)?;
    let (tx, rx) = channel();
    let session = store::open(path, Some(tx))?;
    session.mark_opened().ok();
    let host = Arc::new(Host::new(session, app.cache.clone())?);
    let backend = Backend::shared(host.clone(), path, Client { id: new_id(), access: Access::Write })?;
    let project = Arc::new(host.session.state()?.project);
    let engine = Arc::new(Engine::start(
        Shell,
        Arc::new(Shell),
        project.clone(),
        app.cache.clone(),
        nuzky_preview::renderer(app.cache.clone()),
    ));
    let shared = Arc::new(Shared {
        alive: AtomicBool::new(true),
        saved: AtomicU64::new(host.session.state()?.stamp.revision),
        preparing: Mutex::default(),
        matte_failed: Mutex::default(),
    });
    prepare_sound(&shared, &project, &app.cache);
    prepare_mattes(&shared, &engine, &project, &app.cache);
    pump(rx, Arc::downgrade(&host), engine.clone(), shared.clone(), app.cache.clone());
    let open = Open { host, path: path.to_owned(), backend, engine, shared };
    let snapshot = open.snapshot()?;
    app.open = Some(open);
    Ok(snapshot)
}

/// Lets go of the open project: its jobs finish or stop on another thread, and its edits are saved.
pub fn close(app: &mut App) {
    if let Some(open) = app.open.take() {
        log::info!("closing {}", open.path.display());
        crate::ai::stop_all();
        jobs::cancel_project();
        CLOSING.lock().unwrap().push((open.path.clone(), Arc::downgrade(&open.host)));
        open.shared.alive.store(false, Ordering::Release);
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
}

fn snapshot(host: &Host, shared: &Shared) -> Result<Value> {
    let mut value = serde_json::to_value(host.session.snapshot(Vec::new(), None)?)?;
    let revision = value["revision"].as_u64().unwrap_or(0);
    value["saved"] = json!(revision <= shared.saved.load(Ordering::Acquire));
    Ok(value)
}

/// Turns the session's events into the shell's: the project after every change, from the editor, a job or an
/// agent, what is saved, and the agents' jobs.
fn pump(rx: Receiver<SessionEvent>, host: Weak<Host>, engine: Arc<Engine>, shared: Arc<Shared>, cache: PathBuf) {
    let spawned = std::thread::Builder::new().name("session-events".into()).spawn(move || {
        while let Ok(event) = rx.recv() {
            let Some(host) = host.upgrade() else { break };
            if !shared.alive.load(Ordering::Acquire) {
                continue;
            }
            match event {
                SessionEvent::Changed { .. } | SessionEvent::Run(_) => {
                    if let Ok(state) = host.session.state() {
                        let project = Arc::new(state.project);
                        prepare_sound(&shared, &project, &cache);
                        mattes_of_open();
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
                }
                SessionEvent::TranscriptsChanged => emit("transcripts", &Value::Null, &[]),
                SessionEvent::Tool { name } => emit("tool", &json!({ "name": name }), &[]),
                SessionEvent::RunSummary { .. } => {}
            }
        }
    });
    if let Err(error) = spawned {
        log::warn!("session events: {error}");
    }
}

/// Decodes the sound of each file on the timeline once into the cache, which playback and export mix from, with
/// Clean voice and Reduce echo where a clip asks for them, and measures it for Match loudness and Even out volume;
/// playback uses the plain sound until they are made.
fn prepare_sound(shared: &Arc<Shared>, project: &Project, cache: &Path) {
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
        let Some(asset) = project.asset(asset_id).filter(|a| has_audio(a) && Path::new(&a.path).is_file()) else {
            continue;
        };
        let (chains, measured) = chains(clip);
        for chain in chains {
            let sound = chain.path(cache, asset);
            let target = if measured { level::blocks_path(&sound) } else { sound };
            if target.exists() || !shared.preparing.lock().unwrap().insert(target.clone()) {
                continue;
            }
            let (asset, cache, shared) = (asset.clone(), cache.to_path_buf(), shared.clone());
            jobs::spawn("audio", move |cancel, report| {
                let mut progress = |part| {
                    report(part, "Preparing sound");
                    jobs::check(cancel)
                };
                let made = chain
                    .ensure(&cache, &asset, &mut progress)
                    .and_then(|sound| if measured { level::ensure_blocks(&sound, &mut progress) } else { Ok(sound) });
                shared.preparing.lock().unwrap().remove(&target);
                made.map(|_| Value::Null)
            })
            .ok();
        }
    }
}

/// Finds the person in the frames that clips with a background show, as a job per file, one file at a time
/// (`nuzky_core::prepare::People`); the preview shows them as recorded until then and switches as parts get done. A
/// job no clip needs any more stops, nothing starts while the person model is missing, and a file that failed is not
/// tried again while the project is open.
fn prepare_mattes(shared: &Arc<Shared>, engine: &Arc<Engine>, project: &Project, cache: &Path) {
    let failed = shared.matte_failed.lock().unwrap().clone();
    for (asset, chunks) in People::Mattes.to_prepare(project, cache, &jobs::JOBS, &failed) {
        let key = format!("{}:{}", People::Mattes.kind(), asset.path);
        let id = format!("{}:{}", People::Mattes.kind(), new_id());
        let (shared, engine, cache) = (shared.clone(), engine.clone(), cache.to_path_buf());
        let work = move |cancel: &AtomicBool, report: jobs::Report| {
            let mut drawn = Instant::now();
            let result = People::Mattes.prepare(&asset, &chunks, &cache, cancel, &mut |part| {
                report(part, "Finding the person");
                if drawn.elapsed() > Duration::from_secs(1) {
                    drawn = Instant::now();
                    engine.send(Msg::Redraw);
                }
            });
            engine.send(Msg::Redraw);
            if result.is_err() && !cancel.load(Ordering::Relaxed) {
                shared.matte_failed.lock().unwrap().insert(asset.path.clone());
            }
            result.map(|()| Value::Null)
        };
        jobs::spawn_as(key, id, "matte", work, mattes_of_open).ok();
    }
}

/// Goes on finding the person in the open project once a job let go of the slot: the next file was waiting for it,
/// the background came back or changed meanwhile, or another project opened.
fn mattes_of_open() {
    let guard = crate::APP.lock().unwrap();
    let Some(app) = guard.as_ref() else { return };
    if let Some(open) = &app.open
        && let Ok(state) = open.host.session.state()
    {
        prepare_mattes(&open.shared, &open.engine, &state.project, &app.cache);
    }
}

/// Where the preview reports: the shell, which shows frames in a native layer.
struct Shell;

impl Events for Shell {
    fn transport(&self, transport: Transport) {
        emit("transport", &serde_json::to_value(transport).unwrap_or_default(), &[]);
    }

    fn error(&self, error: Option<&str>) {
        emit("previewError", &json!({ "message": error }), &[]);
    }
}

impl FrameSink for Shell {
    fn publish(&self, width: u32, height: u32, flags: u32, t_us: i64, due: Instant, generation: u32, rgba: &[u8]) {
        let delay = due.saturating_duration_since(Instant::now()).as_secs_f64();
        let info = json!({
            "width": width, "height": height, "tUs": t_us, "delay": delay, "generation": generation,
            "playing": flags & FLAG_PLAYING != 0,
        });
        emit("frame", &info, rgba);
    }
}

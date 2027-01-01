mod account;
#[cfg(test)]
mod acl_tests;
mod agent_panel;
mod attachments;
mod awake;
mod beats;
mod broll;
mod caption_styles;
mod chatgpt;
mod clicks;
#[cfg(test)]
mod commands;
mod connect;
mod cover;
#[cfg(debug_assertions)]
mod dev_port;
mod diagnostics;
mod dub;
mod editors;
mod engine;
mod export_destination;
#[cfg(target_os = "macos")]
mod file_dialogs;
#[cfg(target_os = "macos")]
mod full_screen;
mod glossary;
mod jobs;
mod library;
mod luts;
mod model_question;
mod nearby;
#[cfg(windows)]
mod one_window;
mod own_voice;
mod pauses;
mod picker;
mod plugins;
#[cfg(target_os = "linux")]
mod portal;
mod preview_server;
mod preview_window;
mod read_aloud;
mod recap;
mod reels;
mod remote;
mod screen;
#[cfg(windows)]
mod session_end;
mod shortcuts;
#[cfg(windows)]
mod small_window;
mod sounds;
mod source_preview;
mod stickers;
mod storage;
mod store;
mod style;
mod sync;
#[cfg(target_os = "linux")]
pub mod system_libva;
mod teams;
mod telemetry;
mod templates;
pub mod terminal;
#[cfg(all(target_os = "macos", debug_assertions))]
pub mod test_bridge;
mod tiles;
mod transcripts;
#[cfg(test)]
mod typescript;
mod updates;
mod voiceover;
#[cfg(windows)]
mod webview_recovery;
mod youtube_videos;
mod zooms;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};

use nuzky_engine::Project;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::export::FormatOffer;
use nuzky_engine::media::{probe, unplayable_sound};
use nuzky_session::{Expect, Origin, ProjectSession, RecoveryAction, SessionEvent, host::Host};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use engine::{Engine, Msg, Transport};
use nuzky_core::thumbs::{self, Filmstrip};
use nuzky_core::timeline::{self, LayerBounds, ProjectVersion};
use preview_server::PreviewServer;
use store::ProjectSummary;

pub struct AppState {
    app: AppHandle,
    session: Mutex<OpenSession>,
    engine: Engine,
    preview_url: String,
    preview: Arc<PreviewServer>,
    cache_dir: PathBuf,
    jobs: nuzky_core::jobs::Jobs,
    /// Sound caches whose extraction failed, not retried on every edit; a changed file gets a new one.
    audio_failed: Mutex<std::collections::HashSet<PathBuf>>,
    /// Files whose person could not be found, by path; not tried again until the app restarts.
    matte_failed: Mutex<std::collections::HashSet<String>>,
    /// Files whose eyes could not be measured, by path; not tried again until the app restarts.
    eyes_failed: Mutex<std::collections::HashSet<String>>,
    /// Files whose camera motion could not be measured, by path; not tried again until the app restarts.
    motion_failed: Mutex<std::collections::HashSet<String>>,
    /// Files whose enhanced copy could not be made.
    copies_failed: Mutex<std::collections::HashSet<String>>,
    /// Files whose objects are not followed: following failed, or the user stopped it.
    objects_skipped: Mutex<std::collections::HashSet<String>>,
    /// Preview proxies not to make: of video that decodes fast enough, that failed or that the user stopped.
    proxy_skipped: Mutex<std::collections::HashSet<PathBuf>>,
    /// The files told last in `proxy-queue`.
    proxy_queue: Mutex<Vec<String>>,
    /// Saving failed when the window was closed; the next close quits without retrying the warning.
    close_failed: AtomicBool,
    /// The user agreed to cancel running work when closing the window.
    quit_confirmed: AtomicBool,
    /// The editor is shown, so closing the window goes back to the projects instead of quitting.
    editor_shown: AtomicBool,
    thumbs: Mutex<HashMap<String, String>>,
    filmstrips: Mutex<HashMap<String, Filmstrip>>,
    /// Caps filmstrips made at once without holding up thumbnails.
    filmstrip_limit: Limit,
    preview_locks: Mutex<HashMap<String, PreviewLock>>,
    bounds_text: Mutex<Option<nuzky_engine::text::TextRenderer>>,
    covers: Mutex<cover::Covers>,
    tiles: tiles::Tiles,
    /// Why the most recent project was not opened at startup.
    startup_notice: Option<String>,
    library: Arc<library::Library>,
    sounds: sounds::Sounds,
    beat_cuts: nuzky_core::beats::BeatCuts,
    pauses: nuzky_core::pauses::Pauses,
    youtube: youtube_videos::YoutubeVideos,
    screen: screen::ScreenRecorder,
    voiceover: nuzky_core::voiceover::Recorder,
    own_voices: nuzky_core::own_voice::OwnVoices,
    source_preview: Mutex<Option<(Engine, String)>>,
    plugin_preview: Mutex<Arc<AtomicBool>>,
    /// The latest `preview_edits` request, so one arriving after a newer one is dropped.
    edit_preview: Mutex<u64>,
    /// The project `pauses::preview_captions` drew last, with its session.
    caption_preview: Mutex<Option<(Option<String>, Arc<nuzky_engine::Project>)>>,
    /// The height `pauses::place_captions` found, with its session.
    caption_height: Mutex<Option<(Option<String>, Option<f32>)>>,
    gallery: plugins::GalleryState,
    /// What the last learning from imported timelines learned, by job, until the creator uses it,
    /// with the version of the style its EDIT.md was shown over.
    timeline_lessons: Mutex<Option<(String, Vec<nuzky_mcp::style::Evidence>, u64)>>,
    /// What the latest template measured, by the job that measured it.
    template: Mutex<Option<(String, nuzky_analysis::style::Template)>>,
}

/// Per asset id: the source file its cached previews show, and a lock for decoding each kind of preview. Each kind
/// has its own, so the thumbnail, which takes one frame, never waits for the filmstrip, which can take seconds.
struct PreviewLock {
    source: String,
    thumb: Arc<Mutex<()>>,
    strip: Arc<Mutex<()>>,
}

/// Filmstrip decodes running at once, apart from thumbnails so a burst of strips does not starve them.
const FILMSTRIPS_AT_ONCE: usize = 2;

/// Caps how many jobs hold a slot at once. The slot is freed when its guard drops.
struct Limit {
    capacity: usize,
    running: Mutex<usize>,
    freed: Condvar,
}

struct LimitGuard<'a> {
    limit: &'a Limit,
}

impl Limit {
    fn new(capacity: usize) -> Self {
        Self { capacity: capacity.max(1), running: Mutex::new(0), freed: Condvar::new() }
    }

    fn acquire(&self) -> LimitGuard<'_> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        while *running >= self.capacity {
            running = self.freed.wait(running).unwrap_or_else(|e| e.into_inner());
        }
        *running += 1;
        LimitGuard { limit: self }
    }
}

impl Drop for LimitGuard<'_> {
    fn drop(&mut self) {
        let mut running = self.limit.running.lock().unwrap_or_else(|e| e.into_inner());
        *running -= 1;
        self.limit.freed.notify_one();
    }
}

pub use nuzky_session::{HistoryPeek, Snapshot};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    limits: nuzky_engine::edit::Limits,
    snapshot: Snapshot,
    preview_url: String,
    transport: Transport,
    /// Why the preview could not start, when it failed before the UI listened.
    engine_error: Option<String>,
    /// Why the most recent project was not opened, when another one opened instead.
    startup_notice: Option<String>,
    version: String,
    /// False when `NUZKY_NO_UPDATE_CHECK=1` or Flathub updates this copy: Nuzky then never asks whether a newer version
    /// exists.
    update_checks: bool,
    update_way: updates::Way,
    /// In a Flatpak that keeps the computer's programs from Nuzky, the command that lets it start them.
    allow_programs: Option<String>,
    /// The Nuzky that ran before this one ended without quitting.
    crashed: bool,
    /// Help improve Nuzky: what the person allowed and whether it was asked.
    telemetry: telemetry::TelemetryStatus,
    /// What the Nuzky before this one left when it restarted to update (`restartToUpdate` in src/lib/updates.ts).
    update_note: Option<String>,
    /// The files that may still need a preview copy, first told before the UI listened.
    proxy_queue: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    snapshot: Snapshot,
    added: Vec<String>,
    failed: Vec<ImportFailure>,
    /// Videos added without sound, and why their sound cannot play.
    silent: Vec<ImportFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFailure {
    path: String,
    error: String,
}

#[global_allocator]
static ALLOCATOR: nuzky_core::crash::Allocator = nuzky_core::crash::Allocator;

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

struct OpenSession {
    host: Arc<Host>,
    listener: Option<nuzky_mcp::ipc::Listener>,
    bridge_error: Option<String>,
    path: PathBuf,
    stopped: Arc<AtomicBool>,
    /// When to learn the creator's style from their edits of an AI's cut.
    learn_at: Arc<Mutex<Option<std::time::Instant>>>,
    /// What the editor shows in place of the project: an agent's copy or a version, with the project's revision then.
    shown: Option<(u64, Project)>,
}

fn lock_session<'a>(
    session: &'a Mutex<OpenSession>,
    expected_epoch: Option<&str>,
) -> CmdResult<std::sync::MutexGuard<'a, OpenSession>> {
    let current = session.lock().unwrap();
    if let Some(epoch) = expected_epoch
        && current.host.session.stamp().session_epoch != epoch
    {
        return Err("EPOCH_CHANGED: another project is open".into());
    }
    Ok(current)
}

/// Projects this app opened. A closed project keeps its lock until its jobs end.
static HOSTS: Mutex<Vec<(PathBuf, std::sync::Weak<Host>)>> = Mutex::new(Vec::new());

impl OpenSession {
    fn open(path: PathBuf) -> anyhow::Result<(Self, Receiver<SessionEvent>)> {
        Self::open_as(path, false)
    }

    /// Without the project's lock and agents, and never saving it: for a project a newer Nuzky saved.
    fn open_as(path: PathBuf, read_only: bool) -> anyhow::Result<(Self, Receiver<SessionEvent>)> {
        // The home screen and the editor compare projects by this path.
        let path = dunce::canonicalize(&path).unwrap_or(path);
        {
            let canonical = path.clone();
            let mut hosts = HOSTS.lock().unwrap();
            hosts.retain(|(_, host)| host.strong_count() > 0);
            anyhow::ensure!(
                !hosts.iter().any(|(open, _)| open == &canonical),
                "Nuzky is still finishing background work on this project. Try again in a few seconds."
            );
        }
        let (tx, rx) = mpsc::channel();
        let session = if read_only {
            ProjectSession::open(&path, nuzky_session::Mode::ReadOnly, Some(tx))?
        } else {
            store::open(&path, Some(tx))?
        };
        let host = Arc::new(Host::new(session, store::cache_dir())?);
        host.session.keep_awake_with(Arc::new(|| Box::new(awake::hold())));
        let held = if read_only { host.session.path() } else { host.session.locked_path()? };
        HOSTS.lock().unwrap().push((held, Arc::downgrade(&host)));
        let mut session = Self {
            host,
            listener: None,
            bridge_error: None,
            path,
            stopped: Arc::new(AtomicBool::new(false)),
            learn_at: Arc::default(),
            shown: None,
        };
        if !read_only {
            session.start_bridge();
        }
        Ok((session, rx))
    }

    /// The project stays open for editing when the live agent bridge cannot start.
    fn start_bridge(&mut self) {
        match nuzky_mcp::ipc::Listener::start(self.host.clone(), connect::access_flag()) {
            Ok(listener) => {
                self.listener = Some(listener);
                self.bridge_error = None;
            }
            Err(error) => {
                log::error!("Agent bridge unavailable: {error:#}");
                self.bridge_error = Some(format!("{error:#}"));
            }
        }
    }

    fn close_ipc(&mut self) {
        self.listener.take();
    }

    fn prepare_switch(&mut self) -> anyhow::Result<()> {
        self.close_ipc();
        if let Err(error) = self.host.session.disconnect() {
            self.start_bridge();
            return Err(error);
        }
        Ok(())
    }

    /// The project as the editor shows it. A change to the project itself ends what was shown in its place.
    fn shown_project(&self) -> CmdResult<Project> {
        let state = self.host.session.state().map_err(err)?;
        Ok(match &self.shown {
            Some((revision, project)) if *revision == state.stamp.revision => project.clone(),
            _ => state.project,
        })
    }

    fn snapshot(&self, select: Vec<String>) -> CmdResult<Snapshot> {
        self.host.session.snapshot(select, self.bridge_error.clone()).map_err(err)
    }

    fn start_pump(&self, app: AppHandle, rx: Receiver<SessionEvent>) {
        let stopped = self.stopped.clone();
        let learn_at = self.learn_at.clone();
        let session = Arc::downgrade(&self.host);
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let due = {
                    let mut at = learn_at.lock().unwrap();
                    at.take_if(|at| *at <= std::time::Instant::now()).is_some()
                };
                if due && let Some(host) = session.upgrade() {
                    style::learn_edits(&host);
                }
                let event = match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                    Ok(event) => event,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                };
                let state = app.state::<AppState>();
                let current = state.session.lock().unwrap();
                if stopped.load(Ordering::Acquire) || !session.ptr_eq(&Arc::downgrade(&current.host)) {
                    break;
                }
                match event {
                    SessionEvent::Job { id, kind, status, progress, error } => {
                        if status != "running" {
                            log::info!(target: "action", "ai job {kind} {status}");
                        }
                        let label = match kind {
                            "transcription" => "Transcribing",
                            "export" => "Exporting",
                            "activity" => "Scanning picture and sound",
                            "analysis" => "Analysing media",
                            "segment" | "matte" | "glance" => "Finding the person",
                            "object" => "Following the object",
                            "reframe" => "Reframing",
                            "split-sound" => "Splitting voice and background",
                            "map" => "Looking at your videos",
                            "plugin" => "Running a plugin",
                            _ => "Working",
                        };
                        app.emit(
                            "job",
                            jobs::JobEvent {
                                id: format!("agent:{id}"),
                                kind: "agent",
                                label: label.into(),
                                status,
                                progress,
                                phase: None,
                                message: error,
                                output: None,
                                files: Vec::new(),
                            },
                        )
                        .ok();
                    }
                    SessionEvent::TranscriptsChanged => {
                        app.emit("transcripts-changed", ()).ok();
                    }
                    SessionEvent::Changed { origin, .. } => {
                        if matches!(origin, Origin::User | Origin::Undo | Origin::Redo | Origin::Restore) {
                            *learn_at.lock().unwrap() = Some(std::time::Instant::now() + style::LEARN_AFTER);
                        }
                        if let (Ok(snap), Ok(shown)) = (current.snapshot(Vec::new()), current.shown_project()) {
                            state.publish_project(&shown);
                            // Media an agent added, or rebound to another file under the same id,
                            // needs its sound prepared too; prepared sources are skipped.
                            jobs::prepare_media(&state, &shown);
                            // User edits already return this snapshot; agent undo also reaches the UI.
                            if !matches!(origin, Origin::User | Origin::Opened) {
                                app.emit("project-changed", snap).ok();
                            }
                        }
                    }
                    SessionEvent::Saved { revision, error } => {
                        app.emit("saved", store::SavedEvent { revision, error }).ok();
                    }
                    SessionEvent::RunSummary { changes, step: run_id, changed, .. } => {
                        let count = nuzky_core::recap::Count::start(&run_id);
                        app.emit(
                            "run-summary",
                            serde_json::json!({ "runId": run_id, "changes": changes, "changed": changed, "cut": false }),
                        )
                        .ok();
                        // What the cut removed reads the history and the transcripts, so it follows a moment later,
                        // never holding up the end of the run.
                        let (host, app) = (current.host.clone(), app.clone());
                        std::thread::spawn(move || {
                            let (changes, cut) = match nuzky_core::recap::run_changes(&host, &run_id, changes) {
                                Ok(counted) => counted,
                                Err(error) => return log::warn!("Cannot count what run {run_id} cut: {error:#}"),
                            };
                            // Another project opened meanwhile has its own runs.
                            if !Arc::ptr_eq(&host, &app.state::<AppState>().session.lock().unwrap().host) {
                                return;
                            }
                            count.tell(|| {
                                let summary = serde_json::json!({ "runId": run_id, "changes": changes, "changed": changed, "cut": cut });
                                app.emit("run-summary", summary).ok();
                            });
                        });
                    }
                    SessionEvent::Tool { name } => {
                        app.emit("agent-tool", name).ok();
                    }
                    SessionEvent::Run(run) => {
                        app.emit("run-changed", run.map(|run| run.label)).ok();
                        if let Ok(snap) = current.snapshot(Vec::new()) {
                            app.emit("project-changed", snap).ok();
                        }
                    }
                }
            }
        });
    }
}

impl Drop for OpenSession {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        // Edits waiting to be learned are learned as the project closes, without making it wait.
        if self.learn_at.lock().unwrap().take().is_some() {
            style::learn_edits(&self.host);
        }
        self.close_ipc();
        if let Err(error) = self.host.retire() {
            log::error!("{error:#}");
        }
    }
}

impl AppState {
    /// The project as the editor shows it, which can be an agent's copy or a version.
    fn project(&self) -> CmdResult<Project> {
        self.session.lock().unwrap().shown_project()
    }

    fn publish_project(&self, project: &Project) {
        // Previews stay while their asset id still names the same file; an id rebound to other
        // media, by removal and re-adding in one batch, is decoded again.
        let mut locks = self.preview_locks.lock().unwrap();
        locks.retain(|id, entry| project.asset(id).is_some_and(|asset| asset.path == entry.source));
        self.thumbs.lock().unwrap().retain(|id, _| locks.contains_key(id));
        self.filmstrips.lock().unwrap().retain(|id, _| locks.contains_key(id));
        drop(locks);
        self.engine.send(Msg::Project(Arc::new(project.clone())));
        preview_window::publish(&self.app, project);
        telemetry::forget_names(project);
    }

    fn apply_batch(
        &self,
        cmds: Vec<EditCmd>,
        coalesce: Option<String>,
        expect: Expect,
        expected_epoch: Option<&str>,
    ) -> CmdResult<Snapshot> {
        let current = lock_session(&self.session, expected_epoch)?;
        let result = current.host.session.edit(cmds, coalesce, expect).map_err(err)?;
        current.snapshot(result.outcome.select)
    }

    /// For edits of an async command: the timeline open now, where they land also when the user goes to another one
    /// while the command works.
    pub(crate) fn here(&self) -> CmdResult<Expect> {
        Ok(self.session.lock().unwrap().host.session.state().map_err(err)?.same_timeline())
    }

    fn asset_preview<T: Clone>(
        &self,
        asset_id: &str,
        cache: &Mutex<HashMap<String, T>>,
        kind: fn(&PreviewLock) -> &Arc<Mutex<()>>,
        decode: impl FnOnce(&nuzky_engine::model::Asset) -> anyhow::Result<Option<T>>,
    ) -> CmdResult<Option<T>> {
        let (asset, lock) = {
            let current = self.session.lock().unwrap();
            let Some(asset) = current.shown_project()?.asset(asset_id).cloned() else {
                return Ok(None);
            };
            let mut locks = self.preview_locks.lock().unwrap();
            if locks.get(asset_id).is_some_and(|entry| entry.source != asset.path) {
                locks.remove(asset_id);
                self.thumbs.lock().unwrap().remove(asset_id);
                self.filmstrips.lock().unwrap().remove(asset_id);
            }
            let entry = locks.entry(asset_id.into()).or_insert_with(|| PreviewLock {
                source: asset.path.clone(),
                thumb: Arc::default(),
                strip: Arc::default(),
            });
            let lock = kind(entry).clone();
            (asset, lock)
        };
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        {
            let _current = self.session.lock().unwrap();
            if !self
                .preview_locks
                .lock()
                .unwrap()
                .get(asset_id)
                .is_some_and(|current| Arc::ptr_eq(kind(current), &lock))
            {
                return Ok(None);
            }
            if let Some(value) = cache.lock().unwrap().get(asset_id) {
                return Ok(Some(value.clone()));
            }
        }
        let value = decode(&asset).map_err(err)?;
        let _current = self.session.lock().unwrap();
        // Removal or replacement invalidates in-flight decodes, even if the ID is reused.
        if !self.preview_locks.lock().unwrap().get(asset_id).is_some_and(|current| Arc::ptr_eq(kind(current), &lock)) {
            return Ok(None);
        }
        if let Some(value) = &value {
            cache.lock().unwrap().insert(asset_id.into(), value.clone());
        }
        Ok(value)
    }

    fn replace_project(&self, current: &mut OpenSession, path: PathBuf, read_only: bool) -> CmdResult<Snapshot> {
        let (next, rx) = OpenSession::open_as(path, read_only).map_err(err)?;
        let snap = next.snapshot(Vec::new())?;
        current.prepare_switch().map_err(err)?;
        self.jobs.stop_project_work(&snap.project);
        *current = next;
        self.source_preview.lock().unwrap().take();
        // The home screen and the startup picker list projects by modification time, so opening one is a change too.
        if !read_only && let Err(error) = current.host.session.mark_opened() {
            log::error!("Cannot mark the project opened: {error:#}");
        }
        self.thumbs.lock().unwrap().clear();
        self.filmstrips.lock().unwrap().clear();
        self.preview_locks.lock().unwrap().clear();
        self.engine.send(Msg::Seek(0));
        self.publish_project(&snap.project);
        current.start_pump(self.app.clone(), rx);
        jobs::prepare_media(self, &snap.project);
        Ok(snap)
    }
}

/// What was said about settings files kept aside since the last call, for the UI to show.
#[tauri::command]
fn settings_set_aside() -> Vec<String> {
    nuzky_session::take_set_aside()
}

#[tauri::command]
fn boot(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Boot> {
    // Taken first: a Nuzky that ended for its update did not crash.
    let update_note = updates::take_note();
    telemetry::booted();
    agent_panel::show_own(&state)?;
    Ok(Boot {
        limits: *nuzky_engine::edit::LIMITS,
        snapshot: state.session.lock().unwrap().snapshot(Vec::new())?,
        preview_url: state.preview_url.clone(),
        transport: *state.engine.transport.lock().unwrap(),
        engine_error: state.engine.error.lock().unwrap().clone(),
        startup_notice: state.startup_notice.clone(),
        version: app.package_info().version.to_string(),
        update_checks: updates::enabled(),
        update_way: updates::way(),
        allow_programs: nuzky_agent::sandbox()
            .filter(|sandbox| !sandbox.reaches_host)
            .map(nuzky_agent::Sandbox::allow_command),
        update_note,
        crashed: diagnostics::crashed_before(),
        telemetry: telemetry::status(),
        proxy_queue: state.proxy_queue.lock().unwrap().clone(),
    })
}

/// A UI flow keeps the window it set up: the size it chose on Linux, off every screen on macOS.
#[tauri::command]
fn maximize_window(window: tauri::Window) -> CmdResult<()> {
    if !preview_window::flow() {
        window.maximize().map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
fn set_editor_shown(shown: bool, state: State<AppState>) {
    state.editor_shown.store(shown, Ordering::Release);
}

#[tauri::command]
fn apply_edit(
    state: State<'_, AppState>,
    cmd: EditCmd,
    coalesce: Option<String>,
    expected_revision: Option<u64>,
    expected_speech_layout_key: Option<String>,
    timeline_id: Option<String>,
    expected_epoch: Option<String>,
) -> CmdResult<Snapshot> {
    state.apply_batch(
        vec![cmd],
        coalesce,
        Expect { revision: expected_revision, speech_layout_key: expected_speech_layout_key, timeline: timeline_id },
        expected_epoch.as_deref(),
    )
}

#[tauri::command]
fn apply_edits(
    state: State<'_, AppState>,
    cmds: Vec<EditCmd>,
    coalesce: Option<String>,
    expected_revision: Option<u64>,
    expected_speech_layout_key: Option<String>,
    timeline_id: Option<String>,
    expected_epoch: Option<String>,
) -> CmdResult<Snapshot> {
    state.apply_batch(
        cmds,
        coalesce,
        Expect { revision: expected_revision, speech_layout_key: expected_speech_layout_key, timeline: timeline_id },
        expected_epoch.as_deref(),
    )
}

/// Shows the project with `cmds` applied in the preview, without changing it or its history, as a style tile under
/// the pointer does; `None` shows the project again. Each request has a larger `id` than the one before, so one the
/// webview sent earlier but that arrives later is dropped. Edits that would not apply show the project as it is.
#[tauri::command]
fn preview_edits(
    state: State<'_, AppState>,
    id: u64,
    cmds: Option<Vec<EditCmd>>,
    expected_epoch: Option<String>,
) -> CmdResult<()> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    let mut last = state.edit_preview.lock().unwrap();
    if id <= *last {
        return Ok(());
    }
    *last = id;
    let project = current.shown_project()?;
    let shown = cmds.and_then(|cmds| timeline::with_edits(&project, cmds).ok()).unwrap_or(project);
    state.engine.send(Msg::Project(Arc::new(shown)));
    Ok(())
}

/// Opens another timeline of the project with the playhead at `at_us`, paused, which is no undo step.
#[tauri::command]
fn open_timeline(
    state: State<'_, AppState>,
    timeline_id: String,
    at_us: i64,
    expected_epoch: Option<String>,
) -> CmdResult<Snapshot> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    current.host.session.open_timeline(&timeline_id).map_err(err)?;
    // Together, so the preview goes straight to the frame at the playhead; the session's event publishes it again.
    state.engine.send(Msg::Pause);
    state.publish_project(&current.host.session.state().map_err(err)?.project);
    state.engine.send(Msg::Seek(at_us));
    current.snapshot(Vec::new())
}

#[tauri::command]
fn undo(state: State<'_, AppState>, expected_epoch: Option<String>, steps: Option<usize>) -> CmdResult<Snapshot> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    current.host.session.undo_steps(steps.unwrap_or(1)).map_err(err)?;
    current.snapshot(Vec::new())
}

#[tauri::command]
fn redo(state: State<'_, AppState>, expected_epoch: Option<String>) -> CmdResult<Snapshot> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    current.host.session.redo().map_err(err)?;
    current.snapshot(Vec::new())
}

/// The project an undo or redo step would restore, for the timeline to show before the click.
#[tauri::command]
fn peek_history(
    state: State<'_, AppState>,
    expected_epoch: Option<String>,
    redo: bool,
) -> CmdResult<Option<HistoryPeek>> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    Ok(current.host.session.peek(redo))
}

/// The newest `limit` versions, newest first.
#[tauri::command]
fn list_versions(state: State<'_, AppState>, limit: usize) -> CmdResult<Vec<ProjectVersion>> {
    timeline::versions(&state.session.lock().unwrap().host.session, limit).map_err(err)
}

/// Restores a kept version as one undo step.
#[tauri::command]
fn restore_version(state: State<'_, AppState>, index: u64, expected_epoch: Option<String>) -> CmdResult<Snapshot> {
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    current.host.session.undo_to(nuzky_session::Target::Index(index)).map_err(err)?;
    current.snapshot(Vec::new())
}

#[tauri::command]
fn set_ui_context(state: State<'_, AppState>, selection: Vec<String>, playhead_us: i64) {
    state.session.lock().unwrap().host.session.set_ui_context(selection, playhead_us);
}

/// Stop in the "AI is editing" bar: the run ends with its changes kept, as one undo step. With
/// `discard`, before opening another project, its changes are taken back instead.
#[tauri::command]
fn stop_run(
    state: State<'_, AppState>,
    panel: State<'_, agent_panel::AgentPanel>,
    expected_epoch: Option<String>,
    discard: Option<bool>,
) -> CmdResult<Snapshot> {
    // The AI panel's agent stops too, so it does not go on editing; before the session lock, never inside it.
    let action = if discard == Some(true) { nuzky_session::EndAction::Discard } else { nuzky_session::EndAction::Keep };
    let several = panel.team_works();
    panel.stop();
    // The user goes on with the project, not with the copy on show.
    agent_panel::show_own(&state)?;
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    match current.host.end_open_run(action) {
        // Several agents end their run themselves, with what they made until now.
        Err(error) if several && error.to_string().starts_with("INVALID_RUN") => {}
        ended => drop(ended.map_err(err)?),
    }
    // Their message takes several runs, of which only the last may be open.
    if several && discard == Some(true) {
        current.host.session.undo_message().map_err(err)?;
    }
    current.snapshot(Vec::new())
}

#[tauri::command]
fn resolve_recovery(state: State<'_, AppState>, action: String, expected_epoch: Option<String>) -> CmdResult<Snapshot> {
    let action = match action.as_str() {
        "keep" => RecoveryAction::Keep,
        "restore" => RecoveryAction::Restore,
        _ => return Err("Unknown recovery action".into()),
    };
    let current = lock_session(&state.session, expected_epoch.as_deref())?;
    current.host.session.resolve_recovery(action).map_err(err)?;
    current.snapshot(Vec::new())
}

/// A photo is decoded whole while it is read, so each one more takes memory for all its pixels.
const FILES_READ_AT_ONCE: usize = 4;

/// The media files that open, in the given order, why the others do not, and why videos among them open without
/// their sound.
async fn probe_media(
    paths: Vec<String>,
) -> CmdResult<(Vec<nuzky_engine::model::Asset>, Vec<ImportFailure>, Vec<ImportFailure>)> {
    let probed = tauri::async_runtime::spawn_blocking(move || {
        nuzky_core::jobs::several(paths, FILES_READ_AT_ONCE, |p| {
            // FFmpeg would open URLs and protocol prefixes; only local files are media.
            let local = nuzky_session::local_media_path(&p).and_then(|()| {
                let path = Path::new(&p);
                // A file dropped on the window comes with its place alone, which the sandbox does not see.
                anyhow::ensure!(
                    path.is_file() || nuzky_agent::hidden(path).is_none(),
                    "Flatpak doesn't let Nuzky open a file dropped from there. Choose it with Import media, or drop \
                         it from {}.",
                    nuzky_agent::videos()
                );
                anyhow::ensure!(path.is_file(), "{p} is not a file");
                Ok(())
            });
            let result = local.and_then(|()| probe(Path::new(&p), new_id()));
            let silent = match &result {
                Ok(a) if a.kind == nuzky_engine::model::AssetKind::Video && !a.has_audio => {
                    unplayable_sound(Path::new(&p)).ok().flatten()
                }
                _ => None,
            };
            (p, result, silent)
        })
    })
    .await
    .map_err(err)?;
    let (mut assets, mut failed, mut silent) = (Vec::new(), Vec::new(), Vec::new());
    for (path, result, why) in probed {
        if let Some(why) = why {
            silent.push(ImportFailure { path: path.clone(), error: why.into() });
        }
        match result {
            Ok(a) => assets.push(a),
            Err(e) => failed.push(ImportFailure { path, error: format!("{e:#}") }),
        }
    }
    nuzky_session::network::allow_picked(&assets).map_err(err)?;
    Ok((assets, failed, silent))
}

#[tauri::command]
async fn import_media(app: AppHandle, paths: Vec<String>, expected_epoch: Option<String>) -> CmdResult<ImportResult> {
    log::info!(target: "action", "import {} files", paths.len());
    let (assets, failed, silent) = probe_media(paths).await?;
    let state = app.state::<AppState>();
    let added: Vec<String> = assets.iter().map(|a| a.id.clone()).collect();
    let snapshot = if assets.is_empty() {
        lock_session(&state.session, expected_epoch.as_deref())?.snapshot(Vec::new())?
    } else {
        let snap = state.apply_batch(
            vec![EditCmd::AddAssets { assets }],
            None,
            Expect::default(),
            expected_epoch.as_deref(),
        )?;
        jobs::prepare_media(&state, &snap.project);
        snap
    };
    Ok(ImportResult { snapshot, added, failed, silent })
}

/// The media whose file is gone now, by id, as a folder renamed while the project was open leaves them.
#[tauri::command]
fn missing_media(state: State<'_, AppState>, expected_epoch: Option<String>) -> CmdResult<Vec<String>> {
    let project = lock_session(&state.session, expected_epoch.as_deref())?.host.session.state().map_err(err)?.project;
    Ok(nuzky_session::missing(&project))
}

/// When each of the media was recorded, by id, or null where nothing says so, as when its file is gone.
#[tauri::command]
async fn media_dates(
    state: State<'_, AppState>,
    asset_ids: Vec<String>,
    expected_epoch: Option<String>,
) -> CmdResult<HashMap<String, Option<nuzky_engine::capture::FileDate>>> {
    let project = lock_session(&state.session, expected_epoch.as_deref())?.host.session.state().map_err(err)?.project;
    tauri::async_runtime::spawn_blocking(move || {
        use nuzky_engine::model::{Asset, AssetKind};
        let wanted = project.assets.into_iter().filter(|a| asset_ids.contains(&a.id)).collect();
        nuzky_core::jobs::several(wanted, FILES_READ_AT_ONCE, |asset: Asset| {
            let photo = asset.kind == AssetKind::Image;
            (asset.id, nuzky_engine::capture::file_date(Path::new(&asset.path), photo))
        })
        .into_iter()
        .collect()
    })
    .await
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelinkResult {
    snapshot: Snapshot,
    /// The media pointed at the file the user picked, then the other missing media found with it.
    relinked: Vec<String>,
}

/// Points missing media at the file the user picked, and the project's other missing media at the files of the same
/// names found where it moved too, as one step.
#[tauri::command]
async fn relink_media(
    app: AppHandle,
    asset_id: String,
    path: String,
    expected_epoch: Option<String>,
) -> CmdResult<RelinkResult> {
    log::info!(target: "action", "relink media");
    let state = app.state::<AppState>();
    let project = lock_session(&state.session, expected_epoch.as_deref())?.host.session.state().map_err(err)?.project;
    let assets =
        tauri::async_runtime::spawn_blocking(move || nuzky_session::relink(&project, &asset_id, Path::new(&path)))
            .await
            .map_err(err)?
            .map_err(err)?;
    let relinked = assets.iter().map(|a| a.id.clone()).collect();
    let snapshot = state.apply_batch(
        vec![EditCmd::RelinkAssets { assets }],
        None,
        Expect::default(),
        expected_epoch.as_deref(),
    )?;
    jobs::prepare_media(&state, &snapshot.project);
    Ok(RelinkResult { snapshot, relinked })
}

#[tauri::command]
async fn thumbnail(app: AppHandle, asset_id: String) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.asset_preview(
            &asset_id,
            &state.thumbs,
            |locks| &locks.thumb,
            |asset| thumbs::thumbnail(&state.cache_dir, asset),
        )
    })
    .await
    .map_err(err)?
}

#[derive(serde::Serialize)]
struct WaveformPeaks {
    peaks: Vec<u8>,
    /// False while the sound is still being prepared: only the part decoded so far is there.
    complete: bool,
}

/// Waveform peaks `from..to` of an asset, or of its voice or background; the timeline asks for the blocks around what is on screen.
#[tauri::command]
async fn waveform(
    app: AppHandle,
    asset_id: String,
    stem: Option<nuzky_engine::model::Stem>,
    from: usize,
    to: usize,
) -> CmdResult<Option<WaveformPeaks>> {
    let state = app.state::<AppState>();
    let asset = state.project()?.asset(&asset_id).cloned();
    let Some(asset) = asset else { return Ok(None) };
    // Preparing this sound failed; nothing more will come.
    if state.audio_failed.lock().unwrap().contains(&nuzky_engine::audio::pcm_path(&state.cache_dir, &asset)) {
        return Ok(Some(WaveformPeaks { peaks: Vec::new(), complete: true }));
    }
    let cache = state.cache_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (peaks, complete) =
            nuzky_engine::audio::waveform_peaks(&cache, &asset, stem.unwrap_or_default(), from, to).ok()?;
        Some(WaveformPeaks { peaks, complete })
    })
    .await
    .map_err(err)
}

#[tauri::command]
async fn match_gain(app: AppHandle, clip_id: String) -> CmdResult<Option<f64>> {
    let state = app.state::<AppState>();
    let project = state.project()?;
    let cache = state.cache_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id)?;
        nuzky_engine::audio::match_gain_db(&cache, &project, clip)
    })
    .await
    .map_err(err)
}

/// The side of the file's sound that has it all, when a microphone recorded on one side only.
#[tauri::command]
async fn sound_only_in(app: AppHandle, asset_id: String) -> CmdResult<Option<nuzky_engine::model::Mono>> {
    let state = app.state::<AppState>();
    let project = state.project()?;
    let cache = state.cache_dir.clone();
    tauri::async_runtime::spawn_blocking(move || nuzky_engine::audio::sound_only_in(&cache, project.asset(&asset_id)?))
        .await
        .map_err(err)
}

#[tauri::command]
fn play(state: State<'_, AppState>) {
    log::info!(target: "action", "play");
    state.engine.send(Msg::Play);
}

#[tauri::command]
fn play_at(state: State<'_, AppState>, rate: f64) {
    log::info!(target: "action", "play at {rate}x");
    state.engine.send(Msg::PlayAt(rate));
}

#[tauri::command]
fn pause(state: State<'_, AppState>) {
    log::info!(target: "action", "pause");
    state.engine.send(Msg::Pause);
}

#[tauri::command]
fn seek(state: State<'_, AppState>, t_us: i64) {
    state.engine.send(Msg::Seek(t_us));
}

#[tauri::command]
fn set_preview_box(state: State<'_, AppState>, width: u32, height: u32) {
    state.engine.send(Msg::Resize(width, height));
}

#[tauri::command]
fn set_preview_compare(state: State<'_, AppState>, split: Option<f32>) {
    state.engine.send(Msg::Compare(split));
}

/// The clip shown whole, without its masks, while the user picks its screen's colour or an object, or draws a mask, for
/// which a stabilized clip stays `steady`. While the user crops it, it shows alone, turned by `turns` quarter turns.
#[tauri::command]
fn set_preview_unkeyed(state: State<'_, AppState>, clip_id: Option<String>, steady: Option<bool>, turns: Option<u8>) {
    let steady = steady.unwrap_or(false);
    state.engine.send(Msg::Unkeyed(clip_id.map(|clip_id| nuzky_engine::Whole { clip_id, steady, turns })));
}

#[tauri::command]
fn set_preview_muted(state: State<'_, AppState>, muted: bool) {
    state.engine.loudness.mute(muted);
    if let Some((engine, _)) = state.source_preview.lock().unwrap().as_ref() {
        engine.loudness.mute(muted);
    }
}

#[tauri::command]
fn set_preview_volume(state: State<'_, AppState>, volume: f32) {
    state.engine.loudness.set_volume(volume);
    if let Some((engine, _)) = state.source_preview.lock().unwrap().as_ref() {
        engine.loudness.set_volume(volume);
    }
}

#[tauri::command]
fn list_projects() -> Vec<ProjectSummary> {
    store::list()
}

#[tauri::command]
async fn agent_connections() -> CmdResult<Vec<connect::Connection>> {
    tauri::async_runtime::spawn_blocking(|| {
        let command = connect::Command::this_app().map_err(err)?;
        let home = std::env::home_dir().ok_or("No home folder")?;
        Ok(connect::Agent::ALL
            .map(|agent| connect::status(agent, &agent.config(&home), &command).shown_from(&home))
            .to_vec())
    })
    .await
    .map_err(err)?
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    installed: bool,
    /// The executable, with `~/` for the home folder, to run in a terminal before a new terminal knows the command.
    path: Option<String>,
    version: Option<String>,
    #[cfg_attr(test, ts(as = "Option<crate::typescript::SignIn>"))]
    signed_in: Option<nuzky_agent::SignIn>,
    connection: connect::Connection,
}

#[tauri::command]
async fn agent_status(agent: connect::Agent) -> CmdResult<AgentStatus> {
    tauri::async_runtime::spawn_blocking(move || {
        let info = nuzky_agent::find(agent.id());
        let home = std::env::home_dir().ok_or("No home folder")?;
        let command = connect::Command::this_app().map_err(err)?;
        Ok(AgentStatus {
            installed: info.path.is_some(),
            path: info.path.as_deref().map(|path| connect::tilde(&path.to_string_lossy(), &home)),
            version: info.version,
            signed_in: info.path.as_deref().map(|path| nuzky_agent::signed_in(agent.id(), path)),
            connection: connect::status(agent, &agent.config(&home), &command).shown_from(&home),
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
async fn verify_agent(agent: connect::Agent) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let info = nuzky_agent::find(agent.id());
        let program = info.path.ok_or_else(|| format!("Install {} first.", info.name))?;
        let home = std::env::home_dir().ok_or("No home folder")?;
        connect::verify(agent, &program, &home)?;
        if !connect::access().on {
            return Err(format!("Agent access is off, so {} can't edit your video. Try again turns it on.", info.name));
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

/// Writes the `nuzky` entry into the agent's config after a backup; nothing else changes. The agent
/// it connects can edit right away and after every launch, as before Agent access existed.
#[tauri::command]
async fn connect_agent(agent: connect::Agent) -> CmdResult<connect::Connection> {
    tauri::async_runtime::spawn_blocking(move || {
        let command = connect::Command::this_app().map_err(err)?;
        let home = std::env::home_dir().ok_or("No home folder")?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let connection =
            connect::connect(agent, &agent.config(&home), agent.settings(&home).as_deref(), &command, stamp)
                .map_err(err)?;
        connect::set_access(true, true).map_err(err)?;
        Ok(connection.shown_from(&home))
    })
    .await
    .map_err(err)?
}

/// The `nuzky` server and a first message for an agent Nuzky does not connect itself.
#[tauri::command]
fn agent_setup(setup: connect::Setup) -> CmdResult<String> {
    connect::setup(setup, &connect::Command::this_app().map_err(err)?).map_err(err)
}

#[tauri::command]
fn agent_access() -> connect::Access {
    connect::access()
}

/// Off drops the agents attached with `--current` at once; their open run ends kept.
#[tauri::command]
fn set_agent_access(on: bool, at_launch: bool) -> CmdResult<connect::Access> {
    connect::set_access(on, at_launch).map_err(err)
}

/// Families the engine can draw: bundled ones ship with Nuzky, system ones are installed on this computer.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FontFamilies {
    bundled: Vec<String>,
    system: Vec<String>,
    /// Those of `system` that only a team gave this computer.
    teams: Vec<String>,
    /// Codes of the caption languages no font here has the letters of.
    undrawn_languages: Vec<&'static str>,
}

#[tauri::command]
fn list_fonts(state: State<'_, AppState>) -> FontFamilies {
    use nuzky_engine::text::{BUNDLED_FONT_FAMILIES, TextRenderer};
    let mut renderer = state.bounds_text.lock().unwrap();
    let renderer = renderer.get_or_insert_with(TextRenderer::new);
    renderer.refresh();
    let (bundled, system): (Vec<String>, Vec<String>) =
        renderer.font_families().into_iter().partition(|name| BUNDLED_FONT_FAMILIES.contains(&name.as_str()));
    let teams = nuzky_mcp::team_looks::only_of_teams(renderer, &system);
    FontFamilies { bundled, system, teams, undrawn_languages: renderer.undrawn_languages() }
}

/// The weights a text in `family` can pick; a family this computer lacks gives those of the font drawn instead.
#[tauri::command]
fn font_weights(state: State<'_, AppState>, family: Option<String>) -> Vec<u16> {
    use nuzky_engine::text::TextRenderer;
    let mut renderer = state.bounds_text.lock().unwrap();
    renderer.get_or_insert_with(TextRenderer::new).font_weights(family.as_deref())
}

#[tauri::command]
fn new_project(
    state: State<'_, AppState>,
    panel: State<'_, agent_panel::AgentPanel>,
    width: u32,
    height: u32,
    team: Option<String>,
    account: Option<String>,
) -> CmdResult<Snapshot> {
    log::info!(target: "action", "new project");
    let team = nuzky_core::teams::mark(account.as_deref(), team.as_deref()).map_err(err)?;
    // The panel's agent works on the open project only.
    panel.stop();
    let mut project = Project::new(library::UNTITLED);
    project.canvas.width = width & !1;
    project.canvas.height = height & !1;
    nuzky_core::teams::made_for(&mut project, team);
    let path = store::new_project_path();
    store::create(&path, &project).map_err(err)?;
    let _still = nuzky_core::nearby::still();
    state.replace_project(&mut state.session.lock().unwrap(), path, false)
}

#[tauri::command]
async fn new_project_from_media(
    app: AppHandle,
    paths: Vec<String>,
    team: Option<String>,
    account: Option<String>,
) -> CmdResult<ImportResult> {
    log::info!(target: "action", "new project from {} files", paths.len());
    let (assets, failed, silent) = probe_media(paths).await?;
    if assets.is_empty() {
        let reasons: Vec<String> = failed.iter().map(|f| f.error.clone()).collect();
        return Err(format!("None of those files could be opened: {}", reasons.join("; ")));
    }
    let added: Vec<String> = assets.iter().map(|a| a.id.clone()).collect();
    let mut project = store::project_from_media(library::UNTITLED, assets).map_err(err)?;
    let team = nuzky_core::teams::mark(account.as_deref(), team.as_deref()).map_err(err)?;
    nuzky_core::teams::made_for(&mut project, team);
    let snapshot = open_created(&app, store::new_project_path(), &project)?;
    Ok(ImportResult { snapshot, added, failed, silent })
}

/// Writes the new `project` to `path` and opens it.
fn open_created(app: &AppHandle, path: PathBuf, project: &Project) -> CmdResult<Snapshot> {
    store::create(&path, project).map_err(err)?;
    // The panel's agent works on the open project only; never stopped while holding the session.
    app.state::<agent_panel::AgentPanel>().stop();
    let state = app.state::<AppState>();
    let _still = nuzky_core::nearby::still();
    state.replace_project(&mut state.session.lock().unwrap(), path, false)
}

/// A new project of the CapCut draft in the folder `path`, opened at once; the draft stays as it was. The
/// snapshot's project says what did not come over.
#[tauri::command]
async fn open_capcut_draft(
    app: AppHandle,
    path: String,
    team: Option<String>,
    account: Option<String>,
) -> CmdResult<Snapshot> {
    let draft = dunce::canonicalize(&path).map_err(|_| format!("The draft {path} is not there any more."))?;
    let families = list_fonts(app.state());
    let fonts: Vec<String> = families.bundled.into_iter().chain(families.system).collect();
    let mut project = tauri::async_runtime::spawn_blocking(move || nuzky_mcp::import::capcut_draft(&draft, &fonts))
        .await
        .map_err(err)?
        .map_err(err)?;
    let team = nuzky_core::teams::mark(account.as_deref(), team.as_deref()).map_err(err)?;
    nuzky_core::teams::made_for(&mut project, team);
    open_created(&app, store::new_project_path(), &project)
}

/// The servers the project at `path` has media on that the user has not allowed yet, which opening it refuses with
/// NETWORK_MEDIA.
#[tauri::command]
fn project_servers(path: String) -> CmdResult<Vec<String>> {
    store::load(std::path::Path::new(&path)).map(|project| nuzky_session::network::waiting(&project)).map_err(err)
}

/// `read_only` opens a project a newer Nuzky saved, which opening it to edit refuses with NEWER_PROJECT, to look at.
/// `allow_servers` are what `project_servers` gave, once the user agreed to connect to them.
#[tauri::command]
fn open_project(
    state: State<'_, AppState>,
    panel: State<'_, agent_panel::AgentPanel>,
    path: String,
    read_only: Option<bool>,
    allow_servers: Option<Vec<String>>,
) -> CmdResult<Snapshot> {
    log::info!(target: "action", "open project");
    let path = dunce::canonicalize(path).map_err(err)?;
    if let Some(servers) = allow_servers {
        nuzky_session::network::allow(servers).map_err(err)?;
    }
    if state.session.lock().unwrap().path != path {
        // The panel's agent works on the open project only; never stopped while holding the session.
        panel.stop();
    }
    let still = nuzky_core::nearby::still();
    let mut current = state.session.lock().unwrap();
    if current.path == path {
        return current.snapshot(Vec::new());
    }
    state.replace_project(&mut current, path.clone(), read_only.unwrap_or(false))?;
    drop(current);
    drop(still);
    state.library.remember(&path);
    if let Some(nearby) = nuzky_core::nearby::nearby() {
        nearby.opened();
    }
    state.session.lock().unwrap().snapshot(Vec::new())
}

/// Exports one or several timelines as one job, each to its own file. `replace_*` answer for all the files; without
/// `replace_existing` a file that is already there fails with DESTINATION_EXISTS.
#[tauri::command]
fn start_exports(
    app: AppHandle,
    files: Vec<jobs::ExportFile>,
    replace_existing: bool,
    replace_credits: bool,
    replace_captions: bool,
    replace_chapters: bool,
    expected_epoch: Option<String>,
) -> CmdResult<String> {
    let sidecars = (replace_captions, replace_chapters);
    jobs::start_export(&app, files, replace_existing, replace_credits, sidecars, expected_epoch.as_deref())
}

/// Saves only the captions as `.srt` files beside `path` and returns them.
#[tauri::command]
async fn export_captions(
    app: AppHandle,
    path: String,
    replace_existing: bool,
    expected_epoch: Option<String>,
) -> CmdResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        jobs::export_captions(&app, PathBuf::from(path), replace_existing, expected_epoch.as_deref())
    })
    .await
    .map_err(err)?
}

/// The `.srt` files the project's captions would be saved as beside `path`, without writing them.
#[tauri::command]
async fn caption_files(app: AppHandle, path: String) -> CmdResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        let project = host.session.state().map_err(err)?.project;
        let files = jobs::caption_files(&project, &host.transcripts, Path::new(&path))?;
        Ok(files.into_iter().map(|(path, _)| path.to_string_lossy().into_owned()).collect())
    })
    .await
    .map_err(err)?
}

/// Why the open project cannot export in HDR, for the export dialog; `None` when it can.
#[tauri::command]
async fn export_hdr_unavailable(app: AppHandle) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        let project = host.session.state().map_err(err)?.project;
        Ok(nuzky_engine::export::hdr_unavailable(&project).map(str::to_owned))
    })
    .await
    .map_err(err)?
}

/// What each format offers for the open project at the size and frame rate of `options`, for the export dialog.
#[tauri::command]
async fn export_formats(app: AppHandle, options: jobs::ExportRequest) -> CmdResult<Vec<FormatOffer>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        let project = host.session.state().map_err(err)?.project;
        nuzky_engine::export::format_offers(&project, &options.options(false)).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Layers visible at `t_us`, bottom to top, with animations and keyframes applied.
#[tauri::command]
async fn layer_bounds(app: AppHandle, t_us: i64) -> CmdResult<Vec<LayerBounds>> {
    let project = app.state::<AppState>().project()?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut text = state.bounds_text.lock().unwrap();
        let text = text.get_or_insert_with(nuzky_engine::text::TextRenderer::new);
        timeline::layers(&project, t_us, text)
    })
    .await
    .map_err(err)
}

/// The colour of the green or blue screen of each clip, `null` where none is found.
#[tauri::command]
async fn find_screens(
    app: AppHandle,
    clip_ids: Vec<String>,
    expected_epoch: Option<String>,
) -> CmdResult<Vec<Option<String>>> {
    look_at_project(app, expected_epoch, move |cache_dir, project| {
        clip_ids.iter().map(|id| nuzky_engine::key::find_screen(cache_dir, project, id)).collect()
    })
    .await
}

/// The colour of a clip as recorded around `at`, a point of its whole upright picture from 0 to 1 each way.
#[tauri::command]
async fn pick_screen_color(
    app: AppHandle,
    clip_id: String,
    t_us: i64,
    at: [f32; 2],
    expected_epoch: Option<String>,
) -> CmdResult<String> {
    look_at_project(app, expected_epoch, move |cache_dir, project| {
        nuzky_engine::key::pick_color(cache_dir, project, &clip_id, t_us, at)
    })
    .await
}

/// A little-endian u32 with the length of the JSON of `info`, the JSON, then `rest`.
fn packed(info: &impl Serialize, rest: &[u8]) -> CmdResult<tauri::ipc::Response> {
    let info = serde_json::to_vec(info).map_err(err)?;
    let length = (info.len() as u32).to_le_bytes();
    Ok(tauri::ipc::Response::new([&length, info.as_slice(), rest].concat()))
}

async fn look_at_project<T: Send + 'static>(
    app: AppHandle,
    expected_epoch: Option<String>,
    look: impl FnOnce(&Path, &Project) -> anyhow::Result<T> + Send + 'static,
) -> CmdResult<T> {
    let (cache_dir, project) = {
        let state = app.state::<AppState>();
        let current = lock_session(&state.session, expected_epoch.as_deref())?;
        (state.cache_dir.clone(), current.shown_project()?)
    };
    tauri::async_runtime::spawn_blocking(move || look(&cache_dir, &project)).await.map_err(err)?.map_err(err)
}

#[tauri::command]
async fn filmstrip(app: AppHandle, asset_id: String) -> CmdResult<Option<Filmstrip>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.asset_preview(
            &asset_id,
            &state.filmstrips,
            |locks| &locks.strip,
            |asset| {
                let _decoding = state.filmstrip_limit.acquire();
                thumbs::filmstrip(&state.cache_dir, asset)
            },
        )
    })
    .await
    .map_err(err)?
}

/// Files of the open project with a background: those that still wait for the person to be found in them, and those no
/// person was found in.
#[tauri::command]
fn mattes_missing(state: State<'_, AppState>) -> CmdResult<(Vec<String>, Vec<String>)> {
    let project = state.project()?;
    let missing = nuzky_engine::matte::missing(&state.cache_dir, &project);
    let mut nobody = nuzky_engine::matte::needed(&project);
    nobody.retain(|(asset, _)| nuzky_engine::matte::nobody(&state.cache_dir, &asset.path));
    let paths = |files: Vec<(nuzky_engine::model::Asset, _)>| files.into_iter().map(|(asset, _)| asset.path).collect();
    Ok((paths(missing), paths(nobody)))
}

/// Files of the open project whose clips with eye contact still wait for their eyes to be measured.
#[tauri::command]
fn eyes_missing(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let project = state.project()?;
    Ok(nuzky_engine::eyes::missing(&state.cache_dir, &project).into_iter().map(|(asset, _)| asset.path).collect())
}

/// What enhancing these clips of the open project takes and came to, and the files whose copies still wait.
#[tauri::command]
async fn enhancing(
    app: AppHandle,
    clip_ids: Vec<String>,
    expected_epoch: Option<String>,
) -> CmdResult<nuzky_core::vision::Enhancing> {
    look_at_project(app, expected_epoch, move |cache_dir, project| {
        Ok(nuzky_core::vision::enhancing(project, cache_dir, &clip_ids))
    })
    .await
}

/// One picture of a clip before and after enhancing: a little-endian u32 with the length of the `EnhanceLook` JSON, the
/// JSON, then both pictures as straight RGBA. `cancel_job` with `job`, which the window names, stops it.
#[tauri::command]
async fn look_at_enhanced(
    app: AppHandle,
    job: String,
    clip_id: String,
    at_us: i64,
    expected_epoch: Option<String>,
) -> CmdResult<tauri::ipc::Response> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let project =
            lock_session(&state.session, expected_epoch.as_deref())?.host.session.state().map_err(err)?.project;
        let id = format!("enhance-look:{job}");
        let cancel = state.jobs.register(&id).ok_or("Another picture is being enhanced. Try again in a moment.")?;
        let made = jobs::catching(|| {
            nuzky_core::vision::look_at_enhanced(&project, &state.cache_dir, &clip_id, at_us, &cancel)
        });
        state.jobs.unregister(&id);
        let (look, pictures) = made.map_err(err)?;
        packed(&look, &pictures)
    })
    .await
    .map_err(err)?
}

/// How following the objects cut out of these clips of the open project is getting on.
#[tauri::command]
async fn following(
    app: AppHandle,
    clip_ids: Vec<String>,
    expected_epoch: Option<String>,
) -> CmdResult<nuzky_core::vision::Following> {
    look_at_project(app.clone(), expected_epoch, move |cache_dir, project| {
        let stopped = app.state::<AppState>().objects_skipped.lock().unwrap().clone();
        Ok(nuzky_core::vision::following(project, cache_dir, &clip_ids, &stopped))
    })
    .await
}

/// Goes on following the object of a file after the user stopped it or it failed.
#[tauri::command]
fn follow_object_again(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    state.objects_skipped.lock().unwrap().remove(&path);
    let project = state.project()?;
    jobs::ensure_mattes(&state, &project);
    Ok(())
}

/// What a mark of the brush selects at `t_us` of the timeline, or what the clip has there without one: a little-endian
/// u32 with the length of the `ObjectLook` JSON, the JSON, then the outline's alpha, a byte a pixel.
#[tauri::command]
async fn look_at_object(
    app: AppHandle,
    clip_id: String,
    t_us: i64,
    mark: Option<nuzky_engine::model::CutoutMark>,
    expected_epoch: Option<String>,
) -> CmdResult<tauri::ipc::Response> {
    let (look, alpha) = look_at_project(app, expected_epoch, move |cache_dir, project| {
        let never = AtomicBool::new(false);
        jobs::catching(|| nuzky_core::vision::look_at_object(project, cache_dir, &clip_id, t_us, mark, &never))
    })
    .await?;
    packed(&look, &alpha)
}

/// The brush was put away: the model it kept goes to following the object, or lets go of its memory.
#[tauri::command]
async fn stop_looking_at_objects() {
    tauri::async_runtime::spawn_blocking(nuzky_vision::object::stop_looking).await.ok();
}

/// What stabilizing came to for these clips of the open project, and the files that still wait to be measured.
#[tauri::command]
async fn stabilizing(
    app: AppHandle,
    clip_ids: Vec<String>,
    expected_epoch: Option<String>,
) -> CmdResult<nuzky_core::vision::Stabilizing> {
    look_at_project(app, expected_epoch, move |cache_dir, project| {
        Ok(nuzky_core::vision::stabilizing(project, cache_dir, &clip_ids))
    })
    .await
}

#[tauri::command]
fn cancel_job(state: State<'_, AppState>, id: String) {
    if let Some(job) = id.strip_prefix("agent:") {
        let _ = state.session.lock().unwrap().host.jobs.get(job, true);
        return;
    }
    // A preview proxy the user stopped, also one still waiting its turn, stays stopped until the app restarts.
    if let Some(source) = id.strip_prefix("proxy:") {
        let proxy = nuzky_engine::proxy::proxy_path(&state.cache_dir, Path::new(source));
        state.proxy_skipped.lock().unwrap().insert(proxy);
    }
    if let Some(flag) = state.jobs.lock().unwrap().get(&id) {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
        // An object the user stopped following is followed again when they say so.
        if let Some(source) = id.strip_prefix("object:") {
            state.objects_skipped.lock().unwrap().insert(source.to_owned());
        }
    }
}

/// The most recent project that opens, with a notice when a newer one could not, e.g. while an
/// agent edits it. A new project is created only when none opens, so a busy project does not
/// leave a new empty file behind on every start.
fn initial_project() -> anyhow::Result<(OpenSession, Receiver<SessionEvent>, Option<String>)> {
    let (opened, notice) = open_recent(store::recent());
    let (session, events) = match opened {
        Some(opened) => opened,
        None => {
            let path = store::new_project_path();
            store::create(&path, &Project::new(library::UNTITLED))?;
            OpenSession::open(path)?
        }
    };
    Ok((session, events, notice))
}

fn open_recent(
    recent: impl IntoIterator<Item = ProjectSummary>,
) -> (Option<(OpenSession, Receiver<SessionEvent>)>, Option<String>) {
    let mut skipped: Option<(String, anyhow::Error)> = None;
    for project in recent {
        match dunce::canonicalize(&project.path).map_err(anyhow::Error::from).and_then(OpenSession::open) {
            Ok(opened) => {
                return (Some(opened), skipped.map(|(name, error)| skipped_notice(&name, Some(&project.name), &error)));
            }
            Err(error) => {
                log::warn!("Cannot open {}: {error:#}", project.path);
                skipped.get_or_insert((project.name, error));
            }
        }
    }
    (None, skipped.map(|(name, error)| skipped_notice(&name, None, &error)))
}

/// Why the most recent project did not open, which one did instead and what to do.
fn skipped_notice(name: &str, instead: Option<&str>, error: &anyhow::Error) -> String {
    let instead = instead.map(|other| format!("“{other}” opened instead."));
    let text = error.to_string();
    let (why, advice) = if text == store::BUSY {
        ("is open in another Nuzky window or an AI agent is editing it", "Close it there, then open it from Projects.")
    } else if text.starts_with("NEWER_PROJECT:") {
        (
            "was saved by a newer Nuzky",
            "Update Nuzky to edit it, or open it from Projects to look at it or edit a copy.",
        )
    } else if text.starts_with("NEWER_FORMAT:") {
        ("was saved by a newer Nuzky that this one can't read", "Update Nuzky to open it.")
    } else if text.starts_with("NETWORK_MEDIA:") {
        ("uses media on another computer", "Open it from Projects to say whether Nuzky may connect.")
    } else {
        let instead = instead.as_deref().unwrap_or("A new project opened instead.");
        return format!("“{name}” could not be opened ({error:#}). {instead}");
    };
    format!("“{name}” {why}, so {} {advice}", instead.as_deref().unwrap_or("a new project opened instead."))
}

pub fn run() {
    #[cfg(windows)]
    let Some(running) = one_window::claim() else { return };
    diagnostics::init();
    // Toasts say which settings files were kept aside, so they may be.
    nuzky_session::show_set_aside();
    telemetry::init();
    #[cfg(target_os = "linux")]
    std::thread::spawn(|| {
        if let Err(error) = nuzky_cli::command::follow_this_appimage() {
            log::warn!("The nuzky command still starts another AppImage: {error:#}");
        }
    });
    nuzky_vision::separate::install(nuzky_analysis::models_dir, nuzky_vision::separate::COMPUTER);
    let (builder, context) = (tauri::Builder::default(), tauri::generate_context!());
    #[cfg(all(target_os = "macos", debug_assertions))]
    let (builder, context) = test_bridge::prepare(builder, context);
    #[cfg(any(windows, debug_assertions))]
    let mut context = context;
    #[cfg(debug_assertions)]
    dev_port::apply(context.config_mut());
    #[cfg(windows)]
    small_window::allow(context.config_mut());
    // Edge WebDriver opens the webview's debugging port through this variable, which the arguments wry always
    // sets would otherwise override; these are wry's own, with the variable's added. Only for the UI flows, whose
    // pixels are the page's at any display scale, as under gamescope on Linux and test_bridge.rs on macOS.
    #[cfg(all(windows, debug_assertions))]
    if let Ok(added) = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") {
        for window in &mut context.config_mut().app.windows {
            window.additional_browser_args = Some(format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required \
                 --force-device-scale-factor=1 {added}"
            ));
        }
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::default())
        .setup(move |app| {
            #[cfg(windows)]
            {
                let handle = app.handle().clone();
                let listening = running.and_then(|running| {
                    let running = Arc::new(running);
                    app.manage(running.clone());
                    running.listen(move |shown| {
                        let app = handle.clone();
                        let asked = handle.run_on_main_thread(move || {
                            let Some(window) = app.get_webview_window("main") else { return };
                            // Tauri still lists a window that just closed; a start then waits until this Nuzky is gone.
                            if window.is_minimized().is_err() {
                                return;
                            }
                            window.unminimize().and_then(|()| window.set_focus()).ok();
                            log::info!("Another start brought the window to the front");
                            shown.answer();
                        });
                        if let Err(error) = asked {
                            log::warn!("Cannot bring the window to the front: {error}");
                        }
                    })
                });
                if let Err(error) = listening {
                    log::warn!("A second start opens a second Nuzky: {error}");
                }
            }
            // GTK has set the process's locale from the system, so on a Czech or German system C code reads numbers
            // with a decimal comma. ONNX Runtime read its operators' default values that way when the first model
            // loaded, and the person model then saw nobody (clip backgrounds, cover framing). Numbers stay C; the
            // interface formats its own in the webview, and native file dialogs show sizes with a point.
            #[cfg(target_os = "linux")]
            // SAFETY: setlocale is not thread-safe. This runs before the app starts any thread of its own, so only
            // threads GTK and WebKit started while making the window could race it.
            unsafe {
                libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
            }
            // The app is dark only (tauri.conf.json). tao asks GTK for the dark look at creation only when the desktop
            // says dark, so on a light desktop a GTK title bar would be light over the app.
            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("main") {
                window.set_theme(Some(tauri::Theme::Dark))?;
            }
            let handle = app.handle().clone();
            nuzky_session::on_set_aside(move || {
                let _ = handle.emit("settings-set-aside", ());
            });
            let handle = app.handle().clone();
            nuzky_mcp::transcript::ask_for_model_with(move |language, installed, cancel, progress| {
                nuzky_core::model_question::ask_speech(
                    &model_question::Window(&handle),
                    language,
                    installed,
                    cancel,
                    progress,
                )
            });
            let handle = app.handle().clone();
            nuzky_mcp::vision_models::ask_for_models_with(move |needed, cancel, progress| {
                nuzky_core::model_question::ask_vision(&model_question::Window(&handle), needed, cancel, progress)
            });
            let server = Arc::new(PreviewServer::start()?);
            let (session, events, startup_notice) = initial_project()?;
            let project = session.host.session.state()?.project;
            telemetry::forget_names(&project);
            let cache_dir = store::cache_dir();
            nuzky_mcp::videos::forget(&cache_dir);
            let engine = crate::engine::start(
                app.handle().clone(),
                server.clone(),
                Arc::new(project.clone()),
                cache_dir.clone(),
            );
            let state = AppState {
                app: app.handle().clone(),
                session: Mutex::new(session),
                engine,
                preview_url: server.url.clone(),
                preview: server.clone(),
                cache_dir,
                jobs: Default::default(),
                audio_failed: Mutex::new(Default::default()),
                matte_failed: Mutex::new(Default::default()),
                eyes_failed: Mutex::new(Default::default()),
                motion_failed: Mutex::new(Default::default()),
                copies_failed: Mutex::new(Default::default()),
                objects_skipped: Mutex::new(Default::default()),
                proxy_skipped: Mutex::new(Default::default()),
                proxy_queue: Mutex::default(),
                close_failed: AtomicBool::new(false),
                quit_confirmed: AtomicBool::new(false),
                editor_shown: AtomicBool::new(false),
                thumbs: Mutex::new(HashMap::new()),
                filmstrips: Mutex::new(HashMap::new()),
                filmstrip_limit: Limit::new(FILMSTRIPS_AT_ONCE),
                preview_locks: Mutex::new(HashMap::new()),
                bounds_text: Mutex::new(None),
                covers: Mutex::default(),
                tiles: tiles::Tiles::default(),
                startup_notice,
                library: Arc::new(library::new()),
                sounds: Default::default(),
                beat_cuts: Default::default(),
                pauses: Default::default(),
                youtube: Default::default(),
                screen: Default::default(),
                voiceover: Default::default(),
                own_voices: Default::default(),
                source_preview: Mutex::default(),
                plugin_preview: Mutex::default(),
                edit_preview: Mutex::default(),
                caption_preview: Mutex::default(),
                caption_height: Mutex::default(),
                gallery: Default::default(),
                timeline_lessons: Mutex::new(None),
                template: Mutex::new(None),
            };
            // Jobs look the state up from their threads, so it must be managed first.
            app.manage(state);
            #[cfg(unix)]
            diagnostics::APP.set(app.handle().clone()).ok();
            app.manage(agent_panel::AgentPanel::default());
            std::thread::spawn(nuzky_core::team::copies::sweep);
            storage::sweep(app.handle().clone());
            app.manage(remote::Remote::default());
            app.state::<AppState>().session.lock().unwrap().start_pump(app.handle().clone(), events);
            jobs::prepare_media(&app.state::<AppState>(), &project);
            style::watch(app.handle().clone());
            sync::start(app.handle().clone(), nuzky_core::account::account);
            teams::start(app.handle().clone());
            nearby::start(app.handle().clone());
            plugins::watch(app.handle().clone());
            telemetry::start();
            #[cfg(windows)]
            {
                diagnostics::watch_webview(app.handle());
                session_end::watch(app.handle());
                if let Some(window) = app.get_webview_window("main") {
                    small_window::fit(&window);
                }
            }
            #[cfg(target_os = "macos")]
            if let Err(error) = file_dialogs::watch(app) {
                log::warn!("Not watching file dialogs: {error:#}");
            }
            #[cfg(target_os = "macos")]
            full_screen::watch(app);
            #[cfg(all(target_os = "macos", debug_assertions))]
            test_bridge::start(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            settings_set_aside,
            remote::remote_export_path,
            remote::remote_publish,
            remote::remote_start,
            remote::remote_stop,
            caption_styles::caption_styles,
            caption_styles::save_caption_style,
            caption_styles::rename_caption_style,
            caption_styles::delete_caption_style,
            glossary::saved_names,
            glossary::save_name,
            glossary::rename_name,
            glossary::delete_name,
            boot,
            maximize_window,
            set_ui_context,
            stickers::sticker_catalog,
            stickers::sticker_search,
            stickers::sticker_thumbs,
            stickers::sticker_add,
            sounds::sound_library,
            sounds::sound_downloaded,
            sounds::sound_import,
            sounds::sound_list_own,
            sounds::sound_make,
            sounds::elevenlabs_account,
            dub::dub_plan,
            dub::start_dub,
            sounds::elevenlabs_connect,
            sounds::elevenlabs_disconnect,
            sounds::elevenlabs_voices,
            sounds::sound_search,
            sounds::sound_link,
            sounds::install_ytdlp,
            sounds::ytdlp_downloaded,
            sounds::confirm_youtube_rights,
            sounds::sound_preview,
            sounds::sound_stop,
            sounds::sound_cancel,
            sounds::sound_add,
            youtube_videos::youtube_video_link,
            youtube_videos::youtube_video_fetch,
            youtube_videos::youtube_video_cancel,
            youtube_videos::youtube_video_add,
            youtube_videos::youtube_video_stop_add,
            youtube_videos::youtube_preview_close,
            youtube_videos::youtube_preview_play,
            youtube_videos::youtube_preview_error,
            youtube_videos::youtube_preview_pause,
            youtube_videos::youtube_preview_seek,
            youtube_videos::youtube_preview_resize,
            youtube_videos::youtube_filmstrip,
            screen::screen_windows,
            screen::screen_recording,
            screen::screen_record_start,
            screen::screen_record_stop,
            read_aloud::voices,
            read_aloud::voice_sample,
            read_aloud::agree_to_voice_terms,
            read_aloud::start_voice_download,
            read_aloud::remove_voice,
            read_aloud::start_speech_preview,
            read_aloud::speech_play,
            read_aloud::start_speech,
            read_aloud::no_voice_for,
            read_aloud::speech_captioned,
            own_voice::own_voice_text,
            own_voice::own_voice_setup,
            own_voice::start_own_voice_download,
            own_voice::remove_own_voice_model,
            own_voice::own_voice_record_start,
            own_voice::own_voice_record_discard,
            own_voice::start_own_voice,
            voiceover::voiceover_open,
            voiceover::voiceover_close,
            voiceover::voiceover_state,
            voiceover::voiceover_record_start,
            voiceover::voiceover_record_stop,
            broll::suggest_broll,
            broll::add_broll,
            source_preview::source_preview_open,
            source_preview::source_preview_close,
            source_preview::source_preview_play,
            source_preview::source_preview_pause,
            source_preview::source_preview_seek,
            source_preview::source_preview_resize,
            sounds::sound_credits,
            shortcuts::import_shortcuts,
            sounds::sound_settings,
            sounds::set_sound_settings,
            sounds::open_sound_page,
            resolve_recovery,
            stop_run,
            apply_edit,
            apply_edits,
            preview_edits,
            tiles::tile_frames,
            tiles::tile_motion,
            undo,
            open_timeline,
            redo,
            peek_history,
            list_versions,
            restore_version,
            import_media,
            relink_media,
            missing_media,
            media_dates,
            thumbnail,
            waveform,
            match_gain,
            sound_only_in,
            play,
            pause,
            play_at,
            seek,
            set_preview_box,
            preview_window::open_preview_window,
            preview_window::close_preview_window,
            preview_window::preview_window_boot,
            preview_window::set_preview_window_box,
            preview_window::preview_window_action,
            set_preview_compare,
            set_preview_unkeyed,
            set_preview_muted,
            set_preview_volume,
            list_projects,
            list_fonts,
            font_weights,
            set_editor_shown,
            new_project,
            new_project_from_media,
            open_capcut_draft,
            templates::list_templates,
            templates::template_pictures,
            templates::template_plan,
            templates::save_template,
            templates::new_project_from_template,
            templates::import_template,
            templates::export_template,
            templates::rename_template,
            templates::trash_template,
            open_project,
            project_servers,
            library::library,
            library::project_poster,
            library::export_picture,
            library::search_said,
            library::rename_project,
            library::duplicate_project,
            library::trash_projects,
            library::restore_projects,
            library::create_collection,
            library::rename_collection,
            library::delete_collection,
            library::restore_collection,
            library::set_collection,
            start_exports,
            export_captions,
            caption_files,
            editors::timeline_export_plan,
            editors::export_timeline,
            export_formats,
            export_hdr_unavailable,
            export_destination::export_destination,
            export_destination::open_export,
            recap::recap_info,
            recap::start_recap,
            filmstrip,
            layer_bounds,
            find_screens,
            pick_screen_color,
            cancel_job,
            jobs::start_captions,
            jobs::start_reframe,
            jobs::start_split_sound,
            jobs::stems_missing,
            jobs::start_follow,
            jobs::start_face_check,
            jobs::speech_models,
            jobs::remove_speech_model,
            jobs::speech_setup,
            jobs::online_speech,
            jobs::set_online_speech,
            jobs::pick_speech_language,
            jobs::pick_speech_model,
            jobs::speech_card_notice,
            jobs::retired_model_notice,
            jobs::use_speech_card,
            jobs::start_speech_setup,
            model_question::answer_model_question,
            jobs::vision_models,
            jobs::start_vision_models,
            jobs::export_models,
            mattes_missing,
            eyes_missing,
            stabilizing,
            enhancing,
            look_at_enhanced,
            following,
            look_at_object,
            stop_looking_at_objects,
            follow_object_again,
            jobs::start_transcript,
            cover::cover_view,
            cover::cover_close,
            cover::start_cover_pick,
            cover::start_cover_mask,
            cover::start_cover_export,
            transcripts::transcript_view,
            transcripts::transcript_text,
            transcripts::save_transcript,
            transcripts::chapter_list,
            transcripts::speech_language,
            transcripts::cut_words,
            transcripts::remove_pauses,
            transcripts::remove_retakes,
            transcripts::choose_take,
            transcripts::cut_level,
            transcripts::set_cut_level,
            clicks::recorded_clicks,
            clicks::zoom_on_clicks,
            zooms::start_zoom_suggestions,
            zooms::apply_zooms,
            beats::find_beats,
            beats::beat_plans,
            beats::cut_to_beat,
            pauses::find_pauses,
            pauses::pauses_view,
            pauses::caption_ghosts_view,
            pauses::place_captions,
            pauses::preview_captions,
            pauses::preview_caption_bounds,
            terminal::terminal_command,
            terminal::terminal_command_outlives,
            terminal::set_terminal_command,
            agent_connections,
            agent_status,
            verify_agent,
            connect_agent,
            agent_setup,
            updates::show_in_folder,
            picker::file_dialog_start,
            agent_access,
            set_agent_access,
            agent_panel::agent_list,
            agent_panel::agent_send,
            agent_panel::agent_chats,
            agent_panel::agent_chat_open,
            agent_panel::agent_chat_save,
            agent_panel::agent_stop,
            agent_panel::agent_stop_member,
            agent_panel::agent_use_look,
            agent_panel::agent_show,
            agent_panel::agent_still,
            agent_panel::agent_steer,
            agent_panel::agent_jobs,
            attachments::agent_attach_file,
            attachments::agent_attach_pasted,
            attachments::agent_attachment_picture,
            transcripts::correct_words,
            reels::reel_bounds,
            reels::start_find_reels,
            reels::start_make_reels,
            plugins::list_plugins,
            luts::list_luts,
            luts::kept_luts,
            luts::import_lut,
            luts::remove_lut,
            luts::color_previews,
            plugins::effect_issues,
            plugins::preview_plugin,
            plugins::cancel_plugin_preview,
            plugins::run_plugin,
            plugins::remove_plugin,
            plugins::allow_plugin_access,
            plugins::revoke_plugin_access,
            plugins::show_plugin_folder,
            plugins::gallery_plugins,
            plugins::gallery_preview,
            plugins::install_gallery_plugin,
            plugins::cancel_gallery_install,
            style::style_view,
            style::style_act,
            style::style_version,
            style::rewrite_style,
            style::style_is_old,
            style::style_settings,
            style::set_style_settings,
            storage::storage_usage,
            storage::clear_storage,
            jobs::start_style_learning,
            style::style_read_timelines,
            style::style_capcut_drafts,
            style::capcut_draft_cover,
            jobs::start_timeline_learning,
            style::style_use_learned,
            jobs::start_template_learning,
            style::template_view,
            style::template_preview,
            style::template_add_to_style,
            style::template_for_project,
            updates::check_for_update,
            updates::open_release_page,
            updates::download_update,
            updates::restart_to_update,
            updates::cancel_update,
            updates::can_install_update,
            updates::open_feedback,
            updates::open_web_page,
            diagnostics::diagnostics,
            diagnostics::open_logs,
            diagnostics::report_bug,
            telemetry::telemetry_status,
            telemetry::set_telemetry,
            telemetry::telemetry_not_now,
            telemetry::delete_telemetry,
            telemetry::show_telemetry,
            telemetry::send_report,
            diagnostics::show_bug_report,
            diagnostics::log_ui_error,
            chatgpt::chatgpt_status,
            chatgpt::chatgpt_sign_in,
            chatgpt::chatgpt_cancel_sign_in,
            chatgpt::chatgpt_sign_out,
            account::account_status,
            account::account_sign_in,
            account::account_cancel_sign_in,
            account::account_sign_out,
            account::account_manage,
            nearby::account_options,
            nearby::nearby_copy,
            nearby::nearby_edit_here,
            nearby::nearby_poster,
            nearby::nearby_status,
            nearby::phone_code,
            nearby::phone_code_state,
            sync::sync_status,
            teams::teams_view,
            teams::teams_sync_now,
            teams::team_create,
            teams::team_rename,
            teams::team_delete,
            teams::team_leave,
            teams::team_people,
            teams::team_set_role,
            teams::team_remove_member,
            teams::team_invite,
            teams::team_withdraw_invite,
            teams::team_report,
            teams::team_items,
            teams::team_picture,
            teams::team_sound_preview,
            teams::team_add_files,
            teams::team_add_song,
            teams::team_font_choices,
            teams::team_cancel,
            teams::team_rename_item,
            teams::team_trash_items,
            teams::team_purge_item,
            teams::team_empty_trash,
            teams::team_item_history,
            teams::team_revert_item,
            teams::team_retry,
            teams::team_discard_change,
            teams::team_use_item,
            teams::team_ready_item,
            teams::team_new_project,
            teams::set_project_team,
            teams::team_suggestions,
            teams::team_thumbnails,
            teams::team_replace_file,
            teams::team_item_videos,
            library::make_project_personal,
            teams::team_add_own,
            teams::team_storage,
            teams::team_style,
            teams::team_style_act,
            teams::team_own_style,
            teams::team_templates,
            teams::team_share_plan,
            teams::team_share_template,
            teams::song_setup,
            teams::missing_songs,
            teams::bring_back_song,
            teams::other_font_versions,
            teams::team_font,
            sync::sync_now,
            sync::sync_history,
            sync::sync_revision,
            sync::sync_restore,
            sync::sync_undo_restore,
            agent_panel::agent_models,
        ])
        .build(context)
        .expect("error while building Nuzky")
        .run(|app, event| match event {
            tauri::RunEvent::WindowEvent { label, event, .. } if label == preview_window::LABEL => match event {
                tauri::WindowEvent::CloseRequested { .. } => {
                    if let Some(window) = app.get_webview_window(&label) {
                        preview_window::closing(&window);
                    }
                }
                tauri::WindowEvent::Destroyed => preview_window::closed(app),
                _ => {}
            },
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Focused(true), .. } if label == "main" => {
                sync::came_to_front()
            }
            #[cfg(windows)]
            tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. },
                ..
            } if label == "main" => {
                if let Some(window) = app.get_webview_window(&label) {
                    small_window::fit(&window);
                }
            }
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main" => {
                preview_window::editor_closed(app)
            }
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. } => {
                // Quitting would cut short the rewriting of the app; it restarts in a moment.
                if updates::installing(app) {
                    api.prevent_close();
                    app.emit("close-while-installing", ()).ok();
                    return;
                }
                let state = app.state::<AppState>();
                // Cleared here, so a second close quits even if the page never went home.
                if state.editor_shown.swap(false, Ordering::AcqRel) {
                    api.prevent_close();
                    app.emit("close-to-home", ()).ok();
                    return;
                }
                if !state.quit_confirmed.load(Ordering::Acquire)
                    && let Some(question) = state.running_work()
                {
                    api.prevent_close();
                    confirm_quit(app, &label, question);
                    return;
                }
                let saved = state.session.lock().unwrap().host.session.disconnect();
                // A second close after a failed save quits anyway; the user has been told what is lost.
                if let Err(error) = saved
                    && !state.close_failed.swap(true, Ordering::AcqRel)
                {
                    api.prevent_close();
                    app.emit("close-save-failed", format!("{error:#}")).ok();
                    return;
                }
                // Projects waiting for the Trash go now. One that someone opened meanwhile stays, and
                // the window stays open to say so; nothing is left waiting, so the next close quits.
                let failed = state.library.flush_trash();
                if !failed.is_empty() {
                    api.prevent_close();
                    for message in failed {
                        app.emit("trash-failed", message).ok();
                    }
                }
            }
            #[cfg(all(target_os = "macos", debug_assertions))]
            tauri::RunEvent::Ready => {
                if let Err(error) = test_bridge::ready(app) {
                    log::error!("UI flow bridge: {error:#}");
                }
            }
            #[cfg(windows)]
            tauri::RunEvent::Ready => {
                if let Some(running) = app.try_state::<Arc<one_window::Running>>() {
                    running.started();
                }
            }
            tauri::RunEvent::Exit => {
                #[cfg(windows)]
                if session_end::ending() {
                    diagnostics::quit();
                }
                // The panel's agent runs in its own process group, so it would outlive the app.
                app.state::<agent_panel::AgentPanel>().quit();
                app.state::<AppState>().screen.quit();
                app.state::<AppState>().voiceover.quit();
                app.state::<AppState>().quit();
                diagnostics::quit();
                telemetry::quit();
                #[cfg(target_os = "linux")]
                updates::start_again(app);
            }
            _ => {}
        });
}

/// How long quitting waits for cancelled jobs, so exports can remove their unfinished files.
const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

impl AppState {
    /// Running work that closing the window would cancel. Preparing audio, a preview proxy or a person
    /// outline is not asked about: it starts again with the project.
    fn running_work(&self) -> Option<&'static str> {
        quit_question(&self.running_kinds())
    }

    /// The kinds of the app's jobs and the agents' jobs that run.
    fn running_kinds(&self) -> Vec<String> {
        let mut kinds = self.jobs.kinds();
        let host = self.session.lock().unwrap().host.clone();
        kinds.extend(host.jobs.running().into_iter().map(String::from));
        if self.screen.recording() {
            kinds.push("screen-recording".into());
        }
        if self.voiceover.recording() {
            kinds.push("voiceover".into());
        }
        kinds
    }

    /// Quitting stops agents, cancels every job, gives exports a moment to remove their
    /// unfinished files, then saves and releases the project.
    fn quit(&self) {
        let host = {
            let mut current = self.session.lock().unwrap();
            current.stopped.store(true, Ordering::Release);
            current.close_ipc();
            current.host.clone()
        };
        if !drain(&self.jobs, &host, QUIT_WAIT) {
            log::warn!("Quitting before every cancelled job stopped");
        }
        if let Err(error) = host.session.disconnect() {
            log::error!("Cannot save project on exit: {error:#}");
        }
        for message in self.library.flush_trash() {
            log::error!("{message}");
        }
    }
}

/// Preparing sound, a preview copy, a person outline or what an agent reads of the picture starts again with the
/// project, and a look at Enhance is asked for again, so neither quitting nor a restart waits for them.
const STARTS_AGAIN: &[&str] = &[
    "audio",
    "split",
    "voice",
    "dereverb",
    "level",
    "proxy",
    "matte",
    "glance",
    "eyes",
    "stabilize",
    "enhance",
    "enhance-look",
    "object",
    "map",
];

fn quit_question(kinds: &[String]) -> Option<&'static str> {
    if kinds.iter().any(|kind| kind == "export" || kind == "cover-export") {
        Some("An export is still running. Quitting cancels it and removes the unfinished file.")
    } else if kinds.iter().any(|kind| kind == "screen-recording") {
        Some("A screen recording is not in the project yet. Quitting deletes it.")
    } else if kinds.iter().any(|kind| kind == "voiceover") {
        Some("A voiceover is not in the project yet. Quitting deletes it.")
    } else if kinds.iter().any(|kind| !STARTS_AGAIN.contains(&kind.as_str())) {
        Some("Speech recognition or analysis is still running. Quitting cancels it.")
    } else {
        None
    }
}

fn confirm_quit(app: &AppHandle, label: &str, question: &'static str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let window = app.get_webview_window(label);
    let mut dialog = app
        .dialog()
        .message(question)
        .title("Quit Nuzky?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Quit".into(), "Keep working".into()));
    if let Some(window) = &window {
        dialog = dialog.parent(window);
    }
    let app = app.clone();
    dialog.show(move |quit| {
        if quit {
            app.state::<AppState>().quit_confirmed.store(true, Ordering::Release);
            if let Some(window) = window {
                window.close().ok();
            }
        }
    });
}

/// Cancels desktop and agent jobs and waits until they end, or until the timeout.
fn drain(jobs: &Mutex<HashMap<String, Arc<AtomicBool>>>, host: &Host, timeout: std::time::Duration) -> bool {
    host.jobs.begin_shutdown();
    for flag in jobs.lock().unwrap().values() {
        flag.store(true, Ordering::Relaxed);
    }
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if jobs.lock().unwrap().is_empty() && host.jobs.running().is_empty() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A spawned child shares this process's open files, project locks included, until it execs.
/// Tests that spawn children and tests that expect a released lock to be free take turns.
#[cfg(test)]
static CHILD_SPAWN: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod ipc_lifecycle_tests {

    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn refused_switch_restores_ipc_after_save_failure() {
        let _children = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!("nuzky-save-failure-{}", new_id()));
        let path = dir.join("project.nuzky");
        store::create(&path, &Project::new("still open")).unwrap();
        let (mut current, _) = OpenSession::open(path.clone()).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(current.prepare_switch().unwrap_err().to_string().contains("SAVE_FAILED"));
        assert!(current.listener.is_some());
        let remote = nuzky_mcp::ipc::Remote::connect(&path, false, false).unwrap().unwrap();
        let result = remote.call("get_state".into(), serde_json::json!({})).unwrap();
        assert_ne!(result.is_error, Some(true));
        assert_eq!(result.structured_content.unwrap()["name"], "still open");
        drop(remote);
        std::fs::remove_dir(&path).unwrap();
        current.host.session.disconnect().unwrap();
        drop(current);
    }

    #[cfg(unix)]
    #[test]
    fn squatted_agent_endpoint_still_opens_the_project() {
        let _children = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        use std::os::unix::fs::DirBuilderExt;
        let dir = std::env::temp_dir().join(format!("nuzky-squatted-{}", new_id()));
        let path = dir.join("project.nuzky");
        store::create(&path, &Project::new("no bridge")).unwrap();
        let socket = nuzky_mcp::ipc::socket_path(&path).unwrap();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(socket.parent().unwrap()).unwrap();
        std::fs::create_dir(&socket).unwrap();
        let opened = OpenSession::open(path.clone());
        std::fs::remove_dir(&socket).unwrap();
        let (current, _) = opened.unwrap();
        assert!(current.listener.is_none());
        let snapshot = current.snapshot(Vec::new()).unwrap();
        assert_eq!(snapshot.project.name, "no bridge");
        assert!(snapshot.agent_bridge_error.unwrap().starts_with("IPC_UNAVAILABLE"));
        current
            .host
            .session
            .edit(vec![EditCmd::RenameProject { name: "edited".into() }], None, Expect::default())
            .unwrap();
        drop(current);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn busy_recent_project_opens_the_next_one_with_a_notice() {
        let _children = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!("nuzky-busy-{}", new_id()));
        let (older, newer) = (dir.join("older.nuzky"), dir.join("newer.nuzky"));
        store::create(&older, &Project::new("Older")).unwrap();
        store::create(&newer, &Project::new("Newer")).unwrap();
        let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&older).unwrap().set_modified(an_hour_ago).unwrap();
        let agent = nuzky_session::ProjectSession::open(&newer, nuzky_session::Mode::Write, None).unwrap();
        let (opened, notice) = open_recent(store::list_in(&dir));
        let (current, _) = opened.unwrap();
        assert_eq!(current.snapshot(Vec::new()).unwrap().project.name, "Older");
        let notice = notice.unwrap();
        assert_eq!(
            notice,
            "“Newer” is open in another Nuzky window or an AI agent is editing it, so “Older” opened instead. Close it there, then open it from Projects."
        );
        let (opened, notice) = open_recent(store::list_in(&dir));
        assert!(opened.is_none() && notice.is_some());
        assert_eq!(store::list_in(&dir).len(), 2, "no new project is created while projects are busy");
        drop((current, agent));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn quitting_asks_about_real_work_and_waits_for_cancelled_jobs_to_clean_up() {
        let _children = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let kinds = |list: &[&str]| list.iter().map(|kind| kind.to_string()).collect::<Vec<_>>();
        assert_eq!(quit_question(&kinds(&["audio", "proxy", "split", "voice", "dereverb", "level"])), None);
        assert!(quit_question(&kinds(&["audio", "captions"])).unwrap().starts_with("Speech recognition"));
        assert!(quit_question(&kinds(&["transcription", "export"])).unwrap().starts_with("An export"));
        let dir = std::env::temp_dir().join(format!("nuzky-quit-{}", new_id()));
        let path = dir.join("project.nuzky");
        store::create(&path, &Project::new("quit")).unwrap();
        let (current, _) = OpenSession::open(path).unwrap();
        let unfinished = dir.join(".nuzky-part-agent.mp4");
        std::fs::write(&unfinished, b"partial").unwrap();
        let stamp = current.host.session.stamp();
        let file = unfinished.clone();
        current
            .host
            .start_job("agent", None, "export", stamp, move |cancel, _| {
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(100));
                std::fs::remove_file(&file).unwrap();
                anyhow::bail!("CANCELLED: job cancelled")
            })
            .unwrap();
        let jobs = Arc::new(Mutex::new(HashMap::new()));
        let workers = ["export:desktop", "audio:clip"].map(|id| {
            let flag = Arc::new(AtomicBool::new(false));
            jobs.lock().unwrap().insert(id.to_string(), flag.clone());
            let desktop = jobs.clone();
            std::thread::spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(100));
                desktop.lock().unwrap().remove(id);
            })
        });
        assert!(drain(&jobs, &current.host, Duration::from_secs(5)));
        assert!(!unfinished.exists(), "the agent export removed its unfinished file before quitting");
        assert!(jobs.lock().unwrap().is_empty(), "audio preparation also stops and removes its partial cache");
        for worker in workers {
            worker.join().unwrap();
        }
        drop(current);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn switching_with_slow_job_returns_promptly_and_retains_project_lock() {
        let _children = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!("nuzky-switch-{}", new_id()));
        let old_path = dir.join("old.nuzky");
        let next_path = dir.join("next.nuzky");
        store::create(&old_path, &Project::new("old")).unwrap();
        store::create(&next_path, &Project::new("next")).unwrap();
        let (mut current, _) = OpenSession::open(old_path.clone()).unwrap();
        let (next, _) = OpenSession::open(next_path).unwrap();
        let (release, wait) = mpsc::channel();
        let stamp = current.host.session.state().unwrap().stamp;
        current
            .host
            .start_job("client", None, "test", stamp, move |_, _| {
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(serde_json::json!({}))
            })
            .unwrap();
        let began = Instant::now();
        current.prepare_switch().unwrap();
        current = next;
        let elapsed = began.elapsed();
        let locked = nuzky_session::ProjectSession::open(&old_path, nuzky_session::Mode::Write, None).is_err();
        let reopened = OpenSession::open(old_path.clone()).err().unwrap().to_string();
        release.send(()).unwrap();
        assert!(reopened.starts_with("Nuzky is still finishing background work"), "{reopened}");
        assert!(elapsed < Duration::from_millis(300), "switch took {elapsed:?}");
        assert!(locked, "old project lock must survive until work ends");
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if nuzky_session::ProjectSession::open(&old_path, nuzky_session::Mode::Write, None).is_ok() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(current);
    }
}

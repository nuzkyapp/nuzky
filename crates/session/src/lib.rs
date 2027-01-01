//! One editing authority for user edits and agent runs, with ordered background saves.
pub mod hash;
pub mod host;
pub mod jobs;
pub mod network;
mod snapshot;
pub mod store;
pub mod summary;
pub mod turns;
pub mod used;
pub use snapshot::{Snapshot, snapshot_project};
pub mod transcripts;

mod changes;
mod elsewhere;
mod history;
mod recovery;
mod relink;
mod run;
mod storage;
mod types;
mod validate;
mod writer;

pub use history::{
    HISTORY_SUFFIX, HistoryList, MAX_VERSIONS, Restored, Target, VersionInfo, is_voiceover, keep_made, other_versions,
};
pub use relink::{missing, relink};
pub use storage::{
    json_temp_path, lock_project, on_set_aside, publish_new, read_settings, save as write_json_atomic, save_project,
    show_set_aside, take_set_aside, vacant,
};
pub use types::*;
use validate::validate_since;
pub use validate::{local_media_path, text_style, validate};

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc::Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::{
    Project,
    edit::{EditCmd, Editor, new_id},
    format::{self, Migration, Opened},
    model::ProjectTeam,
    speech::speech_layout_key,
    timelines::Shown,
};
use serde_json::Value;

use changes::changes;
use history::{History, Tip};
use run::{Answer, Run};
use writer::Writer;

pub const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Save user edits after 800 ms without another edit; explicit flushes and agent edits save immediately.
pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(800);
/// Continuous editing still saves this long after the oldest unsaved edit.
pub const SAVE_MAX_WAIT: Duration = Duration::from_secs(3);
/// A save that failed is tried again this often, also without another edit.
pub const SAVE_RETRY: Duration = Duration::from_secs(5);

struct Request {
    content: Value,
    expect: Expect,
    result: EditResult,
}

#[derive(Default)]
struct UiContext {
    selection: Vec<String>,
    playhead_us: i64,
}

struct Inner {
    // Writer joins before the exclusive lock is released.
    writer: Option<Writer>,
    _lock: Option<File>,
    path: PathBuf,
    mode: Mode,
    editor: Editor,
    epoch: String,
    run: Option<Run>,
    /// Counts the messages the user sent to the AI panel's agent.
    message: u64,
    /// The message each version kept beside the project was made for.
    beside: HashMap<u64, run::Message>,
    answer: Option<Answer>,
    history: History,
    stopped_runs: HashSet<String>,
    requests: HashMap<(String, String), Request>,
    recovery: Option<PathBuf>,
    ui: UiContext,
    /// The timelines the newest undo, redo or restore went to or changed, at the revision it made.
    shown: Option<(u64, Shown)>,
    /// The first and the last of the newest revisions that differ only in which timeline is open.
    only_opened: (u64, u64),
    /// The timeline opened to look at in a read-only project, whose file says another.
    looking_at: Option<String>,
    /// The person's other device that edits the project now; edits here are refused meanwhile.
    elsewhere: Option<String>,
    timeout: Duration,
    events: Option<Sender<SessionEvent>>,
    awake: Option<KeepAwake>,
    /// The steps that bring an older project, version or checkpoint up to this format.
    migrations: &'static [Migration],
}

/// The project an undo or redo step would restore and what the step was called.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPeek {
    pub label: String,
    /// The step is a whole AI run.
    pub ai: bool,
    /// The revision the step was read at; it describes undo or redo only while the project is still there.
    pub revision: u64,
    /// With the timeline open that the step would show.
    #[serde(serialize_with = "snapshot_project")]
    pub project: Project,
    /// The timelines it would go to or change besides the open one.
    pub shown: Shown,
}

/// Keeps the computer awake while the value it gives lives. The app gives one, so the computer does not go to sleep
/// while an AI run is open or a job the person may leave it to runs (`host::KEEPS_AWAKE`).
pub type KeepAwake = Arc<dyn Fn() -> Box<dyn Send> + Send + Sync>;

pub struct ProjectSession {
    inner: Arc<Mutex<Inner>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl ProjectSession {
    pub fn open(path: impl AsRef<Path>, mode: Mode, events: Option<Sender<SessionEvent>>) -> Result<Self> {
        Self::open_with_idle_timeout(path, mode, IDLE_TIMEOUT, events)
    }

    pub fn open_with_idle_timeout(
        path: impl AsRef<Path>,
        mode: Mode,
        timeout: Duration,
        events: Option<Sender<SessionEvent>>,
    ) -> Result<Self> {
        Self::open_migrating(path.as_ref(), mode, timeout, events, format::MIGRATIONS)
    }

    /// Opening for writing refuses a project a newer Nuzky saved with what this one does not know, and keeps the
    /// file of one in an older format beside it before anything saves it in this one.
    fn open_migrating(
        path: &Path,
        mode: Mode,
        timeout: Duration,
        events: Option<Sender<SessionEvent>>,
        migrations: &'static [Migration],
    ) -> Result<Self> {
        ensure!(!timeout.is_zero(), "Idle timeout must be positive");
        let path = dunce::canonicalize(path).context("Resolving project path")?;
        let lock = if mode == Mode::Write { Some(lock_project(&path, true)?) } else { None };
        let bytes = fs::read(&path).context("Reading project")?;
        let opened = read(&bytes, migrations)?;
        network::check(&opened.project)?;
        if mode == Mode::Write {
            if let Some(why) = opened.refusal() {
                bail!("NEWER_PROJECT: {why}");
            }
            if opened.migrated() {
                let backup = storage::back_up(&path, &bytes, opened.saved_by.as_deref())?;
                log::info!(
                    "Kept the project as it was before format {}: {}",
                    nuzky_engine::model::PROJECT_VERSION,
                    backup.display()
                );
            }
        }
        let editor = Editor::new(opened.project);
        let checkpoint = storage::sidecar(&path, ".checkpoint.json");
        let mut history = History::default();
        let mut writer = None;
        if mode == Mode::Write {
            history = History::load(&storage::sidecar(&path, HISTORY_SUFFIX));
            // The project as it opens is a version, unless it already is the newest one.
            history.tip = Some(Tip::user("Opened"));
            writer = Some(Writer::start(path.clone(), editor.revision, events.clone(), history.broken.clone())?);
        }
        // A run that ended with the app before it changed anything leaves nothing to ask about.
        if mode == Mode::Write
            && checkpoint.exists()
            && recovery::is_unchanged(&checkpoint, &editor.project, migrations)
        {
            fs::remove_file(&checkpoint).context("Removing run checkpoint")?;
        }
        let mut inner = Inner {
            writer,
            _lock: lock,
            path,
            mode,
            editor,
            epoch: format!("{}{}", new_id(), new_id()),
            run: None,
            message: 0,
            beside: HashMap::new(),
            answer: None,
            history,
            stopped_runs: HashSet::new(),
            requests: HashMap::new(),
            recovery: checkpoint.exists().then_some(checkpoint),
            ui: UiContext::default(),
            shown: None,
            only_opened: (0, 0),
            looking_at: None,
            elsewhere: None,
            timeout,
            events,
            awake: None,
            migrations,
        };
        inner.record();
        let inner = Arc::new(Mutex::new(inner));
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let worker = if mode == Mode::Write { Some(spawn_idle_worker(&inner, &stop, timeout)?) } else { None };
        Ok(Self { inner, stop, worker })
    }

    /// Reading never postpones an open run's idle auto-keep; only its owner does, with `touch_run`.
    pub fn state(&self) -> Result<SessionState> {
        let mut inner = self.inner.lock().unwrap();
        inner.refresh()?;
        Ok(SessionState {
            project: inner.editor.project.clone(),
            speech_layout_key: speech_layout_key(&inner.editor.project),
            stamp: inner.stamp(),
            open_run: inner.run.as_ref().map(|r| r.info.clone()),
            recovery_checkpoint: inner.recovery.clone(),
            selection: inner.ui.selection.clone(),
            playhead_us: inner.ui.playhead_us,
            shown: inner.shown.as_ref().filter(|(at, _)| *at == inner.editor.revision).map(|(_, shown)| shown.clone()),
            undo_run_id: inner.newest_run().map(str::to_owned),
            read_only: inner.mode == Mode::ReadOnly,
            elsewhere: inner.elsewhere.clone(),
        })
    }

    /// `state` with the timeline `timeline_id` open, whichever the user looks at now.
    pub fn state_on(&self, timeline_id: &str) -> Result<SessionState> {
        let mut state = self.state()?;
        if state.project.open_timeline().0 != timeline_id {
            state.project.open(timeline_id).context("This timeline was deleted")?;
            state.speech_layout_key = speech_layout_key(&state.project);
            (state.selection, state.playhead_us) = (Vec::new(), 0);
        }
        Ok(state)
    }

    /// Records from now on in `cache` which media the project uses (`used`), as long as it is open.
    pub fn record_media(&self, cache: &Path) {
        let inner = self.inner.lock().unwrap();
        match &inner.writer {
            Some(writer) => writer.record_media(cache, &inner.editor.project),
            None => used::record(cache, &inner.path, &inner.editor.project),
        }
    }

    pub fn keep_awake_with(&self, hook: KeepAwake) {
        self.inner.lock().unwrap().awake = Some(hook);
    }

    pub(crate) fn awake(&self) -> Option<Box<dyn Send>> {
        let hook = self.inner.lock().unwrap().awake.clone();
        hook.map(|hook| hook())
    }

    /// The id and name of the open timeline.
    pub fn timeline(&self) -> (String, String) {
        let inner = self.inner.lock().unwrap();
        let (id, name) = inner.editor.project.open_timeline();
        (id.to_owned(), name.to_owned())
    }

    /// Revision and session epoch without copying the project.
    pub fn stamp(&self) -> Stamp {
        self.inner.lock().unwrap().stamp()
    }

    /// A consistent project view with the availability of undo and redo.
    pub fn view(&self) -> Result<(SessionState, bool, bool)> {
        loop {
            let state = self.state()?;
            let inner = self.inner.lock().unwrap();
            if state.stamp.revision == inner.editor.revision {
                return Ok((state, inner.editor.can_undo(), inner.editor.can_redo()));
            }
        }
    }

    /// What undo (or with `redo`, redo) would restore, at the revision it was read at; None when there is nothing to.
    pub fn peek(&self, redo: bool) -> Option<HistoryPeek> {
        let inner = self.inner.lock().unwrap();
        let peek = inner.editor.peek(redo)?;
        let mut project = peek.project.clone();
        let shown = project.show_change(&inner.editor.project);
        Some(HistoryPeek {
            label: peek.label.into(),
            ai: peek.key.is_some_and(|key| key.starts_with("run:")),
            revision: inner.editor.revision,
            project,
            shown,
        })
    }

    /// The AI run undo (or with `redo`, redo) would take back or make again; None when that step is not one.
    pub fn next_run(&self, redo: bool) -> Option<String> {
        let inner = self.inner.lock().unwrap();
        inner.editor.peek(redo)?.key?.strip_prefix("run:").map(str::to_owned)
    }

    pub fn set_ui_context(&self, selection: Vec<String>, playhead_us: i64) {
        self.inner.lock().unwrap().ui = UiContext { selection, playhead_us };
    }

    /// Opens a timeline for the user, which is no undo step and no version. An agent's run opens one with
    /// `EditCmd::OpenTimeline`; a project open to look at shows it without saving which one is open.
    pub fn open_timeline(&self, timeline_id: &str) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        if inner.mode == Mode::ReadOnly {
            inner.editor.open(timeline_id)?;
            inner.looking_at = Some(timeline_id.to_owned());
            return Ok(inner.stamp());
        }
        inner.user_editable()?;
        inner.record();
        let revision = inner.editor.revision;
        if inner.editor.open(timeline_id)? {
            inner.only_opened_since(revision);
            inner.ui = UiContext::default();
            inner.changed(Origin::Opened);
            inner.schedule()?;
        }
        Ok(inner.stamp())
    }

    /// Makes the video one of `team`, or a personal one, for the person: no step to undo, and nothing in it changes.
    pub fn set_team(&self, team: Option<ProjectTeam>, expect: Expect) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        inner.check_expect(&expect)?;
        if let Some(team) = &team {
            validate::team(team)?;
        }
        if inner.editor.set_team(team) {
            inner.changed(Origin::User);
            inner.flush()?;
        }
        Ok(inner.stamp())
    }

    pub fn edit(&self, cmds: Vec<EditCmd>, coalesce: Option<String>, expect: Expect) -> Result<EditResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        ensure!(
            !coalesce.as_deref().is_some_and(|key| key.starts_with("run:")),
            "INVALID_REQUEST: run: coalesce keys are reserved"
        );
        inner.check_expect(&expect)?;
        let cmds = inner.on_timeline(cmds, &expect);
        let result = inner.apply(cmds, coalesce, Origin::User, None)?;
        inner.schedule()?;
        Ok(result)
    }

    /// Applies `cmds` in place of the newest undo step, as one user step that undoes to `before`. Refuses as a whole,
    /// changing nothing, while a run is open, when the project moved past `expect`, or when the newest step is not a
    /// user step that undoes to `before`.
    pub fn replace_newest(&self, before: &Project, cmds: Vec<EditCmd>, expect: Expect) -> Result<EditResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        inner.check_expect(&expect)?;
        ensure!(
            inner.editor.peek(false).is_some_and(|p| p.key.is_none() && p.project == before),
            "STALE_REVISION: the newest step is no longer the one to replace"
        );
        let revision = inner.editor.revision;
        let open = inner.editor.project.open_timeline().0.to_owned();
        inner.record();
        inner.editor.undo();
        match inner.apply(cmds, None, Origin::User, None) {
            Ok(result) => {
                inner.schedule()?;
                Ok(result)
            }
            Err(error) => {
                inner.editor.redo();
                inner.editor.project.open(&open)?;
                inner.editor.revision = revision;
                Err(error)
            }
        }
    }

    pub fn undo(&self) -> Result<Stamp> {
        self.undo_steps(1)
    }

    /// Takes back the newest `steps` at once.
    pub fn undo_steps(&self, steps: usize) -> Result<Stamp> {
        self.history(false, steps)
    }

    pub fn redo(&self) -> Result<Stamp> {
        self.history(true, 1)
    }

    fn history(&self, redo: bool, steps: usize) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        inner.record();
        if let Some(shown) = if redo { inner.editor.redo() } else { inner.editor.undo_steps(steps) } {
            inner.shown = Some((inner.editor.revision, shown));
            inner.changed(if redo { Origin::Redo } else { Origin::Undo });
            inner.history.tip = Some(Tip::user(if redo { "Redo" } else { "Undo" }));
            inner.record();
            inner.schedule()?;
        }
        Ok(inner.stamp())
    }

    pub fn path(&self) -> PathBuf {
        self.inner.lock().unwrap().path.clone()
    }

    /// Opened to read only: it never saves.
    pub fn read_only(&self) -> bool {
        self.inner.lock().unwrap().mode == Mode::ReadOnly
    }

    /// IPC listeners may remove stale endpoints only while this session owns the project lock.
    pub fn locked_path(&self) -> Result<PathBuf> {
        let inner = self.inner.lock().unwrap();
        ensure!(inner._lock.is_some(), "READ_ONLY: IPC listener requires project ownership");
        Ok(inner.path.clone())
    }

    /// Moves the project's modification time to now, which the home screen lists it by, without writing it.
    pub fn mark_opened(&self) -> Result<()> {
        self.inner.lock().unwrap().writer.as_ref().context("READ_ONLY: no writer")?.mark_opened()
    }

    /// Saves the project now, keeping an open AI run and the undo step being made as they are.
    pub fn flush(&self) -> Result<()> {
        let inner = self.inner.lock().unwrap();
        if inner.mode == Mode::Write {
            inner.flush()?;
        }
        Ok(())
    }

    /// A clean transport disconnect keeps edits as one undoable run and drains autosave.
    pub fn disconnect(&self) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        if inner.run.is_some() {
            inner.finish(EndAction::Keep)?;
        } else if inner.mode == Mode::Write {
            inner.record();
            inner.flush()?;
        }
        Ok(())
    }
}

impl Inner {
    fn stamp(&self) -> Stamp {
        Stamp { revision: self.editor.revision, session_epoch: self.epoch.clone() }
    }

    fn emit(&self, event: SessionEvent) {
        if let Some(events) = &self.events {
            let _ = events.send(event);
        }
    }

    fn changed(&self, origin: Origin) {
        match &origin {
            Origin::Undo => log::info!(target: "action", "undo"),
            Origin::Redo => log::info!(target: "action", "redo"),
            Origin::Restore => log::info!(target: "action", "restore version"),
            _ => {}
        }
        self.emit(SessionEvent::Changed { revision: self.editor.revision, origin });
    }

    /// A read-only session follows the project file another session writes.
    fn refresh(&mut self) -> Result<()> {
        if self.mode == Mode::ReadOnly {
            let mut project = read(&fs::read(&self.path).context("Reading project")?, self.migrations)?.project;
            // The timeline looked at may be gone from the file since.
            if self.looking_at.as_deref().is_some_and(|id| project.open(id).is_err()) {
                self.looking_at = None;
            }
            if self.editor.project != project {
                self.editor.project = project;
                self.editor.revision += 1;
            }
            let checkpoint = storage::sidecar(&self.path, ".checkpoint.json");
            self.recovery = checkpoint.exists().then_some(checkpoint);
        }
        Ok(())
    }

    fn writable(&self) -> Result<()> {
        ensure!(self.mode == Mode::Write, "READ_ONLY: restart with --allow-write to edit");
        Ok(())
    }

    fn recovered(&self) -> Result<()> {
        ensure!(
            self.recovery.is_none(),
            "RECOVERY_PENDING: inspect and resolve the leftover checkpoint before editing"
        );
        Ok(())
    }

    /// The project differs from what it was at `revision` only in which timeline is open.
    fn only_opened_since(&mut self, revision: u64) {
        let first = if self.only_opened.1 == revision { self.only_opened.0 } else { revision };
        self.only_opened = (first, self.editor.revision);
    }

    fn user_editable(&mut self) -> Result<()> {
        self.expire()?;
        self.writable()?;
        self.here()?;
        ensure!(self.run.is_none(), "RUN_ACTIVE: stop the open run before editing");
        self.recovered()
    }

    fn here(&self) -> Result<()> {
        match &self.elsewhere {
            Some(device) => bail!("EDITED_ELSEWHERE: {device} edits this project now"),
            None => Ok(()),
        }
    }

    fn check_expect(&self, expect: &Expect) -> Result<()> {
        if let Some(expected) = expect.revision {
            let (first, last) = self.only_opened;
            let only_opened = expect.timeline.is_some() && last == self.editor.revision && expected >= first;
            ensure!(
                expected == self.editor.revision || only_opened && expected <= last,
                "STALE_REVISION: expected {expected}, current {}",
                self.editor.revision
            );
        }
        let project = match &expect.timeline {
            Some(id) => &self.editor.project.viewing(id)?,
            None => &self.editor.project,
        };
        if let Some(expected) = &expect.speech_layout_key {
            ensure!(expected == &speech_layout_key(project), "SPEECH_CHANGED: timeline speech changed");
        }
        Ok(())
    }

    /// `cmds` for the timeline they were made for, which the user may have left since; the open one stays open.
    fn on_timeline(&self, mut cmds: Vec<EditCmd>, expect: &Expect) -> Vec<EditCmd> {
        let open = self.editor.project.open_timeline().0;
        if let Some(id) = expect.timeline.as_deref().filter(|id| *id != open) {
            cmds.insert(0, EditCmd::OpenTimeline { timeline_id: id.to_owned() });
            cmds.push(EditCmd::OpenTimeline { timeline_id: open.to_owned() });
        }
        cmds
    }

    fn apply(
        &mut self,
        cmds: Vec<EditCmd>,
        coalesce: Option<String>,
        origin: Origin,
        tell: Option<Tell>,
    ) -> Result<EditResult> {
        // An edit that starts a new undo step ends the one before, which becomes a version.
        let continues = coalesce.is_some() && self.editor.coalescing() == coalesce.as_deref();
        let keyed = coalesce.is_some();
        if !continues {
            self.record();
        }
        let tip = match &origin {
            Origin::Run { run_id, label } => Tip::new(label.clone(), Some(run_id.clone())),
            _ => Tip::user(history::label(&cmds)),
        };
        let action = (!continues).then(|| history::action(&cmds));
        let before = self.editor.project.clone();
        let revision = self.editor.revision;
        let mut outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.editor.apply_batch_checked(cmds, coalesce, |project| validate_since(project, &before))
        }))
        .map_err(|_| anyhow::anyhow!("EDIT_REJECTED: engine failed while applying the batch; project unchanged"))?
        .map_err(|error| anyhow::anyhow!("EDIT_REJECTED: {error:#}"))?;
        outcome.select.retain(|id| self.editor.project.all_tracks().any(|t| t.clips.iter().any(|c| &c.id == id)));
        let (changed, clips) = changes(&before, &self.editor.project, &outcome);
        let told = tell.map(|tell| tell(&before, &self.editor.project, &outcome)).unwrap_or_default();
        if self.editor.project.same_as(&before) {
            if self.editor.project.open_timeline() != before.open_timeline() {
                self.only_opened_since(revision);
                self.changed(origin);
            }
        } else {
            if !continues {
                self.editor.name_step(&tip.label);
                let who = if matches!(origin, Origin::Run { .. }) { "ai" } else { "user" };
                log::info!(target: "action", "{who} {}", action.as_deref().unwrap_or_default());
            }
            self.changed(origin);
            match &mut self.history.tip {
                Some(open) if continues => open.at_ms = tip.at_ms,
                slot => *slot = Some(tip),
            }
            // Without a key the step cannot grow, so it is a version at once.
            if !keyed {
                self.record();
            }
        }
        Ok(EditResult { stamp: self.stamp(), outcome, changed, clips, graphics: Vec::new(), told })
    }

    fn schedule(&self) -> Result<()> {
        self.writer.as_ref().context("READ_ONLY: no writer")?.schedule(&self.editor.project, self.editor.revision)
    }

    fn flush(&self) -> Result<()> {
        self.writer.as_ref().context("READ_ONLY: no writer")?.flush(&self.editor.project, self.editor.revision)
    }
}

/// The project in `bytes` in this Nuzky's format, valid.
fn read(bytes: &[u8], migrations: &[Migration]) -> Result<Opened> {
    format::read_with(bytes, migrations)?.checked(validate)
}

fn spawn_idle_worker(
    inner: &Arc<Mutex<Inner>>,
    stop: &Arc<(Mutex<bool>, Condvar)>,
    timeout: Duration,
) -> Result<JoinHandle<()>> {
    let (inner, stop) = (Arc::downgrade(inner), stop.clone());
    std::thread::Builder::new()
        .name("nuzky-session-idle".into())
        .spawn(move || {
            let (flag, wake) = &*stop;
            loop {
                let stopped = flag.lock().unwrap();
                let (stopped, _) =
                    wake.wait_timeout_while(stopped, timeout.min(Duration::from_secs(1)), |stop| !*stop).unwrap();
                if *stopped {
                    break;
                }
                drop(stopped);
                let Some(inner) = inner.upgrade() else { break };
                if let Err(error) = inner.lock().unwrap().expire() {
                    eprintln!("Cannot end idle run: {error:#}");
                }
            }
        })
        .context("Starting session idle timer")
}

impl Drop for ProjectSession {
    fn drop(&mut self) {
        *self.stop.0.lock().unwrap() = true;
        self.stop.1.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Err(error) = self.disconnect() {
            eprintln!("Cannot finish disconnected run: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests;

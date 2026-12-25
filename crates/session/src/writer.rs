use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Instant;

use anyhow::{Context, Result};
use nuzky_engine::Project;

use crate::history::{HISTORY_SUFFIX, Write};
use crate::used::Recorder;
use crate::{SAVE_DEBOUNCE, SAVE_MAX_WAIT, SAVE_RETRY, SessionEvent, storage};

struct Snapshot {
    project: Project,
    revision: u64,
}

enum Message {
    Schedule(Snapshot),
    Flush(Snapshot, Sender<Result<()>>),
    Checkpoint(serde_json::Value, Sender<Result<()>>),
    History(Write),
    MarkOpened(Sender<Result<()>>),
    /// Records the project's media in this cache from now on (`used`).
    RecordMedia(PathBuf, Box<Project>),
    Stop,
}

pub(crate) struct Writer {
    tx: Sender<Message>,
    worker: Option<JoinHandle<()>>,
}

impl Writer {
    /// A failed write of the versions sets `broken`, so the next one replaces the file whole.
    /// The file on disk holds the project at `revision`, as it was opened.
    pub(crate) fn start(
        path: PathBuf,
        revision: u64,
        events: Option<Sender<SessionEvent>>,
        broken: Arc<AtomicBool>,
    ) -> Result<Self> {
        let saved = on_disk(&path).map(|file| (revision, file));
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("nuzky-session-writer".into())
            .spawn(move || write_loop(path, saved, events, broken, rx))
            .context("Starting project writer")?;
        Ok(Self { tx, worker: Some(worker) })
    }

    pub(crate) fn checkpoint(&self, value: serde_json::Value) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Message::Checkpoint(value, tx)).context("SAVE_FAILED: project writer stopped")?;
        rx.recv().context("SAVE_FAILED: project writer stopped")?
    }

    /// Versions are written in order with the saves, without waiting for them.
    pub(crate) fn history(&self, write: Write) {
        let _ = self.tx.send(Message::History(write));
    }

    pub(crate) fn schedule(&self, project: &Project, revision: u64) -> Result<()> {
        self.tx
            .send(Message::Schedule(Snapshot { project: project.clone(), revision }))
            .context("SAVE_FAILED: project writer stopped")
    }

    pub(crate) fn record_media(&self, cache: &Path, project: &Project) {
        let _ = self.tx.send(Message::RecordMedia(cache.to_owned(), Box::new(project.clone())));
    }

    pub(crate) fn mark_opened(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Message::MarkOpened(tx)).context("project writer stopped")?;
        rx.recv().context("project writer stopped")?
    }

    pub(crate) fn flush(&self, project: &Project, revision: u64) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Message::Flush(Snapshot { project: project.clone(), revision }, tx))
            .context("SAVE_FAILED: project writer stopped")?;
        rx.recv().context("SAVE_FAILED: project writer stopped")?
    }
}

type OnDisk = Option<(u64, (u64, std::time::SystemTime))>;

fn write_loop(
    path: PathBuf,
    mut saved: OnDisk,
    events: Option<Sender<SessionEvent>>,
    broken: Arc<AtomicBool>,
    rx: Receiver<Message>,
) {
    let mut pending: Option<Snapshot> = None;
    let mut oldest = Instant::now();
    let mut failed = false;
    // `saved`: the revision on disk, with the file it is in. Flushing it again while the file is
    // unchanged would only move its modification time, which the home screen reads as when the project
    // was last opened: the project Nuzky reopens on start would jump to Today every time it is closed.
    // Why the versions could not be written, shown as the save state until a write succeeds.
    let mut versions_error: Option<String> = None;
    let mut latest = 0;
    let mut recorder: Option<Recorder> = None;
    loop {
        let message = if pending.is_some() {
            // A steady stream of edits must not postpone the save past the maximum wait.
            let wait =
                if failed { SAVE_RETRY } else { SAVE_DEBOUNCE.min(SAVE_MAX_WAIT.saturating_sub(oldest.elapsed())) };
            let received = if wait.is_zero() { Err(RecvTimeoutError::Timeout) } else { rx.recv_timeout(wait) };
            match received {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(snapshot) = pending.take() {
                        failed = save(&path, &events, &snapshot, &versions_error).is_err();
                        if failed {
                            pending = Some(snapshot);
                        } else {
                            saved = on_disk(&path).map(|file| (snapshot.revision, file));
                            recorder.iter_mut().for_each(|recorder| recorder.see(&snapshot.project));
                        }
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => None,
            }
        } else {
            rx.recv().ok()
        };
        match message {
            Some(Message::Schedule(snapshot)) => {
                latest = snapshot.revision;
                if pending.is_none() || failed {
                    oldest = Instant::now();
                }
                failed = false;
                pending = Some(snapshot);
            }
            Some(Message::Flush(snapshot, reply)) => {
                pending = None;
                let revision = snapshot.revision;
                latest = revision;
                if saved.is_some_and(|(at, file)| at == revision && on_disk(&path) == Some(file)) {
                    notify(&events, revision, versions_error.clone());
                    let _ = reply.send(Ok(()));
                    continue;
                }
                let result = save(&path, &events, &snapshot, &versions_error);
                recorder.iter_mut().for_each(|recorder| recorder.see(&snapshot.project));
                failed = result.is_err();
                if failed {
                    pending = Some(snapshot);
                } else {
                    saved = on_disk(&path).map(|file| (revision, file));
                }
                let _ = reply.send(result);
            }
            Some(Message::RecordMedia(cache, project)) => {
                recorder.insert(Recorder::new(&cache, &path)).see(&project);
            }
            Some(Message::MarkOpened(reply)) => {
                let unchanged = saved.is_some_and(|(_, file)| on_disk(&path) == Some(file));
                let result = mark_opened(&path);
                if result.is_ok() && unchanged {
                    saved = saved.zip(on_disk(&path)).map(|((revision, _), file)| (revision, file));
                }
                let _ = reply.send(result);
            }
            Some(Message::Checkpoint(value, reply)) => {
                let result = storage::save_waiting(&storage::sidecar(&path, ".checkpoint.json"), &value)
                    .context("SAVE_FAILED: saving checkpoint");
                let _ = reply.send(result);
            }
            Some(Message::History(write)) => {
                let file = storage::sidecar(&path, HISTORY_SUFFIX);
                if let Some(recorder) = &mut recorder {
                    let (Write::Append(versions) | Write::Replace(versions)) = &write;
                    recorder.see_versions(versions);
                }
                let result = match write {
                    Write::Append(line) => append(&file, &line),
                    Write::Replace(text) => storage::save_bytes(&file, text.as_bytes(), true),
                };
                versions_error = result.err().map(|error| format!("SAVE_FAILED: saving versions: {error:#}"));
                if let Some(error) = &versions_error {
                    eprintln!("{error}");
                    broken.store(true, Ordering::Relaxed);
                    notify(&events, latest, Some(error.clone()));
                }
            }
            Some(Message::Stop) | None => {
                if let Some(snapshot) = pending {
                    let _ = save(&path, &events, &snapshot, &versions_error);
                    recorder.iter_mut().for_each(|recorder| recorder.see(&snapshot.project));
                }
                break;
            }
        }
    }
}

/// The save state it reports also says when the versions could not be written.
fn save(
    path: &std::path::Path,
    events: &Option<Sender<SessionEvent>>,
    snapshot: &Snapshot,
    versions_error: &Option<String>,
) -> Result<()> {
    let result = storage::save_waiting(path, &nuzky_engine::format::Saved::new(&snapshot.project))
        .context("SAVE_FAILED: saving project");
    let error = result.as_ref().err().map(|error| format!("{error:#}")).or_else(|| versions_error.clone());
    notify(events, snapshot.revision, error);
    result
}

fn notify(events: &Option<Sender<SessionEvent>>, revision: u64, error: Option<String>) {
    if let Some(events) = events {
        let _ = events.send(SessionEvent::Saved { revision, error });
    }
}

/// Never through a link: it could lead to another project's versions or out of the project's folder.
fn append(path: &Path, text: &str) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => anyhow::ensure!(meta.is_file(), "{} is not a plain file", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("Checking versions"),
    }
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(path).context("Opening versions")?;
    file.write_all(text.as_bytes()).context("Writing versions")
}

/// Moves the file's modification time to now without writing it.
fn mark_opened(path: &Path) -> Result<()> {
    std::fs::File::options().write(true).open(path)?.set_modified(std::time::SystemTime::now())?;
    Ok(())
}

/// The file's size and modification time, to notice it changed or went away since the last save.
fn on_disk(path: &std::path::Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

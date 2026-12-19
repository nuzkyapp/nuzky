//! The sample video of the tour for new users: opening it as a new project, and the tour's AI edit of it. That
//! edit is Nuzky's own, with no agent, network or model: a real run of the project's session, live on the
//! timeline, that the user can stop and undo in one step like any agent's.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::Asset;
use nuzky_session::{host::Host, transcripts::TranscriptStore};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, ImportResult, OpenSession, err, store};

use nuzky_core::sample::{BREATH, PROJECT};
pub(crate) use nuzky_core::sample::{SampleRun, install};

/// A new project of the sample video, opened like one made from media; each call makes a new one, uncut. It
/// lives outside the projects folder, so it never shows among the projects or opens at the next start.
#[tauri::command]
pub async fn open_sample(app: AppHandle) -> CmdResult<ImportResult> {
    log::info!(target: "action", "open the sample video");
    let (path, asset) = tauri::async_runtime::spawn_blocking(|| {
        let data = nuzky_engine::data_dir().context("Nuzky has no folder for its data")?;
        anyhow::Ok((tour_project(&data.join("tour")), install(&data, &TranscriptStore::open()?)?))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    crate::open_new_project(&app, path, PROJECT, vec![asset], Vec::new(), Vec::new())
}

/// Whether `path` is a tour's own project, `<id>.nuzky` in the tour folder; reels made of it sit beside it as
/// `<id>-reel-<n>.nuzky` and are the person's.
pub(crate) fn is_tour_project(path: &Path) -> bool {
    let parent = path.parent().and_then(Path::file_name).is_some_and(|name| name == "tour");
    let id = path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.chars().all(|c| c.is_ascii_hexdigit()));
    parent && id && path.extension().is_some_and(|x| x == store::EXTENSION)
}

/// A new project file in `dir`, after removing the earlier tours' projects there that nothing has open.
fn tour_project(dir: &Path) -> PathBuf {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !is_tour_project(&path) {
            continue;
        }
        let Ok(lock) = nuzky_session::lock_project(&path, true) else { continue };
        let _ = std::fs::remove_dir_all(crate::agent_panel::chats_dir(&path));
        for suffix in [nuzky_session::HISTORY_SUFFIX, ".checkpoint.json"] {
            let _ = std::fs::remove_file(store::sidecar(&path, suffix));
        }
        let _ = std::fs::remove_file(&path);
        drop(lock);
        let _ = std::fs::remove_file(store::sidecar(&path, ".lock"));
    }
    dir.join(format!("{}.{}", new_id(), store::EXTENSION))
}

/// The tour's AI edit of the open sample project. Stop in the top bar ends it with what it did so far, and
/// it then fails with CANCELLED.
#[tauri::command]
pub async fn sample_run(app: AppHandle, expected_epoch: Option<String>) -> CmdResult<SampleRun> {
    tauri::async_runtime::spawn_blocking(move || {
        let (host, run_id, samples) =
            begin(&app.state::<AppState>().session, expected_epoch.as_deref()).map_err(err)?;
        nuzky_core::sample::run(&host, &run_id, &samples, BREATH).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Opens the run while the app's project is still the one the caller saw, so opening another project ends the
/// run and with it the edit.
fn begin(session: &Mutex<OpenSession>, expected_epoch: Option<&str>) -> Result<(Arc<Host>, String, Vec<Asset>)> {
    let current = crate::lock_session(session, expected_epoch).map_err(anyhow::Error::msg)?;
    let host = current.host.clone();
    let (run_id, samples) = nuzky_core::sample::begin(&host)?;
    Ok((host, run_id, samples))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::{EditCmd, TimeRange};
    use nuzky_session::{EndAction, Expect, Mode, ProjectSession};
    use std::time::Duration;

    /// A data folder of its own, with no models in it, and the sample installed there.
    fn installed(name: &str) -> (PathBuf, TranscriptStore, Asset) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp-test").join(format!("sample-{name}-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(dir).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        let asset = install(&dir, &store).unwrap();
        (dir, store, asset)
    }

    /// `host`'s project open in the app, and the test's own hold on it.
    fn app(host: Host) -> (Mutex<OpenSession>, Arc<Host>) {
        let path = host.session.path();
        let host = Arc::new(host);
        let current = OpenSession {
            host: host.clone(),
            listener: None,
            bridge_error: None,
            path,
            stopped: Arc::default(),
            learn_at: Arc::default(),
        };
        (Mutex::new(current), host)
    }

    /// The sample as `open_sample` opens it.
    fn opened(name: &str) -> (PathBuf, Mutex<OpenSession>, Arc<Host>) {
        let (dir, transcripts, asset) = installed(name);
        let path = dir.join("projects/sample.nuzky");
        crate::store::create(&path, &crate::store::project_from_media(PROJECT, vec![asset]).unwrap()).unwrap();
        let session = ProjectSession::open(&path, Mode::Write, None).unwrap();
        let (app, host) = app(Host { session, jobs: Default::default(), transcripts, cache_dir: dir.join("cache") });
        (dir, app, host)
    }

    /// The tour's edit as `sample_run` makes it.
    fn tour(app: &Mutex<OpenSession>, breath: Duration) -> Result<SampleRun> {
        let (host, run_id, samples) = begin(app, None)?;
        nuzky_core::sample::run(&host, &run_id, &samples, breath)
    }

    /// Closes the project as the app does, then removes its folder once nothing holds the project.
    fn close(dir: PathBuf, app: Mutex<OpenSession>, host: Arc<Host>) {
        drop(app);
        while Arc::strong_count(&host) > 1 {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_new_tour_removes_the_earlier_tours_projects_but_the_open_one() {
        let (dir, _, asset) = installed("again");
        let tours = dir.join("tour");
        let project = crate::store::project_from_media(PROJECT, vec![asset]).unwrap();
        let earlier = tour_project(&tours);
        crate::store::create(&earlier, &project).unwrap();
        let history = store::sidecar(&earlier, nuzky_session::HISTORY_SUFFIX);
        std::fs::write(&history, "{}").unwrap();
        let reel = tours.join(format!("{}-reel-1.nuzky", new_id()));
        crate::store::create(&reel, &project).unwrap();
        let open = tour_project(&tours);
        assert!(!earlier.exists() && !history.exists() && !store::sidecar(&earlier, ".lock").exists());
        assert!(reel.exists() && !is_tour_project(&reel) && is_tour_project(&open));
        crate::store::create(&open, &project).unwrap();
        let session = ProjectSession::open(&open, Mode::Write, None).unwrap();
        let next = tour_project(&tours);
        assert!(open.exists() && next != open);
        drop(session);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_tour_edit_cuts_and_captions_the_sample_as_one_run_that_one_undo_takes_back() {
        let (dir, app, host) = opened("run");
        let original = host.session.state().unwrap().project;
        assert_eq!((original.name.as_str(), original.canvas.width, original.canvas.height), (PROJECT, 1920, 1080));

        let done = tour(&app, Duration::ZERO).unwrap();
        let state = host.session.state().unwrap();
        let edited = state.project;
        assert!(state.open_run.is_none());
        assert_eq!((done.before_us, done.after_us), (original.duration_us(), edited.duration_us()));
        // Over 3 s of pauses go, and nothing else: the run's label promises only pauses.
        assert!(done.after_us < done.before_us - 3_000_000 && done.pauses >= 10, "{done:?}");
        assert_eq!((done.words, done.retakes), (0, 0), "{done:?}");
        // The run's card says the same.
        let card = nuzky_session::summary::summarize(&original, &edited);
        assert!(card.iter().any(|c| c.text == format!("Added {} captions", done.captions)), "{card:?}");
        assert!(done.captions >= 20, "{done:?}");
        // The export's credits name her as the footage, cut.
        let credits = nuzky_engine::credits::credits(&edited).unwrap();
        assert!(credits.starts_with("Video:\n\"Stop Performing") && credits.contains("by Dianne Glavaš"), "{credits}");
        assert!(credits.ends_with("licensed under CC BY 3.0 (https://creativecommons.org/licenses/by/3.0/). Cut.\n"));

        // Nothing is learned from the sample: neither its export nor the creator's edits after the AI's cut.
        let learns = |edited| {
            let project = host.session.state().unwrap().project;
            nuzky_mcp::style::moment(&host.session, project, false, edited).unwrap().is_some()
        };
        assert!(!learns(false));
        host.session.undo().unwrap();
        assert_eq!(host.session.state().unwrap().project, original);
        host.session.redo().unwrap();
        let cut = EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us: 0, end_us: 500_000 }],
            keep_track_ids: None,
        };
        host.session.edit(vec![cut], None, Expect::default()).unwrap();
        assert!(!learns(true) && !learns(false));
        close(dir, app, host);
    }

    #[test]
    fn stop_ends_the_tour_edit_with_what_it_did() {
        let (dir, app, host) = opened("stop");
        let original = host.session.state().unwrap().project;
        std::thread::scope(|scope| {
            let running = scope.spawn(|| tour(&app, Duration::from_secs(10)));
            // Stop in the top bar, once the cut shows and the captions wait.
            while host.session.state().unwrap().project.duration_us() == original.duration_us() {
                std::thread::sleep(Duration::from_millis(20));
            }
            host.end_open_run(EndAction::Keep).unwrap();
            let error = running.join().unwrap().unwrap_err().to_string();
            assert!(error.starts_with("CANCELLED"), "{error}");
        });
        let state = host.session.state().unwrap();
        assert!(state.open_run.is_none());
        assert!(!state.project.tracks.iter().any(|t| t.is_captions()));
        host.session.undo().unwrap();
        assert_eq!(host.session.state().unwrap().project, original);
        close(dir, app, host);
    }

    #[test]
    fn opening_another_project_stops_the_tour_edit_before_it_starts() {
        let (dir, app, host) = opened("switch");
        let original = host.session.state().unwrap().project;
        let epoch = host.session.stamp().session_epoch;
        assert!(begin(&app, Some("another")).err().unwrap().to_string().starts_with("EPOCH_CHANGED"));
        let (worker, run_id, samples) = begin(&app, Some(&epoch)).unwrap();
        // Another project opens before the worker edits.
        app.lock().unwrap().prepare_switch().unwrap();
        let error = nuzky_core::sample::run(&worker, &run_id, &samples, Duration::ZERO).unwrap_err().to_string();
        assert!(error.starts_with("CANCELLED"), "{error}");
        drop(worker);
        assert!(host.session.state().unwrap().open_run.is_none());
        assert_eq!(crate::store::load(&host.session.path()).unwrap(), original);
        close(dir, app, host);
    }

    #[test]
    fn the_tour_edit_is_only_for_the_sample_and_never_inside_another_run() {
        let (dir, host) = nuzky_core::transcript::fixtures::fixture();
        let (app, host) = app(host);
        let refused = tour(&app, Duration::ZERO).unwrap_err().to_string();
        assert!(refused.starts_with("NOT_SAMPLE"), "{refused}");
        let agent = host.session.begin_run("Agent".into()).unwrap().run_id;
        let refused = tour(&app, Duration::ZERO).unwrap_err().to_string();
        assert!(refused.starts_with("RUN_ACTIVE"), "{refused}");
        host.session.end_run(&agent, EndAction::Keep).unwrap();
        close(dir, app, host);
    }
}

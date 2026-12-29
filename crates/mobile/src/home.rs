//! What the Projects, Search and Settings screens ask for: managing projects and collections, the Trash, search in what
//! was said, the space Nuzky takes, the report of a problem, and the tour's own edit of the sample video.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, ensure};
use nuzky_core::diagnostics::{self, Computer};
use nuzky_core::feedback::{self, FeedbackKind};
use nuzky_core::library::{Library, key};
use nuzky_core::{storage, telemetry};
use nuzky_engine::edit::EditCmd;
use nuzky_mcp::style::Store;
use nuzky_session::Expect;
use nuzky_session::host::Host;
use nuzky_session::store;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::{Open, wait_released};
use crate::{App, jobs, trash};

pub const AREA: Area = Area { free, app, project };

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "holdMedia" => args.read::<Vec<String>>("folders").map(|folders| {
            trash::hold(&folders, args.flag("on"));
            Value::Null
        }),
        "trashed" => Ok(json!(trash::list(&store::data_dir()))),
        "styleSettings" => Ok(json!(Store::default().settings())),
        "setStyleSettings" => args.read("settings").and_then(|settings| {
            Store::default().save_settings(&settings)?;
            Ok(json!(Store::default().settings()))
        }),
        "settingsSetAside" => Ok(json!(nuzky_session::take_set_aside())),
        "closedUnexpectedly" => {
            telemetry::booted();
            Ok(json!(diagnostics::crashed_before() && !TOLD.swap(true, Ordering::Relaxed)))
        }
        "uiError" => args.text("message").map(|message| {
            diagnostics::ui_error(&message);
            Value::Null
        }),
        "feedback" => {
            args.read::<FeedbackKind>("kind").map(|kind| json!({ "url": feedback::feedback_url(kind, VERSION) }))
        }
        _ => return None,
    })
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    let library = &app.library;
    Some(match method {
        "renameProject" => rename(args, app),
        "duplicateProject" => duplicate(args, app),
        "trashProjects" => put_in_trash(args, app),
        "restoreProjects" => args.read::<Vec<String>>("ids").and_then(|ids| {
            let library = library.clone();
            job(move || {
                trash::restore(&library, &ids)?;
                crate::nearby::restored(&ids);
                Ok(Value::Null)
            })
        }),
        "deleteTrashed" => args.read::<Option<Vec<String>>>("ids").and_then(|ids| {
            let open = app.open.as_ref().map(|open| open.host.clone());
            job(move || {
                log::info!(target: "action", "delete from the Trash");
                let data = store::data_dir();
                // A full phone cannot save the open project before something is deleted, so what it uses stays.
                let mut kept = BTreeSet::new();
                let unsaved = open.filter(|open| save(Some(open)).is_err());
                if let Some(open) = &unsaved {
                    kept = trash::named(&data, &serde_json::to_string(&open.session.state()?.project)?);
                }
                let freed = trash::delete(&data, ids.as_deref(), &kept)?;
                if let Err(error) = save(unsaved.as_deref()) {
                    log::warn!("the open project is still not saved: {error:#}");
                }
                Ok(json!({ "freed": freed }))
            })
        }),
        "createCollection" => {
            args.text("name").and_then(|name| library.create_collection(&name)).map(|collection| json!(collection))
        }
        "renameCollection" => {
            args.text("id").and_then(|id| library.rename_collection(&id, &args.text("name")?)).map(|()| Value::Null)
        }
        "deleteCollection" => {
            args.text("id").and_then(|id| library.delete_collection(&id)).map(|deleted| json!(deleted))
        }
        "restoreCollection" => {
            args.read("deleted").and_then(|deleted| library.restore_collection(deleted)).map(|()| Value::Null)
        }
        "setCollection" => keys(args)
            .and_then(|paths| library.set_collection(&paths, args.maybe_text("collection")))
            .map(|()| Value::Null),
        "searchSaid" => args.text("query").and_then(|query| {
            let (library, collection) = (library.clone(), args.maybe_text("collection").map(str::to_owned));
            job(move || said(&library, &query, collection.as_deref()))
        }),
        "storageUsage" => {
            let cache = app.cache.clone();
            job(move || usage(&cache))
        }
        "freeMedia" => free_media(args, app),
        "tidy" => {
            let (open, cache) = (app.open.as_ref().map(|open| open.host.clone()), app.cache.clone());
            job(move || {
                save(open.as_deref())?;
                tidy(&cache).map(|()| Value::Null)
            })
        }
        "diagnostics" => {
            let (host, cache) = (app.open.as_ref().map(|open| open.host.clone()), app.cache.clone());
            job(move || Ok(json!(report(host.as_deref(), &cache).full)))
        }
        "reportProblem" => args.text("description").and_then(|description| {
            let (host, cache) = (app.open.as_ref().map(|open| open.host.clone()), app.cache.clone());
            job(move || {
                let report = report(host.as_deref(), &cache);
                let url = feedback::bug_url(VERSION, &description, &report.summary);
                let text = diagnostics::report_text(&description, report.full);
                Ok(json!({ "path": diagnostics::save_report(&cache.join("reports"), &text)?, "url": url }))
            })
        }),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, _cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "sampleRun" => sample_run(args, open),
        _ => return None,
    })
}

/// Work on the library that may wait for a project's lock or read many files.
fn job(work: impl FnOnce() -> Result<Value> + Send + 'static) -> Result<Value> {
    jobs::spawn("library", move |_, _| work())
}

/// Saves the open project, so its file names every video it shows before unused ones go.
fn save(open: Option<&Host>) -> Result<()> {
    open.map_or(Ok(()), |host| host.session.flush())
}

/// The projects `paths` names, as the library knows them.
fn keys(args: &Args) -> Result<Vec<String>> {
    Ok(args.read::<Vec<PathBuf>>("paths")?.iter().map(|path| key(path)).collect())
}

/// A project's path as the shell knows it: iOS gives the app its folder under another name than its canonical one.
pub fn shown(path: &str) -> String {
    let data = store::data_dir();
    match Path::new(path).strip_prefix(key(&data)) {
        Ok(rest) => data.join(rest).to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    }
}

/// The project at `path` when it is the open one.
fn opened(app: &App, path: &str) -> Option<Arc<Host>> {
    app.open.as_ref().filter(|open| key(&open.path) == path).map(|open| open.host.clone())
}

fn rename(args: &Args, app: &App) -> Result<Value> {
    let (path, name) = (key(Path::new(&args.text("path")?)), args.text("name")?);
    ensure!(!name.trim().is_empty(), "A project needs a name.");
    let (open, library) = (opened(app, &path), app.library.clone());
    job(move || {
        match open {
            Some(host) => {
                host.session.edit(vec![EditCmd::RenameProject { name }], None, Expect::default())?;
                host.session.flush()?;
            }
            None => {
                wait_released(Path::new(&path));
                library.rename(Path::new(&path), &name)?;
            }
        }
        Ok(Value::Null)
    })
}

fn duplicate(args: &Args, app: &App) -> Result<Value> {
    let path = key(Path::new(&args.text("path")?));
    let (open, library) = (opened(app, &path), app.library.clone());
    job(move || {
        log::info!(target: "action", "duplicate a project");
        let project = open.map(|host| host.session.state().map(|state| state.project)).transpose()?;
        Ok(json!(shown(&library.duplicate(Path::new(&path), project)?)))
    })
}

fn put_in_trash(args: &Args, app: &App) -> Result<Value> {
    let paths = keys(args)?;
    let current = app.open.as_ref().map(|open| key(&open.path)).unwrap_or_default();
    let library = app.library.clone();
    job(move || {
        log::info!(target: "action", "move {} projects to the Trash", paths.len());
        for path in &paths {
            wait_released(Path::new(path));
        }
        crate::nearby::trashed(&paths);
        let (ids, failed) = trash::put(&library, paths, &current)?;
        Ok(json!({ "ids": ids, "failed": failed }))
    })
}

/// Where the words of `query` were said, with the projects named as the shell knows them.
fn said(library: &Library, query: &str, collection: Option<&str>) -> Result<Value> {
    let mut said = serde_json::to_value(library.search(query, collection))?;
    let rename = |path: &mut Value| {
        if let Some(name) = path.as_str().map(shown) {
            *path = json!(name);
        }
    };
    said["hits"].as_array_mut().into_iter().flatten().for_each(|hit| rename(&mut hit["path"]));
    said["untranscribed"].as_array_mut().into_iter().flatten().for_each(rename);
    Ok(said)
}

/// How many bytes the projects with their copied videos, the Trash, the models and the cache take.
fn usage(cache: &Path) -> Result<Value> {
    let data = store::data_dir();
    let models = storage::size(&nuzky_analysis::models_dir());
    let trash = trash::bytes(&data)?;
    Ok(json!({
        "projects": storage::size(&data).saturating_sub(models + trash),
        "trash": trash,
        "models": models,
        "cache": storage::size(cache),
    }))
}

/// Deletes the copied videos in `folders` of `media` that were needed only once, such as those the style was learned
/// from, unless a project uses one meanwhile.
fn free_media(args: &Args, app: &App) -> Result<Value> {
    let folders: Vec<String> = args.read("folders")?;
    let open = app.open.as_ref().map(|open| open.host.clone());
    job(move || {
        save(open.as_deref())?;
        trash::free(&store::data_dir(), folders.iter().map(|f| trash::in_media(f)).collect()).map(|_| Value::Null)
    })
}

/// The copied videos and voiceovers there were when the app started. What came since may belong to a clip that is not
/// placed or saved yet, so `tidy` never looks at it.
static MEDIA_AT_START: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Deletes the projects whose time in the Trash is over, and once a day the copied videos and voiceovers no project
/// names, such as those of clips that were replaced or of a project that was never made, and what was prepared from them.
fn tidy(cache: &Path) -> Result<()> {
    crate::assistant::forget_exports(cache);
    let data = store::data_dir();
    let mut freed = trash::expire(&data)?;
    let done = cache.join("tidied");
    let recent = std::fs::metadata(&done)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < Duration::from_secs(24 * 60 * 60)));
    if !recent {
        freed += trash::free(&data, std::mem::take(&mut *MEDIA_AT_START.lock().unwrap()))?;
        let projects = || Ok([nuzky_core::library::known_projects()?, trash::projects(&data)].concat());
        match storage::sweep(cache, projects) {
            Ok(bytes) => freed += bytes,
            Err(error) => log::warn!("prepared media no project uses stays: {error:#}"),
        }
        freed += storage::trim_copies(cache, || {
            match crate::with_open(|open, cache| {
                open.project().ok().map(|project| storage::kept(cache, &project.assets))
            }) {
                Some(open) => open,
                None => Some(Vec::new()),
            }
        });
        std::fs::write(&done, "")?;
    }
    if freed > 0 {
        log::info!(
            "freed {freed} bytes of copied videos, voiceovers, deleted projects and what was prepared from them"
        );
    }
    Ok(())
}

/// The phone's memory and the models downloaded, which a report and Help improve Nuzky tell.
pub fn computer() -> Computer {
    let models = nuzky_mcp::transcript::MODELS
        .iter()
        .filter(|(id, ..)| nuzky_mcp::transcript::model_path(id).is_file())
        .map(|(id, ..)| (*id).to_owned())
        .collect();
    Computer {
        memory_gb: memory_gb(),
        speech_models: models,
        face_models: nuzky_vision::models::missing(nuzky_vision::models::FRAMES, &nuzky_analysis::models_dir())
            .is_empty(),
    }
}

/// Everything that can help find a problem, as the desktop's report has it.
pub fn report(host: Option<&Host>, cache: &Path) -> diagnostics::Report {
    let project = host
        .and_then(|host| host.session.state().ok())
        .map(|state| {
            let jobs = jobs::JOBS.kinds().iter().filter(|kind| *kind != "library").count();
            diagnostics::project_lines(&state.project, state.open_run.is_some(), jobs, diagnostics::describe)
        })
        .unwrap_or_else(|| vec!["No project is open.".into()]);
    diagnostics::report(&diagnostics::about(VERSION, &computer()), &project, cache)
}

fn memory_gb() -> Option<u64> {
    crate::platform::memory().map(|bytes| bytes.div_ceil(1 << 30))
}

/// The tour's AI edit of the open sample project: Nuzky's own, with no agent, network or model. Stopping the run ends
/// it with what it did so far.
fn sample_run(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let host = open.host.clone();
    let (run, samples) = nuzky_core::sample::begin(&host)?;
    jobs::spawn("sample", move |_, _| {
        Ok(json!(nuzky_core::sample::run(&host, &run, &samples, nuzky_core::sample::BREATH)?))
    })
}

/// The file that is there while the person is in Nuzky: one left behind says that Nuzky crashed or did not start.
struct Marker {
    path: Option<PathBuf>,
    started: bool,
    left: bool,
}

static MARKER: Mutex<Marker> = Mutex::new(Marker { path: None, started: false, left: false });
static TOLD: AtomicBool = AtomicBool::new(false);

impl Marker {
    fn note(&self) {
        let Some(path) = &self.path else { return };
        let noted = if self.left { std::fs::remove_file(path) } else { std::fs::write(path, "") };
        if let Err(error) = noted {
            log::warn!("noting that Nuzky runs: {error}");
        }
    }
}

/// The first thing Nuzky does, so a crash on the way or a start that fails leaves the marker for the next one.
pub fn starting(cache: &Path) {
    let mut marker = MARKER.lock().unwrap();
    if marker.path.is_some() {
        return;
    }
    let path = cache.join("running");
    if path.exists() {
        diagnostics::ended_unexpectedly();
    }
    marker.path = Some(path);
    if !marker.left {
        marker.note();
    }
}

pub fn started() {
    let mut marker = MARKER.lock().unwrap();
    marker.started = true;
    marker.note();
}

/// Notes that the person is in Nuzky, or left it. Phones end apps in the background without telling them, so once
/// Nuzky started only one that ended in front counts as a crash.
pub fn in_front(on: bool) {
    let mut marker = MARKER.lock().unwrap();
    if marker.left != on {
        return;
    }
    marker.left = !on;
    if marker.started {
        marker.note();
    }
}

/// Runs once as the app starts, before anything reads settings or adds media.
pub fn start(library: &Library, cache: &Path) {
    crate::work::forget_frames(cache);
    *MEDIA_AT_START.lock().unwrap() = trash::owned(&store::data_dir());
    if let Err(error) = follow_data_dir(library) {
        log::warn!("moving the collections: {error:#}");
    }
}

/// Points the collections at the projects where iOS keeps Nuzky's folder now, as `work::relocate` does the projects.
fn follow_data_dir(library: &Library) -> Result<()> {
    let data = store::data_dir();
    let marker = data_marker(&data);
    let here = PathBuf::from(key(&data));
    library.relocate(|path| {
        let (_, rest) = path.split_once(&marker)?;
        let now = here.join(rest).to_string_lossy().into_owned();
        (now != path && !Path::new(path).exists()).then_some(now)
    })
}

/// The end of the data folder's path, which stays when iOS moves the app's folder: `/Documents/nuzky/`.
pub fn data_marker(data: &Path) -> String {
    let name = |path: Option<&Path>| {
        path.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    };
    format!("/{}/{}/", name(data.parent()), name(Some(data)))
}

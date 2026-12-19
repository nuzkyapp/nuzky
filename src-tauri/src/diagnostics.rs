//! What a person can send when Nuzky misbehaves: a log of what went wrong and what they did in the `logs` folder of
//! Nuzky's data folder, and a report that adds the version, system, graphics, the project's shape and the format of
//! its files. Nothing is sent anywhere; the person attaches the report to an issue they submit themselves.
//!
//! The log keeps no one's work or identity. Text between double quotes, curly quotes or backticks, where captions,
//! project names and other typed text appear in error and panic messages, is left out, a path keeps only its file's
//! extension, the names of the projects opened since starting or drawn on Home and of their files go, and tokens and
//! keys are hidden. Debug and trace records, where libraries dump whole HTTP requests, stay in the terminal.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use log::{Level, Log, Metadata, Record};
use nuzky_engine::model::{Asset, Clip, ClipContent, Project, TrackKind};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::{AppState, CmdResult, jobs, store, updates};

const LOG: &str = "nuzky.log";
const OLDER_LOG: &str = "nuzky.1.log";
/// Where the logs of a Nuzky that kept files' names go, once; no report reads them.
const NAMED_LOGS: [(&str, &str); 2] = [(LOG, "with-names.log"), (OLDER_LOG, "with-names.1.log")];
/// Made once the logs of a Nuzky that kept names are set aside.
const NAMES_LEFT_OUT: &str = "names-left-out";
/// Each of the two files grows to this size; then the older one is replaced.
const MAX_BYTES: u64 = 1 << 20;
/// How much of the log a report includes.
const TAIL_LINES: usize = 300;
const REPORT_ACTIONS: usize = 100;
/// A project's files a report describes; past this many, more do not tell more.
const MAX_FILES: usize = 30;
/// What of a report goes into the issue form's address, which GitHub limits in length.
const SUMMARY_FILES: usize = 5;
const SUMMARY_ACTIONS: usize = 15;
const SUMMARY_ERRORS: usize = 3;
const REPORT: &str = "nuzky-report-";
const REPORTS_KEPT: usize = 5;
const RUNNING: &str = "running-";
/// A marker while it is being locked, before it is published under `RUNNING`.
const STARTING: &str = "starting-";

pub fn logs_dir() -> PathBuf {
    store::data_dir().join("logs")
}

/// Logs to the terminal as before and, from the same records, to the log file; records panics; and notes whether
/// the previous Nuzky crashed.
pub fn init() {
    let stderr = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn"),
    )
    .build();
    let dir = logs_dir();
    let file = LogFile::open(&dir).inspect_err(|error| eprintln!("Nuzky cannot write its log: {error}")).ok();
    set_aside_named_logs(&dir);
    if let Err(error) = watch_for_crashes(&dir) {
        eprintln!("Nuzky cannot tell whether it crashed: {error}");
    }
    log::set_max_level(stderr.filter());
    if log::set_boxed_logger(Box::new(Logger { stderr, file })).is_ok() {
        record_panics();
    }
}

struct Logger {
    stderr: env_logger::Logger,
    file: Option<LogFile>,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.stderr.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if !self.stderr.matches(record) {
            return;
        }
        self.stderr.log(record);
        if record.level() > Level::Info {
            return;
        }
        let text = record.args().to_string();
        if let Some(file) = &self.file {
            file.append(&log_line(record.level(), record.target(), &text));
        }
        crate::telemetry::log(record.level(), record.target(), &text);
    }

    fn flush(&self) {}
}

/// A record as the log file keeps it, cleaned of what it keeps of no one.
fn log_line(level: Level, target: &str, text: &str) -> String {
    let now = jiff::Timestamp::now();
    format!("{now:.0} {level} {target}: {}\n", crate::telemetry::clean(text))
}

/// Opened for each record, so a Nuzky in another window that moved the full log aside never leaves this one writing
/// into the old file.
struct LogFile {
    dir: PathBuf,
}

impl LogFile {
    fn open(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self { dir: dir.into() })
    }

    fn append(&self, record: &str) {
        let path = self.dir.join(LOG);
        if std::fs::metadata(&path).is_ok_and(|log| log.len() + record.len() as u64 > MAX_BYTES) {
            std::fs::rename(&path, self.dir.join(OLDER_LOG)).ok();
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            file.write_all(record.as_bytes()).ok();
        }
    }
}

/// Logs an older Nuzky wrote name files, as a path kept its file's name then, and a report would send those names.
fn set_aside_named_logs(dir: &Path) {
    if dir.join(NAMES_LEFT_OUT).exists() {
        return;
    }
    let moved = NAMED_LOGS.iter().all(|(log, aside)| match std::fs::rename(dir.join(log), dir.join(aside)) {
        Ok(()) => true,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    });
    if moved {
        File::create(dir.join(NAMES_LEFT_OUT)).ok();
    }
}

/// Panics caught by a job or the preview are logged here too, with where they happened.
fn record_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let place = info.location().map(|at| format!(" at {}:{}", at.file(), at.line())).unwrap_or_default();
        let message = info.payload_as_str().unwrap_or("no message");
        log::error!(target: "panic", "Thread {} panicked{place}: {message}", thread.name().unwrap_or("unnamed"));
        let at = info.location().map(|at| format!("{}:{}", source_file(at.file()), at.line())).unwrap_or_default();
        crate::telemetry::panic(thread.name().unwrap_or("unnamed"), &at, message);
        previous(info);
    }));
}

/// The crate and file of Nuzky's source or a dependency's, without the folders of the computer that built it.
fn source_file(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    parts[parts.len().saturating_sub(3)..].join("/")
}

static CRASHED: AtomicBool = AtomicBool::new(false);
/// Where the Nuzky before this one crashed, when it could note it (crash.rs).
static LAST_CRASH: Mutex<Option<crate::crash::Crash>> = Mutex::new(None);

/// Whether a Nuzky that ran before this one ended without quitting: it crashed, hung and was killed, or the
/// computer lost power.
pub fn crashed_before() -> bool {
    CRASHED.load(Ordering::Relaxed)
}

/// What the report says of how the Nuzky before this one ended.
fn how_it_ended() -> String {
    match &*LAST_CRASH.lock().unwrap_or_else(PoisonError::into_inner) {
        Some(crash) => crash.sentence(),
        None => "No crash was noted: something outside Nuzky ended it, such as Task Manager or a shutdown, the \
                 computer stopped, or the crash ended it before Nuzky could note it."
            .into(),
    }
}

/// The Nuzky before this one restarted to update; on Windows its installer ended it without quitting.
pub fn ended_for_update() {
    CRASHED.store(false, Ordering::Relaxed);
    *LAST_CRASH.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The file this app holds locked while it runs and removes when it quits.
static MARKER: OnceLock<(PathBuf, File)> = OnceLock::new();

/// Every running Nuzky holds a lock on a file of its own in `dir`. A file nobody holds was left by one that never
/// quit; files another open Nuzky window holds stay. A file shows under `RUNNING` only once it is locked, so a Nuzky
/// starting at the same moment never takes it for a crash. A crash writes where it happened into the file.
fn watch_for_crashes(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut newest: Option<(std::time::SystemTime, crate::crash::Crash)> = None;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(RUNNING) && !name.starts_with(STARTING) {
            continue;
        }
        let Ok(mut file) = File::open(entry.path()) else { continue };
        if file.try_lock().is_err() {
            continue;
        }
        if name.starts_with(RUNNING) {
            CRASHED.store(true, Ordering::Relaxed);
            let mut text = String::new();
            std::io::Read::take(&mut file, 64 * 1024).read_to_string(&mut text).ok();
            let at = file.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            if let Some(crash) =
                crate::crash::Crash::read(&text).filter(|_| newest.as_ref().is_none_or(|(t, _)| at > *t))
            {
                newest = Some((at, crash));
            }
        }
        drop(file);
        std::fs::remove_file(entry.path()).ok();
    }
    *LAST_CRASH.lock().unwrap_or_else(PoisonError::into_inner) = newest.map(|(_, crash)| crash);
    let starting = dir.join(format!("{STARTING}{}", std::process::id()));
    let file = File::create(&starting)?;
    file.lock()?;
    let path = dir.join(format!("{RUNNING}{}", std::process::id()));
    std::fs::rename(&starting, &path)?;
    #[cfg(unix)]
    quit_on_signals(&path);
    crate::crash::install(&file);
    MARKER.set((path, file)).ok();
    Ok(())
}

/// Quitting normally is not a crash.
pub fn quit() {
    if let Some((path, _)) = MARKER.get() {
        std::fs::remove_file(path).ok();
    }
}

/// Logging out, Ctrl+C in a terminal and `kill` end the app without a crash, so they remove its file too.
#[cfg(unix)]
fn quit_on_signals(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    static PATH: OnceLock<std::ffi::CString> = OnceLock::new();
    extern "C" fn on_signal(signal: libc::c_int) {
        // Only calls a signal handler may make: the signal then ends the app as it did before.
        unsafe {
            if let Some(path) = PATH.get() {
                libc::unlink(path.as_ptr());
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return };
    if PATH.set(path).is_ok() {
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            unsafe { libc::signal(signal, on_signal as *const () as libc::sighandler_t) };
        }
    }
}

/// A WebView2 process that ends leaves the window empty or unresponsive while Nuzky runs on, so the log says which
/// one ended and why; a person who then ends Nuzky from Task Manager leaves no crash record of its own.
#[cfg(windows)]
pub fn watch_webview(app: &AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_REASON, ICoreWebView2ProcessFailedEventArgs2,
    };
    use windows_core::Interface;
    let Some(window) = app.get_webview_window("main") else { return };
    let watched = window.with_webview(|webview| {
        let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let (mut kind, mut reason, mut code) =
                (COREWEBVIEW2_PROCESS_FAILED_KIND::default(), COREWEBVIEW2_PROCESS_FAILED_REASON(-1), 0);
            // SAFETY: WebView2 passes the event's arguments for the length of the call.
            unsafe {
                args.ProcessFailedKind(&mut kind)?;
                if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                    more.Reason(&mut reason).ok();
                    more.ExitCode(&mut code).ok();
                }
            }
            let process = match kind.0 {
                0 => "browser process",
                1 | 2 => "page's process",
                3 => "frame's process",
                4 => "utility process",
                5 => "sandbox helper",
                6 => "GPU process",
                _ => "process",
            };
            let why = match (kind.0, reason.0) {
                (2, _) | (_, 1) => "stopped responding",
                (_, 2) => "was ended by another program",
                (_, 3) => "crashed",
                (_, 4) => "failed to start",
                (_, 5) => "ran out of memory",
                (_, 6) => "lost its profile folder",
                _ => "ended",
            };
            log::error!(target: "webview", "WebView2's {process} {why} (exit code {code:#x})");
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: the handler stays registered for the life of the webview, which owns it from here.
        let added = unsafe {
            webview.controller().CoreWebView2().and_then(|core| core.add_ProcessFailed(&handler, &mut token))
        };
        if let Err(error) = added {
            log::warn!("Not watching WebView2's processes: {error}");
        }
    });
    if let Err(error) = watched {
        log::warn!("Not watching WebView2's processes: {error}");
    }
}

static GRAPHICS: Mutex<Option<String>> = Mutex::new(None);

/// The GPU and graphics backend the preview draws with.
pub fn set_graphics(adapter: &str) {
    *GRAPHICS.lock().unwrap_or_else(PoisonError::into_inner) = Some(adapter.to_owned());
}

pub(crate) fn graphics_known() -> bool {
    GRAPHICS.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// This Nuzky's version with the commit it was built from.
fn version(app: &AppHandle) -> String {
    format!("{} ({})", app.package_info().version, env!("NUZKY_COMMIT"))
}

/// The computer and this Nuzky, a fact a line.
fn about(version: &str) -> Vec<String> {
    let graphics = GRAPHICS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let mut lines = vec![
        format!("Nuzky {version}"),
        format!("System: {}", updates::system()),
        format!("Graphics: {}", graphics.as_deref().unwrap_or("the preview has not started")),
    ];
    if let Some(gb) = memory_gb() {
        lines.push(format!("Memory: {gb} GB"));
    }
    let speech: Vec<_> = jobs::speech_models().into_iter().filter(|m| m.downloaded).map(|m| m.id).collect();
    lines.push(format!("Speech models: {}", if speech.is_empty() { "none".into() } else { speech.join(", ") }));
    let vision = nuzky_vision::models::missing(nuzky_vision::models::ALL, &nuzky_analysis::models_dir()).is_empty();
    lines.push(format!("Face and subject models: {}", if vision { "installed" } else { "not installed" }));
    if crashed_before() {
        lines.push("The Nuzky before this one closed unexpectedly.".into());
        lines.push(how_it_ended());
    }
    lines
}

/// What `about` says of the computer, for Help improve Nuzky.
pub(crate) fn facts() -> serde_json::Value {
    let graphics = GRAPHICS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let speech: Vec<_> = jobs::speech_models().into_iter().filter(|m| m.downloaded).map(|m| m.id).collect();
    let faces = nuzky_vision::models::missing(nuzky_vision::models::ALL, &nuzky_analysis::models_dir()).is_empty();
    serde_json::json!({
        "graphics": graphics,
        "memoryGb": memory_gb(),
        "speechModels": speech,
        "faceModels": faces,
        "crashedBefore": crashed_before(),
        "crash": LAST_CRASH.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(crate::crash::Crash::facts),
    })
}

#[cfg(unix)]
fn memory_gb() -> Option<u64> {
    let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
    (pages > 0 && size > 0).then(|| (pages as u64 * size as u64).div_ceil(1 << 30))
}

#[cfg(windows)]
fn memory_gb() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: an all-zero MEMORYSTATUSEX is valid, and GlobalMemoryStatusEx fills it once its length is set.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then(|| status.ullTotalPhys.div_ceil(1 << 30))
}

/// The open project's shape, then a line for each of its files: what they are, never what they are called.
fn project_lines(project: &Project, ai_editing: bool, jobs: usize, describe: impl Fn(&Asset) -> String) -> Vec<String> {
    let canvas = &project.canvas;
    let tracks = |kind| project.tracks.iter().filter(|t| t.kind == kind).count();
    let clips: usize = project.tracks.iter().map(|t| t.clips.len()).sum();
    let captions = if project.tracks.iter().any(|t| t.is_captions()) { " with captions" } else { "" };
    let mut line = format!(
        "Project: {}×{} {} fps · {:.1} s · {} video, {} audio, {} text tracks{captions} · {clips} clips · {} files",
        canvas.width,
        canvas.height,
        canvas.fps,
        project.duration_us() as f64 / 1e6,
        tracks(TrackKind::Video),
        tracks(TrackKind::Audio),
        tracks(TrackKind::Text),
        project.assets.len(),
    );
    if ai_editing {
        line.push_str(" · an AI edit is running");
    }
    if jobs > 0 {
        line.push_str(&format!(" · {jobs} jobs running"));
    }
    let uses = |id: &str| {
        let media = |c: &&Clip| match &c.content {
            ClipContent::Media { asset_id, .. } => asset_id == id,
            ClipContent::Graphic { scene, .. } => nuzky_engine::graphics::scene::images(scene).contains(id),
            _ => false,
        };
        project.tracks.iter().flat_map(|t| &t.clips).filter(media).count()
    };
    let files = project.assets.iter().take(MAX_FILES).enumerate().map(|(i, asset)| {
        let kind = format!("{:?}", asset.kind).to_lowercase();
        format!("File {} ({kind}, {} clips): {}", i + 1, uses(&asset.id), describe(asset))
    });
    std::iter::once(line).chain(files).collect()
}

fn log_lines(dir: &Path) -> Vec<String> {
    // Logs an older Nuzky wrote name files; until they are set aside, a report holds no log.
    if !dir.join(NAMES_LEFT_OUT).exists() {
        return Vec::new();
    }
    [OLDER_LOG, LOG]
        .iter()
        .filter_map(|name| std::fs::read(dir.join(name)).ok())
        .flat_map(|bytes| String::from_utf8_lossy(&bytes).lines().map(String::from).collect::<Vec<_>>())
        .collect()
}

fn newest<T>(items: &[T], n: usize) -> &[T] {
    &items[items.len().saturating_sub(n)..]
}

struct Report {
    /// The file the person attaches to the issue.
    full: String,
    /// What fits into the issue form's address, a line each.
    summary: Vec<String>,
}

/// Everything that can help reproduce a bug: this Nuzky and the computer, the project and its files, what the person
/// and the AI did, and the end of the log. The log, and with it the actions, was cleaned when written.
fn report(about: &[String], project: &[String], dir: &Path) -> Report {
    let log = log_lines(dir);
    let actions: Vec<String> = log
        .iter()
        .filter_map(|line| line.split_once(" INFO action: ").map(|(at, what)| format!("{at} {what}")))
        .collect();
    let errors: Vec<&String> = log.iter().filter(|line| line.contains(" ERROR ")).collect();
    let warnings = log.iter().filter(|line| line.contains(" WARN ")).count();
    let listed = |title: &str, lines: &[String], empty: &str| {
        if lines.is_empty() { format!("{empty}\n") } else { format!("{title}:\n  {}\n", lines.join("\n  ")) }
    };

    let mut full = format!("{}\n{}\n\n", about.join("\n"), project.join("\n"));
    let recent = newest(&actions, REPORT_ACTIONS);
    full += &listed(&format!("Last {} actions", recent.len()), recent, "No actions recorded yet.");
    let tail = newest(&log, TAIL_LINES);
    full += &format!("\n{}", listed(&format!("Last {} lines of the log", tail.len()), tail, "The log is empty."));

    let mut summary: Vec<String> = about.to_vec();
    summary.extend(project.iter().take(SUMMARY_FILES + 1).cloned());
    if project.len() > SUMMARY_FILES + 1 {
        summary.push(format!("…and {} more files", project.len() - SUMMARY_FILES - 1));
    }
    summary.push("Last actions:".into());
    summary.extend(newest(&actions, SUMMARY_ACTIONS).iter().map(|a| format!("  {a}")));
    // The summary fills the public issue form by itself, so it names where the newest errors came from, never what
    // they said, which can name a file; the report the person reads before attaching it has them whole.
    let mut sources: Vec<&str> = Vec::new();
    for error in newest(&errors, SUMMARY_ERRORS) {
        let source = error.split_once(" ERROR ").and_then(|(_, rest)| rest.split_once(": ")).map(|(target, _)| target);
        if let Some(source) = source.filter(|s| !sources.contains(s)) {
            sources.push(source);
        }
    }
    let mut log = format!("Log: {} errors, {warnings} warnings", errors.len());
    if !sources.is_empty() {
        log += &format!("; the newest errors from {}", sources.join(", "));
    }
    summary.push(log);
    Report { full, summary }
}

/// A file's line in a report never names it, not even in the error FFmpeg gives when it cannot be read.
fn describe(asset: &Asset) -> String {
    let path = Path::new(&asset.path);
    nuzky_engine::media::describe(path).unwrap_or_else(|error| {
        let mut error = scrub(&format!("{error:#}"));
        let file = path.file_name().map(|name| name.to_string_lossy().into_owned());
        for name in file.iter().chain([&asset.name]).filter(|name| !name.is_empty()) {
            error = error.replace(name.as_str(), "the file");
        }
        format!("cannot read it: {error}")
    })
}

/// Builds the report off the async runtime: describing the files opens each of them.
async fn build(app: &AppHandle) -> CmdResult<Report> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let session = state.session.lock().unwrap_or_else(PoisonError::into_inner).host.session.state().ok();
        let jobs = state.jobs.lock().unwrap_or_else(PoisonError::into_inner).len();
        let project = session
            .map(|s| project_lines(&s.project, s.open_run.is_some(), jobs, describe))
            .unwrap_or_else(|| vec!["No project is open.".into()]);
        report(&about(&version(&app)), &project, &logs_dir())
    })
    .await
    .map_err(crate::err)
}

/// What Copy diagnostics puts on the clipboard and the report dialog shows: the whole report.
#[tauri::command]
pub async fn diagnostics(app: AppHandle) -> CmdResult<String> {
    Ok(build(&app).await?.full)
}

/// The open project's shape and its files' formats, as a report has them. It opens each file.
pub(crate) fn file_lines(app: &AppHandle) -> Vec<String> {
    let state = app.state::<AppState>();
    let session = state.session.lock().unwrap_or_else(PoisonError::into_inner).host.session.state().ok();
    session.map(|s| project_lines(&s.project, s.open_run.is_some(), 0, describe)).unwrap_or_default()
}

static LAST_REPORT: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedReport {
    name: String,
    /// Why the browser did not open; the report is saved all the same.
    open_error: Option<String>,
}

/// Saves the report in the logs folder, keeping the newest few, and opens the bug report form with the description
/// and a summary filled in. Nothing is sent: the person attaches the file and submits the form.
#[tauri::command]
pub async fn report_bug(app: AppHandle, description: String) -> CmdResult<SavedReport> {
    let report = build(&app).await?;
    let text = match description.trim() {
        "" => report.full,
        said => format!("What happened:\n{said}\n\n{}", report.full),
    };
    let path = save_report(&logs_dir(), &text).map_err(crate::err)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    *LAST_REPORT.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
    let open_error = updates::open(&app, &updates::bug_url(&version(&app), &description, &report.summary)).err();
    Ok(SavedReport { name, open_error })
}

/// Shows the saved report in the file manager, to drag into the issue.
#[tauri::command]
pub fn show_bug_report(app: AppHandle) -> CmdResult<()> {
    let path = LAST_REPORT.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or("No report was saved yet")?;
    if cfg!(debug_assertions) && std::env::var_os("NUZKY_OPENED_URLS").is_some() {
        return updates::open(&app, &format!("reveal {}", path.display()));
    }
    app.opener().reveal_item_in_dir(&path).map_err(crate::err)
}

/// Saves the report under a name of its own, then removes all but the newest few, so a failed save loses none.
fn save_report(dir: &Path, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    // A second report in the same second sorts after the first, so the oldest are the first by name.
    let stamp = jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M%S").to_string();
    let mut saved = None;
    for n in 1.. {
        let name = if n == 1 { format!("{REPORT}{stamp}.txt") } else { format!("{REPORT}{stamp}_{n:02}.txt") };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(text.as_bytes()) {
                    std::fs::remove_file(&path).ok();
                    return Err(error);
                }
                saved = Some(path);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let mut reports: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(REPORT)))
        .collect();
    reports.sort();
    for path in &reports[..reports.len().saturating_sub(REPORTS_KEPT)] {
        std::fs::remove_file(path).ok();
    }
    Ok(saved.expect("names never run out"))
}

#[tauri::command]
pub fn open_logs(app: AppHandle) -> CmdResult<()> {
    let dir = logs_dir();
    std::fs::create_dir_all(&dir).map_err(crate::err)?;
    updates::open(&app, &dir.to_string_lossy())
}

/// An error in the interface, which only the log hears about.
#[tauri::command]
pub fn log_ui_error(message: String) {
    let message: String = message.chars().take(4000).collect();
    log::error!(target: "ui", "{message}");
}

/// The log line, and what Nuzky sends by itself, without typed text, folders, files' names or secrets: a path keeps
/// only its file's extension.
pub fn scrub(text: &str) -> String {
    hide_secrets(&shorten_paths(&hide_quoted(text)))
}

/// Paths, which name the person's folders and files, out of text the person wrote or an agent answered; a path keeps
/// only its extension.
pub(crate) fn hide_folders(text: &str) -> String {
    hide_secrets(&shorten_paths(text))
}

/// Text between double quotes, curly quotes or backticks on one line: captions, words and project names in error and
/// panic messages.
fn hide_quoted(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let quote = match c {
            '"' | '`' => Some(c),
            '“' => Some('”'),
            _ => None,
        };
        if let Some(end) = quote.and_then(|quote| closing(&chars, i + 1, quote)) {
            out.push(c);
            if end > i + 1 {
                out.push('…');
            }
            out.push(chars[end]);
            i = end + 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Where `quote` closes the quote opened before `from` on the same line, past escaped quotes.
fn closing(chars: &[char], from: usize, quote: char) -> Option<usize> {
    let mut i = from;
    while i < chars.len() && chars[i] != '\n' {
        match chars[i] {
            '\\' => i += 2,
            c if c == quote => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Paths lose their folders, which name the person and where their files are, and their file's name up to its
/// extension. A folder may hold spaces, commas and apostrophes, so a path is taken to run to the end of its line, or to
/// the line's last `'` when one opened it; that can drop words after it, never a folder.
fn shorten_paths(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if !path_starts(&chars, i) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let line_end = (i..chars.len()).find(|&j| chars[j] == '\n' || chars[j] == '\r').unwrap_or(chars.len());
        let quoted = i > 0 && chars[i - 1] == '\'';
        let end = (i..line_end).rev().find(|&j| quoted && chars[j] == '\'').unwrap_or(line_end);
        let path = &chars[i..end];
        let trimmed = path.iter().rposition(|c| !is_separator(*c)).map_or(0, |last| last + 1);
        let name = path[..trimmed].iter().rposition(|c| is_separator(*c)).map_or(0, |sep| sep + 1);
        out.push('…');
        out.extend(&path[name + extension(&path[name..]).unwrap_or(path.len() - name)..]);
        i = end;
    }
    out
}

/// Where a file name's extension starts: its last dot before a letter or digit, so a dot inside the name, as in
/// `Klient.v2 svatba.mp4` or `Svatba 12.6 Novákovi`, never is. It stays only when Nuzky opens or writes such files and
/// it ends the name; otherwise the whole name goes.
fn extension(name: &[char]) -> Option<usize> {
    let dot =
        (1..name.len()).rev().find(|&i| name[i] == '.' && name.get(i + 1).is_some_and(|c| c.is_alphanumeric()))?;
    let len = name[dot + 1..].iter().take_while(|c| c.is_alphanumeric()).count();
    let ext = name[dot + 1..dot + 1 + len].iter().collect::<String>().to_ascii_lowercase();
    let ends = name.get(dot + 1 + len).is_none_or(|c| c.is_whitespace() || ":,;.)]}'\"`".contains(*c));
    let known =
        ["nuzky", "json", "srt", "txt", "rs", "dylib", "dll", "so"].iter().chain(crate::remote::MEDIA_EXTENSIONS);
    (ends && known.into_iter().any(|e| *e == ext)).then_some(dot)
}

/// The extension `name` keeps where a path would keep it, with its dot; empty when it keeps none.
pub(crate) fn kept_extension(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    extension(&chars).map(|dot| chars[dot..].iter().collect()).unwrap_or_default()
}

fn is_separator(c: char) -> bool {
    c == '/' || c == '\\'
}

fn path_starts(chars: &[char], i: usize) -> bool {
    let after_gap = i == 0 || chars[i - 1].is_whitespace() || "\"'`([{<=,".contains(chars[i - 1]);
    let next = |n: usize| chars.get(i + n).copied();
    let rooted = is_separator(chars[i]) && next(1).is_some_and(|c| !c.is_whitespace());
    let home = chars[i] == '~' && next(1).is_some_and(is_separator);
    let drive = chars[i].is_ascii_alphabetic() && next(1) == Some(':') && next(2).is_some_and(is_separator);
    let file_url = chars[i..].starts_with(&['f', 'i', 'l', 'e', ':', '/', '/']);
    after_gap && (rooted || home || drive || file_url)
}

/// Tokens and keys in `name=value`, after `Bearer` and in an `Authorization` header, and long hexadecimal strings,
/// which is what the preview, IPC and test bridge secrets are.
fn hide_secrets(text: &str) -> String {
    const HIDDEN: &str = "[hidden]";
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let value_ends = |from: usize| {
            (from..chars.len())
                .find(|&j| chars[j].is_whitespace() || "&\"',:;)]}".contains(chars[j]))
                .unwrap_or(chars.len())
        };
        if chars[i] == '=' {
            let name: String = out.chars().rev().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            let name = name.chars().rev().collect::<String>().to_ascii_lowercase();
            if ["token", "secret", "key", "password", "auth"].iter().any(|secret| name.ends_with(secret)) {
                out.push('=');
                out.push_str(HIDDEN);
                i = value_ends(i + 1);
                continue;
            }
        }
        if out.ends_with("Authorization:") {
            out.push(' ');
            out.push_str(HIDDEN);
            i = (i..chars.len()).find(|&j| chars[j] == '\n').unwrap_or(chars.len());
            continue;
        }
        if chars[i..].starts_with(&['B', 'e', 'a', 'r', 'e', 'r', ' ']) {
            out.push_str("Bearer ");
            out.push_str(HIDDEN);
            i = value_ends(i + 7);
            continue;
        }
        let word_starts = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        let hex = chars[i..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
        if word_starts && hex >= 32 && chars.get(i + hex).is_none_or(|c| !c.is_ascii_alphanumeric()) {
            out.push_str(HIDDEN);
            i += hex;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use nuzky_engine::edit::EditCmd;
    use nuzky_engine::model::AssetKind;

    use super::*;

    #[test]
    fn scrub_keeps_only_a_files_extension_and_drops_folders_text_and_secrets() {
        for (line, clean) in [
            ("Cannot read /home/jana/Videos/Trip 2024/clip 1.mov: No such file", "Cannot read ….mov: No such file"),
            ("ffmpeg: '/Users/jana/Movies/IMG_0042.MOV': Invalid data", "ffmpeg: '….MOV': Invalid data"),
            (r"Cannot open C:\Users\Jana\Videos\My.Trip.mp4, skipping", "Cannot open ….mp4, skipping"),
            ("Cannot read /Users/jana/Klient.v2-svatba-Novák.mp4: Invalid data", "Cannot read ….mp4: Invalid data"),
            ("Cannot read /Users/jana/Klient.v2 svatba.mp4: Invalid data", "Cannot read ….mp4: Invalid data"),
            ("Moved /Users/jana/Logo.png-klient-Novák.png: denied", "Moved ….png: denied"),
            ("Cannot read /Users/jana/Logo.png svatba.png: denied", "Cannot read ….png: denied"),
            ("Cannot write /Users/jana/Promo.mp4 Klient Novák.chapters.txt: denied", "Cannot write ….txt: denied"),
            ("No access to /Users/jana/Videa/Svatba 12.6 Novákovi", "No access to …"),
            ("No access to /Users/jana/Jana.Nova: denied", "No access to …"),
            ("Saved ~/Projects/wedding.nuzky", "Saved ….nuzky"),
            ("No access to /Users/jana/Movies", "No access to …"),
            ("open file:///home/jana/a.mov", "open ….mov"),
            ("Caption \"Ahoj, tady Jana\" is too long", "Caption \"…\" is too long"),
            (
                "byte index 2 is not a char boundary; it is inside '€' (bytes 1..4) of `#€ secret plan`",
                "byte index 2 is not a char boundary; it is inside '€' (bytes 1..4) of `…`",
            ),
            ("left: \"say \\\"hi\\\" now\"", "left: \"…\""),
            (
                "Requesting https://freesound.org/apiv2/search/?query=rain&token=abcDEF123: 401",
                "Requesting https://freesound.org/apiv2/search/?query=rain&token=[hidden]: 401",
            ),
            ("Bearer sk-abc.def refused", "Bearer [hidden] refused"),
            ("Authorization: Token abc DEF\nnext", "Authorization: [hidden]\nnext"),
            ("Cannot open /Users/jana/Jana's private/clip.mov", "Cannot open ….mov"),
            ("Cannot read /home/jana/Family, Jana/clip.mov: denied", "Cannot read ….mov: denied"),
            ("ffmpeg: '/Users/jana/Jana's Videos/a.mov': Invalid data", "ffmpeg: '….mov': Invalid data"),
            ("No poster for “Klient Novák, svatba”: no GPU", "No poster for “…”: no GPU"),
            (
                "ws://127.0.0.1:4321/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef refused",
                "ws://127.0.0.1:4321/[hidden] refused",
            ),
            (
                "Preview renderer on Apple M2 Pro (Metal), 9/16 canvas, video/mp4",
                "Preview renderer on Apple M2 Pro (Metal), 9/16 canvas, video/mp4",
            ),
            ("https://huggingface.co/ggml-org/whisper-vad", "https://huggingface.co/ggml-org/whisper-vad"),
        ] {
            assert_eq!(scrub(line), clean, "{line}");
        }
    }

    /// The log a panic leaves: one line with where it happened, no token and no folder of the user's.
    #[test]
    fn a_panic_is_logged_without_tokens_or_folders() {
        let dir = std::env::temp_dir().join(format!("nuzky-panic-log-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let file = LogFile::open(&dir).unwrap();
        let logger = Logger {
            stderr: env_logger::Builder::new().filter_level(log::LevelFilter::Trace).is_test(true).build(),
            file: Some(file),
        };
        // The test binary has one logger; this one writes into `dir` for as long as the test needs it.
        assert!(log::set_boxed_logger(Box::new(logger)).is_ok(), "another test installed a logger");
        log::set_max_level(log::LevelFilter::Trace);
        record_panics();
        // How an HTTP library dumps a request it sends, which only the terminal may show.
        log::trace!(target: "ureq_proto::util", "Authorization: Token 1d2e3f4a5b6c");
        // Shaped like the preview and IPC secrets: 64 hexadecimal digits.
        let token = "5eed".repeat(16);
        let panicked = std::thread::Builder::new()
            .name("export".into())
            .spawn({
                let token = token.clone();
                move || panic!("Cannot write /home/jana/Videos/private/reel.mp4 with token={token}")
            })
            .unwrap()
            .join();
        let _ = std::panic::take_hook();
        assert!(panicked.is_err());
        let log = std::fs::read_to_string(dir.join(LOG)).unwrap();
        // Other tests may panic meanwhile; their lines land here too.
        let line =
            log.lines().find(|line| line.contains("Thread export")).unwrap_or_else(|| panic!("no panic in {log:?}"));
        assert!(line.contains(" ERROR panic: Thread export panicked at "), "{line}");
        assert!(line.contains("diagnostics.rs:"), "{line}");
        assert!(line.ends_with("Cannot write ….mp4 with token=[hidden]"), "{line}");
        assert!(!log.contains(&token) && !log.contains("/home/jana") && !log.contains("reel"), "{log}");
        assert!(!log.contains("1d2e3f4a5b6c") && !log.contains("ureq_proto"), "{log}");
        std::fs::remove_dir_all(dir).ok();
    }

    fn asset(id: &str, kind: AssetKind) -> Asset {
        Asset {
            id: id.into(),
            name: format!("{id} private name.mov"),
            path: format!("/home/jana/Videos/{id}.mov"),
            kind,
            duration_us: 10_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        }
    }

    /// A project says its shape and what each file is, by number: never a file's name, folder or the project's name.
    #[test]
    fn a_project_is_described_by_its_shape_and_its_files_formats() {
        let mut project = Project::new("Jana's wedding");
        project
            .apply(EditCmd::AddAssets { assets: vec![asset("a", AssetKind::Video), asset("b", AssetKind::Audio)] })
            .unwrap();
        for _ in 0..2 {
            project.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        }
        let lines = project_lines(&project, true, 2, |asset| format!("format of {}", asset.id));
        assert_eq!(
            lines,
            [
                "Project: 1080×1920 30 fps · 20.0 s · 1 video, 0 audio, 0 text tracks · 2 clips · 2 files · an AI edit is running · 2 jobs running",
                "File 1 (video, 2 clips): format of a",
                "File 2 (audio, 0 clips): format of b",
            ]
        );
        assert!(!lines.join("\n").contains("private") && !lines.join("\n").contains("wedding"), "{lines:?}");
    }

    /// A file that cannot be read is still described by its number only: the error FFmpeg gives names the file.
    #[test]
    fn a_file_that_cannot_be_read_keeps_its_name_out_of_the_report() {
        let mut missing = asset("a", AssetKind::Video);
        missing.path = "/home/jana/Videos/HIV-test-Jana.mov".into();
        let line = describe(&missing);
        assert!(line.starts_with("cannot read it") && !line.contains("Jana") && !line.contains("Videos"), "{line}");
    }

    #[test]
    fn a_report_holds_the_actions_and_the_newest_lines_of_both_logs() {
        let dir = std::env::temp_dir().join(format!("nuzky-report-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let line = |n: usize| match n % 50 {
            0 => format!("2026-10-19T14:00:{:02}Z INFO action: user splitClip atUs={n}", n % 60),
            1 if n == 1051 => {
                format!("2026-10-19T14:00:00Z ERROR nuzky_app::jobs: Exporting Client-confidential {n}.mp4 failed")
            }
            1 => format!("2026-10-19T14:00:00Z ERROR ui: failure in Client-confidential {n}.mov"),
            2 => format!("2026-10-19T14:00:00Z WARN nuzky_engine::media: odd {n}"),
            _ => format!("other {n}"),
        };
        std::fs::write(dir.join(OLDER_LOG), (0..1000).map(|n| line(n) + "\n").collect::<String>()).unwrap();
        std::fs::write(dir.join(LOG), (1000..1100).map(|n| line(n) + "\n").collect::<String>()).unwrap();
        File::create(dir.join(NAMES_LEFT_OUT)).unwrap();
        let report =
            report(&["Nuzky 0.1.0-alpha (abc1234)".into()], &["Project: shape".into(), "File 1: hevc".into()], &dir);

        let full = &report.full;
        assert!(
            full.starts_with("Nuzky 0.1.0-alpha (abc1234)\nProject: shape\nFile 1: hevc\n\nLast 22 actions:\n"),
            "{full}"
        );
        assert!(
            full.contains(
                "\n  2026-10-19T14:00:40Z user splitClip atUs=1000\n  2026-10-19T14:00:30Z user splitClip atUs=1050\n"
            ),
            "{full}"
        );
        assert!(
            full.contains(
                "\nLast 300 lines of the log:\n  2026-10-19T14:00:20Z INFO action: user splitClip atUs=800\n"
            ),
            "{full}"
        );
        assert!(full.ends_with("\n  other 1099\n") && !full.contains("other 799\n"), "{full}");

        let summary = report.summary.join("\n");
        assert!(summary.starts_with("Nuzky 0.1.0-alpha (abc1234)\nProject: shape\nFile 1: hevc\nLast actions:\n  2026-10-19T14:00:50Z user splitClip atUs=350\n"), "{summary}");
        // The summary fills the public issue form by itself, so it says where errors came from, never what they said.
        assert!(
            summary.ends_with("atUs=1050\nLog: 22 errors, 22 warnings; the newest errors from ui, nuzky_app::jobs"),
            "{summary}"
        );
        assert!(!summary.contains("Client-confidential"), "{summary}");
        assert!(full.contains("ERROR nuzky_app::jobs: Exporting Client-confidential 1051.mp4 failed"), "{full}");
        std::fs::remove_dir_all(dir).ok();
    }

    /// A report names no file from the log: not one Nuzky never knew, not one of a project it opened, and not one a
    /// line of an older Nuzky's log kept.
    #[test]
    fn a_report_names_no_file_from_the_log() {
        let dir = std::env::temp_dir().join(format!("nuzky-report-names-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let older =
            "2026-12-01T10:00:00Z WARN nuzky_app::library: Cannot remove empty project 57bf68c32edb.nuzky: denied\n";
        std::fs::write(dir.join(LOG), older).unwrap();
        set_aside_named_logs(&dir);
        let mut project = Project::new("Wedding");
        project.apply(EditCmd::AddAssets { assets: vec![asset("C0179", AssetKind::Video)] }).unwrap();
        crate::telemetry::forget_names(&project);
        let file = LogFile::open(&dir).unwrap();
        file.append(&log_line(Level::Error, "ui", "Cannot read /Volumes/Untitled/M4ROOT/CLIP/C0177.MP4: Invalid data"));
        file.append(&log_line(Level::Error, "job", "Transcribing C0179.mov failed: no speech"));
        set_aside_named_logs(&dir);

        let full = report(&[], &[], &dir).full;
        assert!(full.contains(" ERROR ui: Cannot read ….MP4: Invalid data\n"), "{full}");
        assert!(full.contains(" ERROR job: Transcribing ….mov failed: no speech\n"), "{full}");
        assert!(!full.contains("C0177") && !full.contains("C0179") && !full.contains("57bf68c32edb"), "{full}");
        assert_eq!(std::fs::read_to_string(dir.join("with-names.log")).unwrap(), older, "the older log stays aside");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reports_never_replace_one_another_and_only_the_newest_stay() {
        let dir = std::env::temp_dir().join(format!("nuzky-reports-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(LOG), "kept\n").unwrap();
        for day in 1..=6 {
            std::fs::write(dir.join(format!("{REPORT}2026-01-0{day}-120000.txt")), format!("day {day}")).unwrap();
        }
        let first = save_report(&dir, "first").unwrap();
        let second = save_report(&dir, "second").unwrap();
        assert_ne!(first, second, "a second report in the same second gets a name of its own");
        let mut left: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        left.sort();
        let left: Vec<String> = left.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
        assert_eq!(left, ["day 4", "day 5", "day 6", "first", "second", "kept\n"]);
        assert_eq!(std::fs::read_to_string(dir.join(LOG)).unwrap(), "kept\n");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_full_log_moves_aside_and_the_next_record_starts_a_new_one() {
        let dir = std::env::temp_dir().join(format!("nuzky-rotate-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(LOG), vec![b'x'; MAX_BYTES as usize - 10]).unwrap();
        let file = LogFile::open(&dir).unwrap();
        file.append("a record longer than ten bytes\n");
        assert_eq!(std::fs::metadata(dir.join(OLDER_LOG)).unwrap().len(), MAX_BYTES - 10);
        assert_eq!(std::fs::read_to_string(dir.join(LOG)).unwrap(), "a record longer than ten bytes\n");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_marker_nobody_holds_means_the_last_run_crashed() {
        let dir = std::env::temp_dir().join(format!("nuzky-crash-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        // Another Nuzky that is still open holds its file; one that crashed left its file unheld.
        let open = File::create(dir.join(format!("{RUNNING}1"))).unwrap();
        open.lock().unwrap();
        let record =
            "crash: access violation writing memory\nin: igvk64.dll +0x64ea72\nafter: 5\nthread: preview-engine\n";
        std::fs::write(dir.join(format!("{RUNNING}2")), record).unwrap();
        watch_for_crashes(&dir).unwrap();
        assert!(crashed_before());
        assert_eq!(
            how_it_ended(),
            "It crashed in igvk64.dll at +0x64ea72 on the preview-engine thread, 5 s after starting: access violation \
             writing memory."
        );
        assert!(dir.join(format!("{RUNNING}1")).exists(), "the open window's file stays");
        assert!(!dir.join(format!("{RUNNING}2")).exists(), "the crashed one's file is gone");
        let own = dir.join(format!("{RUNNING}{}", std::process::id()));
        assert!(own.exists());
        quit();
        assert!(!own.exists(), "quitting is not a crash");
        drop(open);
        std::fs::remove_dir_all(dir).ok();
    }
}

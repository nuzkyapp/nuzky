//! The desktop's side of `nuzky_core::diagnostics`: the terminal it logs to, what ends the app without a crash, the
//! WebView2 processes it watches, the computer's memory, and the commands that build, save and show a report.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
#[cfg(unix)]
use std::{sync::OnceLock, time::Duration};

use nuzky_core::diagnostics::{self as core, Computer, Report, logs_dir};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, jobs, updates};

pub use nuzky_core::diagnostics::{crashed_before, ended_for_update, quit, set_graphics};

/// Logs to the terminal as before and, from the same records, to the log file; records panics; and notes whether
/// the previous Nuzky crashed.
pub fn init() {
    let stderr = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn"),
    )
    .build();
    let dir = logs_dir();
    match core::watch_for_crashes(&dir) {
        #[cfg(unix)]
        Ok(marker) => {
            quit_on_signals(&marker);
            #[cfg(target_os = "linux")]
            quit_with_the_desktop();
        }
        #[cfg(not(unix))]
        Ok(_) => {}
        Err(error) => eprintln!("Nuzky cannot tell whether it crashed: {error}"),
    }
    if crashed_before() {
        nuzky_engine::media::avoid_graphics_card();
    }
    core::init(&dir, Some(stderr));
}

/// The app once a project is open in it, whose last edits are saved when the system ends it.
#[cfg(unix)]
pub static APP: OnceLock<AppHandle> = OnceLock::new();

/// Saves the edits that still wait for the next one. On a thread of its own and for 2 s at most, as whoever holds the
/// session may keep it, and the system ends by force what takes longer.
#[cfg(unix)]
fn save_open_project() {
    let Some(app) = APP.get() else { return };
    let (done, saved) = std::sync::mpsc::channel();
    let save = move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        done.send(host.session.flush()).ok();
    };
    std::thread::Builder::new().spawn(save).ok();
    match saved.recv_timeout(Duration::from_secs(2)) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::error!("Saving before the end failed: {error:#}"),
        Err(error) => log::error!("Saving before the end did not finish: {error}"),
    }
}

/// Logging out, Ctrl+C in a terminal and `kill` end the app without a crash, so they remove its file too, and save the
/// project first. The same signal again ends the app at once, but for SIGHUP, which systemd sends right after SIGTERM
/// when the person logs out and a shell may repeat when its terminal closes.
#[cfg(unix)]
fn quit_on_signals(path: &std::path::Path) {
    use std::os::{fd::IntoRawFd, unix::ffi::OsStrExt};
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
    static PATH: OnceLock<std::ffi::CString> = OnceLock::new();
    static PIPE: AtomicI32 = AtomicI32::new(-1);
    static SEEN: AtomicI32 = AtomicI32::new(0);
    extern "C" fn end(signal: libc::c_int) {
        // Only calls a signal handler may make: the signal then ends the app as it would without a handler.
        unsafe {
            if let Some(path) = PATH.get() {
                libc::unlink(path.as_ptr());
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    extern "C" fn on_signal(signal: libc::c_int) {
        let again = SEEN.fetch_or(1 << signal, Relaxed) & (1 << signal) != 0 && signal != libc::SIGHUP;
        // SAFETY: a signal handler may write, and the pipe stays open.
        if again || unsafe { libc::write(PIPE.load(Relaxed), (&raw const signal).cast(), 4) } != 4 {
            end(signal);
        }
    }
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return };
    if PATH.set(path).is_err() {
        return;
    }
    if let Ok((mut signals, pipe)) = std::io::pipe() {
        PIPE.store(pipe.into_raw_fd(), Relaxed);
        let wait = move || {
            let mut signal = [0; 4];
            if std::io::Read::read_exact(&mut signals, &mut signal).is_ok() {
                quit();
                save_open_project();
                end(i32::from_ne_bytes(signal));
            }
        };
        std::thread::Builder::new().spawn(wait).ok();
    }
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe { libc::signal(signal, on_signal as *const () as libc::sighandler_t) };
    }
}

/// When the person logs out or restarts, the desktop may end before Nuzky. GTK then ends Nuzky at once, without a
/// signal, and only logs why. The desktop can also throw out Nuzky alone for a mistake of Nuzky's, a protocol error,
/// which GTK logs in the same words and stays a crash; so the connection itself has to be broken.
#[cfg(target_os = "linux")]
fn quit_with_the_desktop() {
    use std::ffi::{CStr, c_char};
    const LOST: [&str; 2] = ["Lost connection to Wayland compositor", "on X server"];
    const FAILED: [&str; 3] =
        ["Error flushing display", "Error reading events from display", "dispatching to Wayland display"];

    fn text(value: *const c_char) -> String {
        if value.is_null() {
            return String::new();
        }
        // SAFETY: GLib's text ends with a zero.
        unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
    }
    fn desktop_ended(message: &str) -> bool {
        // SAFETY: GLib keeps the text for as long as the app runs.
        let broken = |code| message.contains(&text(unsafe { glib_sys::g_strerror(code) }));
        LOST.iter().any(|lost| message.contains(lost))
            || FAILED.iter().any(|failed| message.contains(failed)) && (broken(libc::EPIPE) || broken(libc::ECONNRESET))
    }
    unsafe extern "C" fn write(
        level: glib_sys::GLogLevelFlags,
        fields: *const glib_sys::GLogField,
        count: libc::size_t,
        data: glib_sys::gpointer,
    ) -> glib_sys::GLogWriterOutput {
        // SAFETY: GLib passes `count` fields, whose value is a text when its length is negative.
        unsafe {
            let field = |key: &CStr| {
                let fields = if fields.is_null() { &[] } else { std::slice::from_raw_parts(fields, count) };
                let field = fields.iter().find(|field| field.length < 0 && CStr::from_ptr(field.key) == key);
                field.map(|field| text(field.value.cast()))
            };
            if field(c"GLIB_DOMAIN").as_deref() == Some("Gdk")
                && let Some(message) = field(c"MESSAGE")
                && desktop_ended(&message)
            {
                log::info!("The desktop ended before Nuzky: {}", message.trim());
                quit();
                save_open_project();
            }
            glib_sys::g_log_writer_default(level, fields, count, data)
        }
    }
    // SAFETY: nothing else in the app sets a writer, which GLib allows once, and this one lives as long as the app.
    unsafe { glib_sys::g_log_set_writer_func(Some(write), std::ptr::null_mut(), None) };
}

/// DBG_TERMINATE_PROCESS, the exit code Windows gives what it ends when the person signs out or shuts down. Windows may
/// end Nuzky too before it can quit, which is no crash.
#[cfg(windows)]
const ENDED_WITH_THE_SESSION: i32 = 0x4001_0004;

/// A WebView2 process that ends leaves the window empty or unresponsive while Nuzky runs on, so the log says which
/// one ended and why; a person who then ends Nuzky from Task Manager leaves no crash record of its own.
#[cfg(windows)]
pub fn watch_webview(app: &AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_REASON, ICoreWebView2ProcessFailedEventArgs2,
    };
    use windows_core::Interface;
    let Some(window) = app.get_webview_window("main") else { return };
    let app = app.clone();
    let watched = window.with_webview(move |webview| {
        let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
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
            if kind.0 == 0 && code == ENDED_WITH_THE_SESSION {
                log::info!("Windows ended WebView2 with the session");
                quit();
                crate::webview_recovery::browser_ended_with_the_session(&app);
                return Ok(());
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
            match kind.0 {
                0 => crate::webview_recovery::browser_ended(&app),
                1 => crate::webview_recovery::page_ended(&app),
                _ => {}
            }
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

/// This Nuzky's version with the commit it was built from.
fn version(app: &AppHandle) -> String {
    format!("{} ({})", app.package_info().version, env!("NUZKY_COMMIT"))
}

/// The computer's memory and the models downloaded, which a report and Help improve Nuzky tell.
pub(crate) fn computer() -> Computer {
    Computer {
        memory_gb: memory_gb(),
        speech_models: jobs::speech_models().into_iter().filter(|m| m.downloaded).map(|m| m.id.to_owned()).collect(),
        face_models: nuzky_vision::models::missing(nuzky_vision::models::ALL, &nuzky_analysis::models_dir()).is_empty(),
    }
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

/// Builds the report off the async runtime: describing the files opens each of them.
async fn build(app: &AppHandle) -> CmdResult<Report> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let session = state.session.lock().unwrap_or_else(PoisonError::into_inner).host.session.state().ok();
        let jobs = state.jobs.lock().unwrap_or_else(PoisonError::into_inner).len();
        let project = session
            .map(|s| core::project_lines(&s.project, s.open_run.is_some(), jobs, core::describe))
            .unwrap_or_else(|| vec!["No project is open.".into()]);
        core::report(&core::about(&version(&app), &computer()), &project, &logs_dir())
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
    session.map(|s| core::project_lines(&s.project, s.open_run.is_some(), 0, core::describe)).unwrap_or_default()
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
    let text = core::report_text(&description, report.full);
    let path = core::save_report(&logs_dir(), &text).map_err(crate::err)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    *LAST_REPORT.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
    let url = nuzky_core::feedback::bug_url(&version(&app), &description, &report.summary);
    let open_error = updates::open(&app, &url).err();
    Ok(SavedReport { name, open_error })
}

/// Shows the saved report in the file manager, to drag into the issue.
#[tauri::command]
pub async fn show_bug_report(app: AppHandle) -> CmdResult<()> {
    let path = LAST_REPORT.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or("No report was saved yet")?;
    if cfg!(debug_assertions) && std::env::var_os("NUZKY_OPENED_URLS").is_some() {
        return updates::open(&app, &format!("reveal {}", path.display()));
    }
    updates::reveal(&app, &path).map_err(crate::err)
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
    core::ui_error(&message);
}

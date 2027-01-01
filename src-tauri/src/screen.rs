//! Record screen in Media: the whole screen or one window, recorded by macOS's own `screencapture` or by Nuzky through
//! Windows' capture (`windows`) into Nuzky's folder while the user works in another app, and added to the project's
//! media when they stop. Only the user's click starts it, and the system, except X11, shows that the screen is being
//! recorded. Where the pointer was and where it clicked is kept beside the recording (`nuzky_engine::pointer`), for
//! zooms on the clicks. On Linux desktops on X11 Nuzky records the same way (`x11`); on Wayland the desktop's own question gives it a
//! screen or a window, without its clicks (`linux`).
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(not(windows))]
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::Asset;
use nuzky_engine::pointer::{self, Pointer};
use nuzky_session::Expect;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, CmdResult, Snapshot};

#[cfg(any(windows, target_os = "linux"))]
mod film;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

/// A window the user can record, as the system lists it, frontmost first.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenWindow {
    pub id: u32,
    pub app: String,
    /// Empty until Nuzky may record the screen: macOS hides other apps' window titles before that.
    pub title: String,
}

impl ScreenWindow {
    fn name(&self) -> String {
        match self.title.trim() {
            "" => self.app.clone(),
            title if title == self.app => self.app.clone(),
            title => format!("{} · {title}", self.app),
        }
    }
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenRecording {
    /// Milliseconds since 1970 when the recording started.
    pub started_ms: f64,
    /// The window recorded, or null for the whole screen.
    pub window: Option<ScreenWindow>,
    /// Whether its clicks are kept for zooms, which Wayland does not let an app see.
    pub clicks: bool,
    /// It stopped but could not be added to the project, such as while the AI edits; Stop adds it again.
    pub ended: bool,
}

/// What writes the recording.
enum Recorder {
    #[cfg(not(windows))]
    Program(Child),
    #[cfg(any(windows, target_os = "linux"))]
    Film(film::Film),
}

impl Recorder {
    fn ended(&mut self) -> bool {
        match self {
            #[cfg(not(windows))]
            Recorder::Program(child) => matches!(child.try_wait(), Ok(Some(_))),
            #[cfg(any(windows, target_os = "linux"))]
            Recorder::Film(film) => film.ended(),
        }
    }

    /// What the user should know when it ended by itself.
    fn why(&self) -> Option<&'static str> {
        match self {
            #[cfg(not(windows))]
            Recorder::Program(_) => None,
            #[cfg(any(windows, target_os = "linux"))]
            Recorder::Film(film) => film.why(),
        }
    }

    /// Ends it so it finishes the file. `screencapture` takes Ctrl+C, as on macOS 27 a key on its input no longer ends
    /// it and it records on; it is killed when it does not end.
    fn finish(&mut self) {
        match self {
            #[cfg(not(windows))]
            Recorder::Program(child) => {
                if matches!(child.try_wait(), Ok(None)) {
                    unsafe {
                        libc::kill(child.id() as i32, libc::SIGINT);
                    }
                }
                let deadline = Instant::now() + Duration::from_secs(20);
                while matches!(child.try_wait(), Ok(None)) {
                    if Instant::now() >= deadline {
                        child.kill().ok();
                        child.wait().ok();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            #[cfg(any(windows, target_os = "linux"))]
            Recorder::Film(film) => film.finish(),
        }
    }
}

struct Recording {
    recorder: Recorder,
    path: PathBuf,
    shown: ScreenRecording,
    /// How often each window was in front, for naming a recording of the whole screen after what it showed.
    seen: Arc<Mutex<HashMap<(String, String), u32>>>,
    done: Arc<AtomicBool>,
    /// Follows the pointer until `done`.
    pointer: Option<std::thread::JoinHandle<Pointer>>,
    /// What the desktop lets Nuzky record, until this goes.
    #[cfg(target_os = "linux")]
    _cast: Option<linux::Cast>,
}

/// A finished recording the project refused, kept until it is added or deleted.
struct Unsaved {
    asset: Asset,
    shown: ScreenRecording,
}

#[derive(Default)]
pub struct ScreenRecorder {
    current: Mutex<Option<Recording>>,
    unsaved: Mutex<Option<Unsaved>>,
    /// The desktop asks the user what to record.
    asking: AtomicBool,
}

impl ScreenRecorder {
    pub fn recording(&self) -> bool {
        self.current.lock().unwrap().is_some() || self.unsaved.lock().unwrap().is_some()
    }

    /// Stops the recording, as quitting does, and deletes it: it was never added to a project.
    pub fn quit(&self) {
        if let Some(recording) = self.current.lock().unwrap().take() {
            let (path, _) = finish(recording);
            std::fs::remove_file(path).ok();
        }
        if let Some(unsaved) = self.unsaved.lock().unwrap().take() {
            delete(&unsaved.asset);
        }
    }
}

/// `screencapture`, or in debug builds the tests' stand-in, which needs no permission.
#[cfg(not(windows))]
fn program() -> (PathBuf, bool) {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("NUZKY_SCREENCAPTURE") {
        return (path.into(), false);
    }
    (PathBuf::from("/usr/sbin/screencapture"), true)
}

/// The recording starts this long after `screencapture` does, as measured on macOS 27 on an M-series Mac.
#[cfg(not(windows))]
const FIRST_FRAME: Duration = Duration::from_millis(120);

/// Deletes a recording and its pointer.
fn delete(asset: &Asset) {
    std::fs::remove_file(&asset.path).ok();
    std::fs::remove_file(pointer::sidecar(std::path::Path::new(&asset.path))).ok();
}

/// Whether Nuzky may record the screen; the first time, macOS asks the user.
fn may_record() -> CmdResult<()> {
    #[cfg(target_os = "macos")]
    if program().1 && !mac::may_record() {
        return Err("SCREEN_PERMISSION: Allow Nuzky in System Settings › Privacy & Security › Screen & System Audio Recording, then quit and open Nuzky again.".into());
    }
    Ok(())
}

/// The windows of other apps, frontmost first. Asking for them is where macOS first asks the user to allow
/// recording, before they pick what to record.
/// None where the desktop itself asks what to record, as on Wayland.
#[tauri::command]
pub fn screen_windows() -> CmdResult<Option<Vec<ScreenWindow>>> {
    may_record()?;
    Ok((!asks()).then(windows))
}

/// Whether the desktop asks the user what to record and keeps the other windows and the clicks to itself.
fn asks() -> bool {
    #[cfg(target_os = "linux")]
    return program().1 && !x11::here();
    #[cfg(not(target_os = "linux"))]
    false
}

#[cfg(target_os = "macos")]
fn windows() -> Vec<ScreenWindow> {
    mac::windows()
}

#[cfg(windows)]
fn windows() -> Vec<ScreenWindow> {
    windows::windows().collect()
}

#[cfg(target_os = "linux")]
fn windows() -> Vec<ScreenWindow> {
    if x11::here() { x11::windows() } else { Vec::new() }
}

#[tauri::command]
pub fn screen_recording(state: State<'_, AppState>) -> Option<ScreenRecording> {
    let current = state.screen.current.lock().unwrap().as_ref().map(|r| r.shown.clone());
    current.or_else(|| state.screen.unsaved.lock().unwrap().as_ref().map(|u| u.shown.clone()))
}

/// Starts recording the whole screen, or `window`, until `screen_record_stop`; on Linux the desktop asks which. When it
/// ends by itself, such as from the system's own Stop, `screen-recording-ended` says so, and why if the user should know.
#[tauri::command]
pub async fn screen_record_start(app: AppHandle, window: Option<ScreenWindow>) -> CmdResult<ScreenRecording> {
    tauri::async_runtime::spawn_blocking(move || {
        let asking = &app.state::<AppState>().screen.asking;
        if asking.swap(true, Ordering::AcqRel) {
            return Err(ALREADY.into());
        }
        let started = start(&app, window);
        asking.store(false, Ordering::Release);
        started
    })
    .await
    .map_err(crate::err)?
}

const ALREADY: &str = "RECORDING: the screen is already being recorded";

fn start(app: &AppHandle, window: Option<ScreenWindow>) -> CmdResult<ScreenRecording> {
    may_record()?;
    let state = app.state::<AppState>();
    if state.screen.recording() {
        return Err(ALREADY.into());
    }
    let dir = crate::store::data_dir().join("recordings");
    std::fs::create_dir_all(&dir).map_err(crate::err)?;
    let path = dir.join(format!("screen-{}.mov", new_id()));
    let id = window.as_ref().map(|w| w.id);
    // A program would record on if Nuzky quit before it is kept here.
    let keep = || state.screen.current.lock().unwrap();
    // The desktop's question waits for the user, so nothing is locked while it does.
    #[cfg(target_os = "linux")]
    let cast = if asks() { Some(linux::ask()?) } else { None };
    #[cfg(target_os = "macos")]
    let (mut current, (recorder, first_frame), target) =
        (keep(), launch(screencapture(window.as_ref(), &path), &path)?, id);
    #[cfg(windows)]
    let (recorder, first_frame, target, mut current) = {
        let (film, target) = windows::record(id, &path)?;
        let first_frame = film.first_frame;
        (Recorder::Film(film), first_frame, target, keep())
    };
    #[cfg(target_os = "linux")]
    let (mut current, (recorder, first_frame), target) = if let Some(cast) = &cast {
        (keep(), launch(linux::recorder(cast, &path), &path)?, None)
    } else if program().1 {
        let (film, target) = x11::record(id, &path)?;
        let first_frame = film.first_frame;
        (keep(), (Recorder::Film(film), first_frame), Some(target))
    } else {
        (keep(), launch(screencapture(window.as_ref(), &path), &path)?, None)
    };
    let started_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
    let shown = ScreenRecording { started_ms, window, clicks: !asks(), ended: false };
    let (seen, done) = (Arc::new(Mutex::new(HashMap::new())), Arc::new(AtomicBool::new(false)));
    let pointer = {
        let (app, done) = (app.clone(), done.clone());
        std::thread::spawn(move || follow_pointer(&app, first_frame, target, &done))
    };
    *current = Some(Recording {
        recorder,
        path,
        shown: shown.clone(),
        seen: seen.clone(),
        done: done.clone(),
        pointer: Some(pointer),
        #[cfg(target_os = "linux")]
        _cast: cast,
    });
    drop(current);
    let app = app.clone();
    std::thread::spawn(move || watch(app, seen, done));
    Ok(shown)
}

#[cfg(not(windows))]
fn launch(mut command: Command, path: &std::path::Path) -> CmdResult<(Recorder, Instant)> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Nuzky could not start recording the screen ({e})"))?;
    let first_frame = Instant::now() + FIRST_FRAME;
    // A refusal, such as a window that closed, comes at once.
    let deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            std::fs::remove_file(path).ok();
            let said = child.stderr.take().map(std::io::read_to_string).and_then(Result::ok).unwrap_or_default();
            let said = said.trim();
            return Err(if cfg!(target_os = "linux") {
                log::warn!("Recording the screen ended at once: {said}");
                "The screen could not be recorded. Try again, and pick another screen or window if it keeps failing."
                    .into()
            } else if said.is_empty() {
                "The screen could not be recorded. Check that Nuzky may record the screen in System Settings › Privacy & Security."
                    .into()
            } else {
                format!("The screen could not be recorded: {said}")
            });
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok((Recorder::Program(child), first_frame))
}

#[cfg(not(windows))]
fn screencapture(window: Option<&ScreenWindow>, path: &std::path::Path) -> Command {
    let mut command = Command::new(program().0);
    command.args(["-x", "-v"]);
    if let Some(window) = window {
        // Without its shadow, the picture is the window, so the pointer can be placed on it.
        command.args(["-o", &format!("-l{}", window.id)]);
    }
    command.arg(path);
    command
}

/// The window in front.
fn front() -> Option<ScreenWindow> {
    #[cfg(windows)]
    return windows::windows().next();
    #[cfg(not(windows))]
    windows().into_iter().next()
}

/// Once a second: which window is in front, and whether the recording ended by itself.
fn watch(app: AppHandle, seen: Arc<Mutex<HashMap<(String, String), u32>>>, done: Arc<AtomicBool>) {
    while !done.load(Ordering::Acquire) {
        if let Some(front) = front() {
            *seen.lock().unwrap().entry((front.app, front.title)).or_default() += 1;
        }
        let state = app.state::<AppState>();
        let (ended, why) = match state.screen.current.lock().unwrap().as_mut() {
            Some(recording) if Arc::ptr_eq(&recording.done, &done) => {
                (recording.recorder.ended(), recording.recorder.why())
            }
            _ => return,
        };
        if ended {
            app.emit("screen-recording-ended", why).ok();
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(windows)]
type Target = windows::Target;
#[cfg(target_os = "macos")]
type Target = Option<u32>;
#[cfg(target_os = "linux")]
type Target = Option<x11::Target>;

/// Where the pointer was and clicked until `done`, in the time of the recording that starts at `first_frame`, on the
/// whole screen or on the window recorded. In debug builds `NUZKY_FAKE_POINTER` names a file that stands in for it.
fn follow_pointer(app: &AppHandle, first_frame: Instant, target: Target, done: &AtomicBool) -> Pointer {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("NUZKY_FAKE_POINTER") {
        while !done.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(50));
        }
        return std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    }
    #[cfg(target_os = "macos")]
    return mac::follow_pointer(app, first_frame, target, done);
    #[cfg(windows)]
    {
        let _ = app;
        windows::follow_pointer(first_frame, target, done)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        target.map(|target| x11::follow_pointer(first_frame, target, done)).unwrap_or_default()
    }
}

/// Ends the recording. Returns the file and the pointer kept while it recorded.
fn finish(mut recording: Recording) -> (PathBuf, Pointer) {
    recording.done.store(true, Ordering::Release);
    recording.recorder.finish();
    let pointer = recording.pointer.take().and_then(|thread| thread.join().ok()).unwrap_or_default();
    (recording.path, pointer)
}

/// What the recording showed: the window recorded, else the window in front most of the time.
fn name(shown: &ScreenRecording, seen: &HashMap<(String, String), u32>) -> String {
    if let Some(window) = &shown.window {
        return window.name();
    }
    let mut apps: HashMap<&str, u32> = HashMap::new();
    for ((app, _), n) in seen {
        *apps.entry(app).or_default() += n;
    }
    let Some(app) = apps.into_iter().max_by_key(|&(app, n)| (n, std::cmp::Reverse(app))).map(|(app, _)| app) else {
        return "Screen recording".into();
    };
    let title = seen
        .iter()
        .filter(|((a, _), _)| a == app)
        .max_by_key(|((_, title), n)| (**n, std::cmp::Reverse(title.clone())))
        .map(|((_, title), _)| title.clone())
        .unwrap_or_default();
    ScreenWindow { id: 0, app: app.to_owned(), title }.name()
}

/// The recorded file as an asset named after what it showed, or None when nothing was recorded.
fn recorded(recording: Recording) -> Option<Unsaved> {
    let (shown, seen) = (recording.shown.clone(), recording.seen.clone());
    let (path, pointer) = finish(recording);
    match nuzky_engine::media::probe(&path, new_id()) {
        Ok(mut asset) if asset.kind == nuzky_engine::model::AssetKind::Video => {
            asset.name = name(&shown, &seen.lock().unwrap());
            if !pointer.moves.is_empty() && pointer.save(&path).is_err() {
                // Without its pointer the recording is still a recording, only without zooms on its clicks.
                std::fs::remove_file(pointer::sidecar(&path)).ok();
            }
            Some(Unsaved { asset, shown: ScreenRecording { ended: true, ..shown } })
        }
        _ => {
            std::fs::remove_file(&path).ok();
            None
        }
    }
}

const NOTHING: &str = if cfg!(target_os = "macos") {
    "Nothing was recorded. Check that Nuzky may record the screen in System Settings › Privacy & Security."
} else {
    "Nothing was recorded. Try again."
};

/// Stops the recording. `keep` adds it to the project's media as one undo step; otherwise it is deleted. With
/// `take_shape` a project still empty takes the recording's shape in the same step. When the project refuses it, as
/// while the AI edits, it is kept for another Stop.
#[tauri::command]
pub async fn screen_record_stop(
    app: AppHandle,
    keep: bool,
    take_shape: bool,
    expected_epoch: Option<String>,
) -> CmdResult<Option<Snapshot>> {
    let recording = app.state::<AppState>().screen.current.lock().unwrap().take();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let was_running = recording.is_some();
        let unsaved = match recording {
            Some(recording) => recorded(recording),
            None => state.screen.unsaved.lock().unwrap().take(),
        };
        let Some(unsaved) = unsaved else {
            return if keep && was_running { Err(NOTHING.into()) } else { Ok(None) };
        };
        if !keep {
            delete(&unsaved.asset);
            return Ok(None);
        }
        let empty = if take_shape { state.project().ok() } else { None };
        let shape = empty.and_then(|project| crate::store::first_canvas(&project, &unsaved.asset));
        let mut add = vec![EditCmd::AddAssets { assets: vec![unsaved.asset.clone()] }];
        add.extend(shape);
        match state.apply_batch(add, None, Expect::default(), expected_epoch.as_deref()) {
            Ok(snap) => {
                crate::jobs::prepare_media(&state, &snap.project);
                Ok(Some(snap))
            }
            Err(error) => {
                *state.screen.unsaved.lock().unwrap() = Some(unsaved);
                Err(error)
            }
        }
    })
    .await
    .map_err(crate::err)?
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSEvent, NSEventMask};
    use objc2_foundation::{
        NSActivityOptions, NSArray, NSDictionary, NSNumber, NSProcessInfo, NSRect, NSString, ns_string,
    };
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use nuzky_engine::pointer::{Pointer, Trail};
    use tauri::AppHandle;

    use super::ScreenWindow;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    impl Rect {
        /// Where `at` is on it, in fractions from its top-left.
        fn share(&self, at: Point) -> [f32; 2] {
            [((at.x - self.x) / self.width.max(1.0)) as f32, ((at.y - self.y) / self.height.max(1.0)) as f32]
        }
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGRectMakeWithDictionaryRepresentation(dict: *const c_void, rect: *mut Rect) -> bool;
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    #[derive(Clone, Copy)]
    struct Point {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> NSRect;
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32)
        -> *mut NSArray<NSDictionary<NSString, AnyObject>>;
    }

    const ON_SCREEN_ONLY: u32 = 1 << 0;
    const INCLUDING_WINDOW: u32 = 1 << 3;
    const EXCLUDE_DESKTOP: u32 = 1 << 4;
    /// The pointer is looked at sixty times a second; clicks come from AppKit as they happen.
    const EVERY: Duration = Duration::from_millis(16);

    fn main_display() -> Rect {
        let r = unsafe { CGDisplayBounds(CGMainDisplayID()) };
        Rect { x: r.origin.x, y: r.origin.y, width: r.size.width, height: r.size.height }
    }

    /// The pointer in screen points from the top-left of the main display, as windows' bounds are given.
    fn location() -> Point {
        let at = NSEvent::mouseLocation();
        Point { x: at.x, y: main_display().height - at.y }
    }

    fn bounds(info: &NSDictionary<NSString, AnyObject>) -> Option<Rect> {
        let bounds = info.objectForKey(ns_string!("kCGWindowBounds"))?;
        let mut rect = Rect::default();
        unsafe { CGRectMakeWithDictionaryRepresentation(Retained::as_ptr(&bounds).cast(), &mut rect) }.then_some(rect)
    }

    /// What is recorded, in screen points: the window `window` where it is now, or the main display.
    fn area(window: Option<u32>) -> Option<Rect> {
        let Some(id) = window else { return Some(main_display()) };
        let list = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(INCLUDING_WINDOW, id)) }?;
        (list.count() > 0).then(|| bounds(&list.objectAtIndex(0))).flatten()
    }

    thread_local! {
        /// The click monitor of the recording, on the main thread, where AppKit gives the clicks.
        static MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    }

    /// Mouse buttons going down in other apps, as AppKit sees them: when, in seconds since the computer started, and
    /// where on the screen, from the bottom-left of the main display. AppKit gives an app the clicks of other apps
    /// without any permission, and never its own, so coming back to Nuzky to stop leaves no click. Main thread only.
    fn watch_clicks(into: Arc<Mutex<Vec<(f64, f64, f64)>>>) {
        let block = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit hands the handler a live event.
            let event = unsafe { event.as_ref() };
            let at = event.locationInWindow();
            into.lock().unwrap().push((event.timestamp(), at.x, at.y));
        });
        let mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block);
        MONITOR.with(|m| *m.borrow_mut() = monitor);
    }

    fn stop_watching_clicks() {
        if let Some(monitor) = MONITOR.with(|m| m.borrow_mut().take()) {
            // SAFETY: the monitor AppKit returned when it was added.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }

    /// Where the pointer was and clicked until `done`, in microseconds from `first_frame` and fractions of the
    /// recorded area. Needs no permission beyond recording the screen.
    pub fn follow_pointer(app: &AppHandle, first_frame: Instant, window: Option<u32>, done: &AtomicBool) -> Pointer {
        // Nuzky is in the background while the user works in another app; App Nap would look at the pointer seldom.
        let process = NSProcessInfo::processInfo();
        let activity = process.beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical,
            ns_string!("Following the pointer while recording the screen"),
        );
        let (started, uptime) = (Instant::now(), process.systemUptime());
        let clicks = Arc::new(Mutex::new(Vec::new()));
        let watched = clicks.clone();
        app.run_on_main_thread(move || watch_clicks(watched)).ok();
        let time = |at: Instant| {
            at.saturating_duration_since(first_frame).as_micros() as i64
                - first_frame.saturating_duration_since(at).as_micros() as i64
        };
        let mut trail = Trail::default();
        let mut recorded = area(window);
        let mut looked = Instant::now();
        let height = main_display().height;
        let since = time(started);
        let mut follow = |recorded: Option<Rect>, now: Instant| {
            let Some(area) = recorded else { return };
            // Each click on the window where it was then.
            for (at, x, y) in std::mem::take(&mut *clicks.lock().unwrap()) {
                trail.click(since + ((at - uptime) * 1e6) as i64, area.share(Point { x, y: height - y }));
            }
            trail.look(time(now), area.share(location()));
        };
        while !done.load(Ordering::Acquire) {
            std::thread::sleep(EVERY);
            let now = Instant::now();
            // A window may be moved while it is recorded; a click is placed on it as it is when clicked.
            let clicked = !clicks.lock().unwrap().is_empty();
            if window.is_some() && (clicked || now - looked >= Duration::from_millis(250)) {
                recorded = area(window).or(recorded);
                looked = now;
            }
            follow(recorded, now);
        }
        app.run_on_main_thread(stop_watching_clicks).ok();
        // SAFETY: the activity begun above, ended once.
        unsafe { process.endActivity(&activity) };
        follow(recorded, Instant::now());
        trail.finish()
    }

    /// Whether Nuzky may record the screen; the first time, macOS asks the user, and later the settings open.
    pub fn may_record() -> bool {
        unsafe {
            if CGPreflightScreenCaptureAccess() {
                return true;
            }
            if !CGRequestScreenCaptureAccess() {
                std::process::Command::new("open")
                    .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
                    .spawn()
                    .ok();
            }
        }
        false
    }

    /// Ordinary windows of other apps, at least 100 points each way, frontmost first.
    pub fn windows() -> Vec<ScreenWindow> {
        let list = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(ON_SCREEN_ONLY | EXCLUDE_DESKTOP, 0)) };
        let Some(list) = list else { return Vec::new() };
        let own = std::process::id() as i64;
        let number = |info: &NSDictionary<NSString, AnyObject>, key: &NSString| {
            info.objectForKey(key).and_then(|o| o.downcast::<NSNumber>().ok()).map(|n| n.as_i64())
        };
        let text = |info: &NSDictionary<NSString, AnyObject>, key: &NSString| {
            info.objectForKey(key)
                .and_then(|o| o.downcast::<NSString>().ok())
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        (0..list.count())
            .filter_map(|i| {
                let info = list.objectAtIndex(i);
                let layer = number(&info, ns_string!("kCGWindowLayer"))?;
                let pid = number(&info, ns_string!("kCGWindowOwnerPID"))?;
                let id = number(&info, ns_string!("kCGWindowNumber"))?;
                let rect = bounds(&info)?;
                let app = text(&info, ns_string!("kCGWindowOwnerName"));
                (layer == 0 && pid != own && rect.width >= 100.0 && rect.height >= 100.0 && !app.is_empty())
                    .then(|| ScreenWindow { id: id as u32, app, title: text(&info, ns_string!("kCGWindowName")) })
            })
            .collect()
    }
}

//! One Nuzky at a time on Windows, where a second double-click starts a second process: it brings the window of the
//! running Nuzky to the front and ends. A Nuzky with another data folder is another Nuzky.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::Duration;

use windows_sys::Win32::Foundation::{WAIT_ABANDONED_0, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// How long a second start waits for the running Nuzky to show its window, or to finish quitting. After that it
/// starts anyway, so a Nuzky that hangs cannot keep the person out.
const PATIENCE: Duration = Duration::from_secs(10);
/// The same while the running Nuzky still starts, which took 20 s on a slow computer.
const PATIENCE_AT_START: Duration = Duration::from_secs(60);

/// Held by the running Nuzky. Windows gives the mutex away once its process ends, however it ends.
pub struct Running {
    mutex: OwnedHandle,
    show: OwnedHandle,
    shown: OwnedHandle,
    started: OwnedHandle,
}

/// None once another Nuzky has shown its window.
pub fn claim() -> Option<std::io::Result<Running>> {
    use sha2::{Digest, Sha256};
    let folder = nuzky_session::store::data_dir();
    let id: String =
        Sha256::digest(folder.to_string_lossy().as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect();
    Running::open(&format!("app.nuzky-{id}")).map(|running| running.first(PATIENCE_AT_START, PATIENCE)).transpose()
}

impl Running {
    fn open(name: &str) -> std::io::Result<Self> {
        let wide = |suffix: &str| -> Vec<u16> { format!("Local\\{name}{suffix}").encode_utf16().chain([0]).collect() };
        let owned = |handle: *mut std::ffi::c_void| {
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: the call before gave this handle to close.
            Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
        };
        // SAFETY: the names end with a zero and outlive the calls. `show` and `shown` reset themselves once waited for.
        unsafe {
            Ok(Self {
                mutex: owned(CreateMutexW(std::ptr::null(), 0, wide("").as_ptr()))?,
                show: owned(CreateEventW(std::ptr::null(), 0, 0, wide("-show").as_ptr()))?,
                shown: owned(CreateEventW(std::ptr::null(), 0, 0, wide("-shown").as_ptr()))?,
                started: owned(CreateEventW(std::ptr::null(), 1, 0, wide("-started").as_ptr()))?,
            })
        }
    }

    fn first(self, at_start: Duration, later: Duration) -> Option<Self> {
        let (mutex, show, shown) = (self.mutex.as_raw_handle(), self.show.as_raw_handle(), self.shown.as_raw_handle());
        // SAFETY: the handles are open while `self` lives.
        let already_running = unsafe {
            if matches!(WaitForSingleObject(mutex, 0), WAIT_OBJECT_0 | WAIT_ABANDONED_0) {
                false
            } else {
                let started = WaitForSingleObject(self.started.as_raw_handle(), 0) == WAIT_OBJECT_0;
                let patience = if started { later } else { at_start };
                ResetEvent(shown);
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(show);
                let answer = WaitForMultipleObjects(2, [mutex, shown].as_ptr(), 0, patience.as_millis() as u32);
                ResetEvent(show);
                answer == WAIT_OBJECT_0 + 1
            }
        };
        if already_running {
            return None;
        }
        // SAFETY: as above. Set by a Nuzky that quit while this one waited.
        unsafe { ResetEvent(self.started.as_raw_handle()) };
        Some(self)
    }

    /// Nuzky has started, so from now on it answers at once unless it hangs.
    pub fn started(&self) {
        // SAFETY: the event is open while `self` lives.
        unsafe { SetEvent(self.started.as_raw_handle()) };
    }

    /// Runs `bring_to_front` for every later start; it answers through the `Shown` it gets once the window shows.
    pub fn listen(self: Arc<Self>, bring_to_front: impl Fn(Shown) + Send + 'static) -> std::io::Result<()> {
        std::thread::Builder::new().name("one-window".into()).spawn(move || {
            // SAFETY: the event is open while `self` lives.
            while unsafe { WaitForSingleObject(self.show.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
                bring_to_front(Shown(self.clone()));
            }
        })?;
        Ok(())
    }
}

pub struct Shown(Arc<Running>);

impl Shown {
    pub fn answer(self) {
        // SAFETY: the event is open while the Arc lives.
        unsafe { SetEvent(self.0.shown.as_raw_handle()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_second_start_shows_the_first_and_starts_itself_once_the_first_is_gone_or_hangs() {
        let name = format!("nuzky-test-{}", uuid::Uuid::new_v4());
        let start = |patience: u64| {
            let running = Running::open(&name).unwrap();
            std::thread::spawn(move || {
                running.first(Duration::from_secs(10), Duration::from_millis(patience)).is_some()
            })
        };
        let (quit, quitting) = channel::<()>();
        let (ready, started) = channel();
        let (asked, shows) = channel();
        let first = Running::open(&name).unwrap();
        let answers = Running::open(&name).unwrap();
        let process = std::thread::spawn(move || {
            let first = first.first(Duration::ZERO, Duration::ZERO).expect("nothing runs yet");
            first.started();
            ready.send(()).unwrap();
            quitting.recv().ok();
            drop(first);
        });
        started.recv().unwrap();
        assert!(start(300).join().unwrap(), "a Nuzky that does not answer keeps nobody out");
        Arc::new(answers)
            .listen(move |shown| {
                asked.send(()).ok();
                shown.answer();
            })
            .unwrap();
        assert!(!start(5000).join().unwrap(), "the first one shows its window");
        shows.recv().unwrap();
        quit.send(()).unwrap();
        process.join().unwrap();
        assert!(start(5000).join().unwrap(), "the first one is gone");
    }
}

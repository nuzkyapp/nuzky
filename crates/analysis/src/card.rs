//! Whether speech recognition may use the graphics card. whisper.cpp's Vulkan backend and the drivers under it can end
//! the whole app, so while recognition runs on the card a file in the models folder is open, and a crash notes itself
//! there. The next recognition, of the app, the CLI or an agent's server, then uses the processor, until the person
//! asks for the card again. Only a crash writes into the file: quitting, a kill, Task Manager, a shutdown and lost
//! power leave it empty, and an empty one means nothing.
//!
//! Recognition holds `.recognition.lock`, so one process at a time has the file open. macOS keeps none.

use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};

use whisper_rs::whisper_rs_sys as sys;

const FILE: &str = ".speech-on-graphics-card";
const CRASHED: &str = "crashed\n";
const TOLD: &str = "told\n";

/// The descriptor or handle of the open file, which a crash writes into.
static OPEN: AtomicIsize = AtomicIsize::new(NONE);
const NONE: isize = -1;

/// A graphics card's own memory below which the largest model is not recommended: recognising with it took 1.6 GB at
/// its peak on a Radeon RX 6800 XT and the small model 0.6 GB, and the desktop and the preview need some of 2 GB too.
const SMALL_MEMORY: usize = 5 << 29;

#[derive(Clone, Copy)]
struct Card {
    /// The card's own memory in bytes; None for integrated graphics, which share the computer's.
    memory: Option<usize>,
}

/// The device whisper.cpp picks (whisper_backend_init_gpu). Without a Vulkan driver, or with only a software one, ggml
/// lists none.
fn card() -> Option<Card> {
    static CARD: std::sync::OnceLock<Option<Card>> = std::sync::OnceLock::new();
    if test_failure().is_some() {
        return Some(Card { memory: None });
    }
    if !cfg!(feature = "gpu") || crate::ggml::ready().is_err() {
        return None;
    }
    *CARD.get_or_init(|| {
        // SAFETY: ggml builds its device list once and keeps it for the process; these only read it.
        (0..unsafe { sys::ggml_backend_dev_count() }).find_map(|i| unsafe {
            let device = sys::ggml_backend_dev_get(i);
            match sys::ggml_backend_dev_type(device) {
                sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU => {
                    let (mut free, mut total) = (0, 0);
                    sys::ggml_backend_dev_memory(device, &mut free, &mut total);
                    Some(Card { memory: (total > 0).then_some(total) })
                }
                sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU => Some(Card { memory: None }),
                _ => None,
            }
        })
    })
}

/// Whether recognition may run on a graphics card: ggml found one and it did not end Nuzky before.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub(crate) fn usable() -> bool {
    card().is_some() && !failed(&crate::models_dir())
}

/// Whether the card has too little memory of its own to recommend the largest model for it. ggml says nothing of how
/// fast a card is, nor how much memory integrated graphics may use, so those are never small here.
pub fn small_card() -> bool {
    card().and_then(|card| card.memory).is_some_and(|memory| memory < SMALL_MEMORY)
}

/// Whether Nuzky crashed while it recognised speech on the graphics card, so recognition uses the processor.
pub fn card_failed() -> bool {
    failed(&crate::models_dir())
}

/// Lets recognition use the graphics card again, as after an update of its driver.
pub fn use_card_again() -> std::io::Result<()> {
    if !card_failed() {
        return Ok(());
    }
    std::fs::remove_file(crate::models_dir().join(FILE))
}

/// Whether the person still has to be told that recognition moved to the processor; true once for each crash.
pub fn tell_card_failed() -> bool {
    tell(&crate::models_dir())
}

fn failed(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(FILE)).is_ok_and(|text| text.starts_with(CRASHED))
}

fn tell(dir: &Path) -> bool {
    let path = dir.join(FILE);
    let untold = std::fs::read_to_string(&path).is_ok_and(|text| text.starts_with(CRASHED) && !text.contains(TOLD));
    untold && File::options().append(true).open(path).and_then(|mut file| file.write_all(TOLD.as_bytes())).is_ok()
}

/// Open while recognition runs on the card. Drop it after the model's memory on the card is freed, which can crash too.
pub(crate) struct Watch {
    path: PathBuf,
    _file: File,
}

impl Watch {
    /// None where the file cannot be written; recognition then runs unwatched.
    pub(crate) fn start(dir: &Path) -> Option<Self> {
        let path = dir.join(FILE);
        let file = File::create(&path).ok()?;
        platform::watch();
        #[cfg(unix)]
        let handle = std::os::fd::AsRawFd::as_raw_fd(&file) as isize;
        #[cfg(windows)]
        let handle = std::os::windows::io::AsRawHandle::as_raw_handle(&file) as isize;
        OPEN.compare_exchange(NONE, handle, Ordering::AcqRel, Ordering::Acquire).ok()?;
        Some(Self { path, _file: file })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        OPEN.store(NONE, Ordering::Release);
        std::fs::remove_file(&self.path).ok();
    }
}

/// How recognition on the card is made to fail in a debug build, with or without a card: `NUZKY_TEST_SPEECH_CARD`, or
/// the file it names, says `state`, `recognition` or `crash`.
pub(crate) fn test_failure() -> Option<String> {
    let asked = if cfg!(debug_assertions) { std::env::var("NUZKY_TEST_SPEECH_CARD").ok()? } else { return None };
    Some(std::fs::read_to_string(&asked).unwrap_or(asked).trim().to_owned())
}

/// Ends the process as whisper.cpp does when a C++ exception leaves it.
pub(crate) fn crash_for_test() -> ! {
    unsafe extern "C" {
        fn abort() -> !;
    }
    // SAFETY: takes no arguments and never returns.
    unsafe { abort() }
}

/// Notes a crash for the next recognition. Runs in a crash handler, so it only writes, once.
#[cfg(any(target_os = "linux", windows))]
fn note() {
    if platform::quitting() {
        return;
    }
    let handle = OPEN.swap(NONE, Ordering::AcqRel);
    if handle != NONE {
        platform::write(handle, CRASHED.as_bytes());
    }
}

/// The process ends in order from here on: the driver's own cleanup, which can crash under a recognition that still
/// runs, says nothing about the card. Rust's `exit` skips this on Windows (`platform::quitting`).
#[cfg(any(target_os = "linux", windows))]
extern "C" fn quitting() {
    OPEN.store(NONE, Ordering::Release);
}

#[cfg(any(target_os = "linux", windows))]
unsafe extern "C" {
    /// The C library's, which runs what was registered last first, so before the cleanup of ggml loaded earlier.
    fn atexit(run: extern "C" fn()) -> std::ffi::c_int;
}

#[cfg(target_os = "linux")]
mod platform {
    use std::ffi::{c_int, c_void};
    use std::sync::OnceLock;

    const SIGNALS: [c_int; 5] = [libc::SIGABRT, libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE];

    /// The handlers before, such as the crash report's (nuzky-core's crash.rs), which run after this one.
    static PREVIOUS: OnceLock<[libc::sigaction; SIGNALS.len()]> = OnceLock::new();

    /// `exit` always runs what `atexit` registered.
    pub fn quitting() -> bool {
        false
    }

    pub fn write(handle: isize, bytes: &[u8]) {
        // SAFETY: write is async-signal-safe and the file is open while OPEN holds its descriptor.
        unsafe { libc::write(handle as c_int, bytes.as_ptr().cast(), bytes.len()) };
    }

    pub fn watch() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // SAFETY: an all-zero sigaction is valid; `on_signal` only makes calls a signal handler may make, on the
            // alternate stack Rust gives its threads.
            unsafe {
                super::atexit(super::quitting);
                let mut previous: [libc::sigaction; SIGNALS.len()] = std::mem::zeroed();
                for (signal, previous) in SIGNALS.iter().zip(&mut previous) {
                    libc::sigaction(*signal, std::ptr::null(), previous);
                }
                PREVIOUS.set(previous).ok();
                for signal in SIGNALS {
                    let mut action: libc::sigaction = std::mem::zeroed();
                    action.sa_sigaction = on_signal as *const () as libc::sighandler_t;
                    action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                    libc::sigemptyset(&mut action.sa_mask);
                    libc::sigaction(signal, &action, std::ptr::null_mut());
                }
            }
        });
    }

    extern "C" fn on_signal(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
        // Another process's `kill` is no crash; abort() sends its signal from this one.
        // SAFETY: the kernel passes the signal's information, which names the sender when a process sent it.
        let killed = !info.is_null() && unsafe { (*info).si_code <= 0 && (*info).si_pid() != libc::getpid() };
        if !killed {
            super::note();
        }
        let index = SIGNALS.iter().position(|s| *s == signal).unwrap_or(0);
        // SAFETY: calls the handler that was there before with what this one got, or ends the process as the signal
        // would have: raised now with the default action, it does once this handler returns.
        unsafe {
            match PREVIOUS.get().map(|all| all[index]) {
                Some(p) if p.sa_sigaction != libc::SIG_DFL && p.sa_sigaction != libc::SIG_IGN => {
                    if p.sa_flags & libc::SA_SIGINFO != 0 {
                        let handler: extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) =
                            std::mem::transmute(p.sa_sigaction);
                        handler(signal, info, context);
                    } else {
                        let handler: extern "C" fn(c_int) = std::mem::transmute(p.sa_sigaction);
                        handler(signal);
                    }
                }
                _ => {
                    libc::signal(signal, libc::SIG_DFL);
                    libc::raise(signal);
                }
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type Filter = unsafe extern "system" fn(*const c_void) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
        fn WriteFile(file: isize, bytes: *const u8, count: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        /// Whether the process ends in order and its libraries clean up.
        fn RtlDllShutdownInProgress() -> u8;
    }

    unsafe extern "C" {
        /// The C runtime's, which C and C++ libraries reach through abort().
        fn signal(signal: i32, handler: usize) -> usize;
    }

    const SIGABRT: i32 = 22;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    /// The handlers before, such as the crash report's (nuzky-core's crash.rs), which run after these.
    static FILTER: AtomicUsize = AtomicUsize::new(0);
    static ABORT: AtomicUsize = AtomicUsize::new(0);

    /// ExitProcess, which Rust's `exit` calls, ends the other threads and then lets the libraries clean up.
    pub fn quitting() -> bool {
        // SAFETY: only reads the loader's state.
        unsafe { RtlDllShutdownInProgress() != 0 }
    }

    pub fn write(handle: isize, bytes: &[u8]) {
        let mut written = 0;
        // SAFETY: the file is open while OPEN holds its handle.
        unsafe { WriteFile(handle, bytes.as_ptr(), bytes.len() as u32, &mut written, std::ptr::null_mut()) };
    }

    pub fn watch() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        // SAFETY: both handlers only write the note and pass the crash on.
        ONCE.call_once(|| unsafe {
            super::atexit(super::quitting);
            let before = SetUnhandledExceptionFilter(Some(on_exception));
            FILTER.store(before.map_or(0, |filter| filter as usize), Ordering::Release);
            ABORT.store(signal(SIGABRT, on_abort as *const () as usize), Ordering::Release);
        });
    }

    unsafe extern "system" fn on_exception(pointers: *const c_void) -> i32 {
        super::note();
        match FILTER.load(Ordering::Acquire) {
            0 => EXCEPTION_CONTINUE_SEARCH,
            // SAFETY: the filter that was there before, with what this one got.
            before => unsafe { std::mem::transmute::<usize, Filter>(before)(pointers) },
        }
    }

    extern "C" fn on_abort(code: i32) {
        super::note();
        // 0 is the default action, 1 ignores the signal and all bits set says there was an error; abort() then ends
        // the process itself.
        if let before @ 2..usize::MAX = ABORT.load(Ordering::Acquire) {
            // SAFETY: the handler that was there before.
            unsafe { std::mem::transmute::<usize, extern "C" fn(i32)>(before)(code) }
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    pub fn watch() {}
}

#[cfg(any(target_os = "linux", windows))]
#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: &str = "NUZKY_CARD_CHILD";
    const DIR: &str = "NUZKY_CARD_DIR";

    unsafe extern "C" {
        fn abort() -> !;
        #[cfg(not(windows))]
        fn _exit(code: i32) -> !;
        fn signal(signal: i32, handler: usize) -> usize;
        fn strlen(text: *const std::ffi::c_char) -> usize;
    }

    /// Ends the process at once, also while its libraries clean up.
    #[cfg(windows)]
    unsafe fn _exit(code: i32) -> ! {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn TerminateProcess(process: isize, code: u32) -> i32;
        }
        unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
        unreachable!()
    }

    /// Windows calls it as a library's cleanup when the process ends.
    #[cfg(windows)]
    #[used]
    #[unsafe(link_section = ".CRT$XLB")]
    static CLEANUP: unsafe extern "system" fn(*mut std::ffi::c_void, u32, *mut std::ffi::c_void) = cleanup;

    #[cfg(windows)]
    unsafe extern "system" fn cleanup(_: *mut std::ffi::c_void, reason: u32, _: *mut std::ffi::c_void) {
        const DLL_PROCESS_DETACH: u32 = 0;
        if reason == DLL_PROCESS_DETACH && CRASHES_WHILE_QUITTING.load(Ordering::Acquire) {
            crash_while_quitting();
        }
    }

    #[cfg(windows)]
    static CRASHES_WHILE_QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    extern "C" fn end(_: i32) {
        unsafe { _exit(77) }
    }

    extern "C" fn crash_while_quitting() {
        unsafe { abort() }
    }

    /// Run by the test below in processes of their own, which end as `NUZKY_CARD_CHILD` says. The handlers there before
    /// end a crash with code 77, so it leaves no report with the system.
    #[test]
    #[ignore = "ends its process; the test below runs it"]
    fn ending_child() {
        let (Ok(how), Some(dir)) = (std::env::var(CHILD), std::env::var_os(DIR)) else { return };
        unsafe {
            signal(if cfg!(windows) { 22 } else { 6 }, end as *const () as usize);
            #[cfg(target_os = "linux")]
            signal(libc::SIGSEGV, end as *const () as usize);
            #[cfg(target_os = "linux")]
            atexit(crash_while_quitting);
        }
        #[cfg(windows)]
        unsafe {
            CRASHES_WHILE_QUITTING.store(true, Ordering::Release);
            unsafe extern "system" fn quit(_: *const std::ffi::c_void) -> i32 {
                unsafe { _exit(77) }
            }
            platform::SetUnhandledExceptionFilter(Some(quit));
        }
        let watch = Watch::start(Path::new(&dir)).unwrap();
        std::thread::spawn(move || {
            let watch = watch;
            match how.as_str() {
                "abort" => unsafe { abort() },
                "driver" => {
                    // SAFETY: none; the C library reads through a null pointer, as a driver does when it crashes.
                    std::hint::black_box(unsafe { strlen(std::hint::black_box(std::ptr::null())) });
                }
                "quit" => std::process::exit(0),
                "kill" => {
                    println!("ready");
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
                _ => drop(watch),
            }
        })
        .join()
        .ok();
        unsafe { _exit(0) }
    }

    #[test]
    fn only_a_crash_on_the_card_moves_recognition_to_the_processor() {
        let root = std::env::temp_dir().join(format!("nuzky-card-{}", std::process::id()));
        for (how, crashes) in [("abort", true), ("driver", true), ("quit", false), ("kill", false), ("done", false)] {
            let dir = root.join(how);
            std::fs::create_dir_all(&dir).unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "card::tests::ending_child", "--ignored", "--nocapture"])
                .env(CHILD, how)
                .env(DIR, &dir)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            if how == "kill" {
                let lines = std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap()));
                assert!(lines.map_while(Result::ok).any(|line| line.contains("ready")));
                assert!(!failed(&dir), "recognition that runs is no failure, as another Nuzky sees it");
                child.kill().unwrap();
            }
            let status = child.wait().unwrap();
            if crashes || how == "quit" {
                assert_eq!(status.code(), Some(77), "{how}: the handler before was called");
            }
            assert_eq!(failed(&dir), crashes, "{how}");
            assert_eq!(dir.join(FILE).exists(), how != "done", "{how}");
            assert_eq!([tell(&dir), tell(&dir)], [crashes, false], "{how}: told once");
            assert_eq!(failed(&dir), crashes, "{how}: still on the processor once told");
        }
        std::fs::remove_dir_all(root).ok();
    }
}

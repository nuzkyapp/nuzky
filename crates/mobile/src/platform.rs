//! What the phone asks of the app: to pause and to leave the GPU alone in the background, to give memory back, to work
//! slower when it is hot, and to keep secrets under the system's key.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Result;
use nuzky_preview::{Engine, Msg};
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::{colour, cover, emit, look, media, work};

pub const AREA: Area = Area { free, app: |_, _, _| None, project: |_, _, _, _| None };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "background" => {
            background(args.flag("on"), args.flag("gpu"));
            Ok(Value::Null)
        }
        "pausePlayback" => {
            pause();
            Ok(Value::Null)
        }
        "memoryPressure" => {
            *SHORT_OF_MEMORY.lock().unwrap() = Some(Instant::now());
            work::forget_renderer();
            look::forget_renderer();
            cover::forget_renderer();
            colour::forget_tiles();
            Ok(Value::Null)
        }
        "heat" => args.int("level").map(|level| {
            HEAT.store(level, Ordering::Release);
            if level < SERIOUS {
                TOLD.store(false, Ordering::Release);
            }
            Value::Null
        }),
        #[cfg(target_os = "android")]
        "secretKey" => args.text("key").and_then(|key| {
            nuzky_oauth::unlock(&key)?;
            Ok(Value::Null)
        }),
        _ => return None,
    })
}

/// The preview of the open project.
static PLAYER: Mutex<Weak<Engine>> = Mutex::new(Weak::new());

pub fn set_player(engine: &Arc<Engine>) {
    *PLAYER.lock().unwrap() = Arc::downgrade(engine);
}

/// Pauses the preview and stops a sound played from the library. It waits for nothing, so the shell may call it from
/// a notification of the system.
fn pause() {
    if let Some(engine) = PLAYER.lock().unwrap().upgrade() {
        engine.send(Msg::Pause);
    }
    media::stop_preview();
}

/// The user left Nuzky (`on`) or came back. Playback pauses, and without `gpu` everything that draws, encodes or
/// recognises on the GPU waits where it is until they are back.
fn background(on: bool, gpu: bool) {
    log::info!("background {on}, GPU {gpu}");
    if on {
        pause();
    }
    crate::home::in_front(!on);
    crate::account::in_front(!on);
    nuzky_analysis::hold_recognition(on && !gpu);
    nuzky_engine::hold::hold(on && !gpu);
}

/// How hot the phone says it is, on iOS's scale, which the Android shell translates to: 0 nominal, 1 fair, 2 serious,
/// 3 critical.
static HEAT: AtomicI64 = AtomicI64::new(0);
static TOLD: AtomicBool = AtomicBool::new(false);
const SERIOUS: i64 = 2;
/// The longest a job rests at once, so Stop is still heard within half a second.
const REST: Duration = Duration::from_millis(400);

/// Lets a job rest between its steps while the phone is hot, a third of the time or more than half of it when it is
/// critical, so the phone cools down instead of shutting the app or its screen off. A download does not heat it.
pub struct Rest {
    worked: Instant,
    rests: bool,
}

impl Rest {
    pub fn new(kind: &str) -> Self {
        let light = matches!(
            kind,
            "models"
                | "speech-model"
                | "vision-models"
                | "scene-model"
                | "separation-model"
                | "enhance-model"
                | "object-model"
                | "voice-model"
                | "signIn"
                | "soundSearch"
                | "makeSound"
        );
        Self { worked: Instant::now(), rests: !light }
    }

    /// Called after each step.
    pub fn take(&mut self) {
        let heat = HEAT.load(Ordering::Acquire);
        if self.rests && heat >= SERIOUS {
            if !TOLD.swap(true, Ordering::AcqRel) {
                emit("hot", &Value::Null, &[]);
            }
            let share = if heat > SERIOUS { 1.5 } else { 0.5 };
            std::thread::sleep(self.worked.elapsed().mul_f64(share).min(REST));
        }
        self.worked = Instant::now();
    }
}

/// The phone's memory in bytes, as the system counts it: a little less than the maker says.
pub fn memory() -> Option<u64> {
    #[cfg(target_vendor = "apple")]
    {
        let (mut bytes, mut size) = (0u64, size_of::<u64>());
        // SAFETY: the name is NUL-terminated, and `bytes` has the size `size` says, which hw.memsize fills.
        let read = unsafe {
            libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &mut size, std::ptr::null_mut(), 0)
        };
        (read == 0).then_some(bytes)
    }
    #[cfg(windows)]
    {
        None
    }
    #[cfg(not(any(target_vendor = "apple", windows)))]
    {
        let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
        Some(u64::try_from(pages).ok()? * u64::try_from(size).ok()?)
    }
}

/// How many gigabytes of memory a phone needs for a model of `bytes`, when this one has less: beside a speech model
/// recognition holds the sound and about as much again, and the system ends an app that takes more than about half of
/// the phone's memory. Other work asks with the memory it holds (`vision::OBJECT_HOLDS`).
pub fn lacks_memory(bytes: u64) -> Option<u64> {
    const LARGE: u64 = 400_000_000;
    (bytes > LARGE && memory().is_some_and(|memory| memory < 5_000_000_000)).then_some(6)
}

/// What the whole app holds of the phone's memory now, as the system counts it when it ends apps that hold too much.
#[cfg(target_vendor = "apple")]
fn footprint() -> Option<u64> {
    /// `task_vm_info` of mach/task_info.h up to its `phys_footprint`.
    #[repr(C)]
    #[derive(Default)]
    struct VmInfo {
        virtual_size: u64,
        region_count: i32,
        page_size: i32,
        others: [u64; 16],
        phys_footprint: u64,
    }
    const TASK_VM_INFO: u32 = 22;
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: u32, info: *mut i32, count: *mut u32) -> i32;
    }
    let mut info = VmInfo::default();
    let mut count = (size_of::<VmInfo>() / size_of::<i32>()) as u32;
    // SAFETY: `info` has the room `count` says, which the kernel never writes past.
    let read = unsafe { task_info(mach_task_self_, TASK_VM_INFO, (&raw mut info).cast(), &mut count) };
    (read == 0).then_some(info.phys_footprint)
}

#[cfg(not(target_vendor = "apple"))]
fn footprint() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let held = |name| {
        let line = status.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim().trim_end_matches("kB").trim().parse::<u64>().ok()
    };
    Some((held("RssAnon:")? + held("VmSwap:").unwrap_or(0)) * 1024)
}

/// While it lives it watches how much memory the app holds, and then notes the most of it in the log, with the limit the
/// system sets for the app: what a phone needs for `work`, measured on that phone.
pub struct MemoryWatch {
    stop: mpsc::Sender<()>,
    watcher: Option<JoinHandle<()>>,
}

impl MemoryWatch {
    pub fn start(work: String) -> Self {
        let (stop, stopped) = mpsc::channel::<()>();
        let watcher = std::thread::spawn(move || {
            let before = footprint().unwrap_or(0);
            let (mut most, mut limit) = (before, None);
            while stopped.recv_timeout(Duration::from_millis(100)) == Err(RecvTimeoutError::Timeout) {
                let held = footprint().unwrap_or(0);
                most = most.max(held);
                limit = nuzky_vision::runtime::free_memory().map(|free| held + free).or(limit);
            }
            let mb = |bytes: u64| bytes / 1_000_000;
            let allowed =
                limit.map_or_else(String::new, |limit| format!(" of about {} MB the system allows", mb(limit)));
            log::info!("{work} held at most {} MB of memory{allowed}, {} MB before it", mb(most), mb(before));
        });
        Self { stop, watcher: Some(watcher) }
    }
}

impl Drop for MemoryWatch {
    fn drop(&mut self) {
        self.stop.send(()).ok();
        if let Some(watcher) = self.watcher.take() {
            watcher.join().ok();
        }
    }
}

/// Why a voice that takes `mb` of memory while it reads does not read on this phone: an app may take about half of the
/// memory, and the open project needs some of it.
pub fn lacks_memory_to_read(mb: u32) -> Option<String> {
    const LARGE: u32 = 800;
    (mb > LARGE && memory().is_some_and(|memory| memory < 5_000_000_000))
        .then(|| "This voice needs a phone with 6 GB of memory.".into())
}

/// When the system last said that memory runs short.
static SHORT_OF_MEMORY: Mutex<Option<Instant>> = Mutex::new(None);
const SHORT_FOR: Duration = Duration::from_secs(10 * 60);

/// Looking at the videos for the AI rests while the phone is hot, as jobs do, and puts pictures in words only on a phone
/// with the memory for the scene model beside the editor, not within ten minutes of running short of it.
pub fn limit_looking() {
    nuzky_vision::looks::limit(nuzky_vision::looks::Limits {
        rest: |worked| Rest { worked, rests: true }.take(),
        words: || {
            let short = SHORT_OF_MEMORY.lock().unwrap().is_some_and(|at| at.elapsed() < SHORT_FOR);
            !short && memory().is_some_and(|memory| memory >= 5_000_000_000)
        },
    });
}

/// Hands the sound output to the shell, which takes the system's sound for it while something plays.
pub fn hear_sound() {
    nuzky_preview::on_sound(|on| emit("sound", &json!({ "on": on }), &[]));
}

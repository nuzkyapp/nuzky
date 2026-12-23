//! What the phone asks of the app: to pause and to leave the GPU alone in the background, to give memory back, to work
//! slower when it is hot, and to keep secrets under the system's key.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::Result;
use nuzky_preview::{Engine, Msg};
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::Open;
use crate::{App, colour, cover, emit, look, media, work};

pub const AREA: Area = Area { free, app, project };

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

fn app(_: &str, _: &Args, _: &mut App) -> Option<Result<Value>> {
    None
}

fn project(_: &str, _: &Args, _: &Open, _: &Path) -> Option<Result<Value>> {
    None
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

/// How many gigabytes of memory a phone needs for a speech model of `bytes`, when this one has less: beside the model
/// recognition holds the sound and about as much again, and the system ends an app that takes more than about half of
/// the phone's memory.
pub fn lacks_memory(bytes: u64) -> Option<u64> {
    const LARGE: u64 = 400_000_000;
    (bytes > LARGE && memory().is_some_and(|memory| memory < 5_000_000_000)).then_some(6)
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

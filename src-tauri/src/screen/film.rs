//! A recording Nuzky writes itself, on a thread of its own, from pictures the system hands over.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use nuzky_engine::recording::{Picture, Writer, placed};

/// The first picture comes at once, also of a screen where nothing moves.
const PATIENCE: Duration = Duration::from_secs(5);
/// Every picture of a 60 or 75 Hz screen is kept, and of a faster one each second or third, so they stay even.
const GAP: Duration = Duration::from_millis(12);
/// On a computer that is too slow for that many, every second one of 60 a second, which stays even.
const SLOW_GAP: Duration = Duration::from_millis(29);
/// A picture written this long after it was drawn came late.
const LATE: Duration = Duration::from_millis(50);
/// So many late pictures within this time make the computer too slow, for as long as `SLOW_FOR`.
const LATE_MANY: usize = 10;
const LATE_WITHIN: Duration = Duration::from_secs(10);
const SLOW_FOR: Duration = Duration::from_secs(60);
/// Left free on the disk, as a file that cannot be finished cannot be played.
const KEEP_FREE: u64 = 500 << 20;
pub const FULL: &str = "The disk is almost full, so Nuzky can't record. Free some space, then record again.";
const FILLED: &str = "The disk is almost full, so the recording stopped.";

/// Whether the disk has room for a recording at `path`.
pub fn room(path: &Path) -> bool {
    path.parent().and_then(nuzky_core::speech::free_bytes).is_none_or(|free| free > KEEP_FREE)
}
/// How long a picture may rest before it is written again, so a recording where little moves has 30 a second.
pub const REST: Duration = Duration::from_millis(33);

/// What the system shows of a screen or a window.
pub trait Camera {
    /// Hands `show` the first picture drawn at `after` or later with the moment it was drawn, or the last one before
    /// when nothing else changed. Shows none when none came within `REST`.
    fn look(&mut self, after: Instant, show: &mut dyn FnMut(Instant, &Picture) -> Result<()>) -> Result<()>;
    /// Whether it is still there: a window closes, a screen gets unplugged.
    fn there(&self) -> bool;
}

pub struct Film {
    stop: Arc<AtomicBool>,
    full: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub first_frame: Instant,
    /// The size of the video, which it keeps.
    pub size: (u32, u32),
}

impl Film {
    /// Writes what `camera` shows to `path`, once its first picture came. None when none did, which the log explains.
    pub fn start<C: Camera>(path: &Path, camera: impl FnOnce() -> Result<C> + Send + 'static) -> Option<Film> {
        let (stop, full) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (started, heard) = mpsc::channel();
        let (stopping, filled, file) = (stop.clone(), full.clone(), path.to_owned());
        let thread = std::thread::Builder::new().name("nuzky-screen".into()).spawn(move || {
            if let Err(error) = camera().and_then(|camera| film(camera, &file, &stopping, &filled, &started)) {
                log::warn!("Recording the screen ended: {error:#}");
            }
        });
        let thread = thread.inspect_err(|error| log::warn!("Recording the screen did not start: {error}")).ok()?;
        match heard.recv_timeout(PATIENCE * 2) {
            Ok((first_frame, size)) => Some(Film { stop, full, thread: Some(thread), first_frame, size }),
            Err(_) => {
                stop.store(true, Ordering::Release);
                std::fs::remove_file(path).ok();
                None
            }
        }
    }

    /// Whether it ended by itself.
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// What the user should know when it ended by itself.
    pub fn why(&self) -> Option<&'static str> {
        self.full.load(Ordering::Acquire).then_some(FILLED)
    }

    /// Stops it and waits for the finished file.
    pub fn finish(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

fn film(
    mut camera: impl Camera,
    path: &Path,
    stop: &AtomicBool,
    full: &AtomicBool,
    started: &mpsc::Sender<(Instant, (u32, u32))>,
) -> Result<()> {
    let waited = Instant::now();
    let mut opened = None;
    while opened.is_none() {
        ensure!(!stop.load(Ordering::Acquire) && waited.elapsed() < PATIENCE, "No picture came");
        camera.look(waited, &mut |drawn, picture| {
            let mut writer = Writer::create(path, (picture.width, picture.height))?;
            writer.show(0, Some(picture))?;
            opened = Some((writer, drawn));
            Ok(())
        })?;
    }
    let Some((mut writer, began)) = opened else { return Ok(()) };
    started.send((began, writer.size())).ok();

    let since = |at: Instant| at.saturating_duration_since(began).as_micros() as i64;
    let mut last = began;
    let (mut late, mut waits) = (VecDeque::new(), 0);
    let mut slow_until = began;
    let mut looked = began;
    let mut ended = Ok(());
    // What was recorded until an error, as when the graphics driver restarts, is finished and kept.
    while ended.is_ok() && !stop.load(Ordering::Acquire) && camera.there() {
        let now = Instant::now();
        if now - looked >= Duration::from_secs(1) {
            looked = now;
            if !room(path) {
                full.store(true, Ordering::Release);
                break;
            }
        }
        late.retain(|&at| now - at < LATE_WITHIN);
        if late.len() >= LATE_MANY {
            log::info!("The recording takes every second picture for a while, as this computer is too slow for all");
            late.clear();
            slow_until = now + SLOW_FOR;
        }
        let gap = if now < slow_until { SLOW_GAP } else { GAP };
        let mut came = false;
        ended = camera.look(last + gap, &mut |drawn, picture| {
            (came, last) = (true, drawn);
            writer.show(since(drawn), Some(picture))?;
            if drawn.elapsed() > LATE || writer.waits() > waits {
                late.push_back(Instant::now());
            }
            waits = writer.waits();
            Ok(())
        });
        if ended.is_ok() && !came {
            ended = writer.show(since(Instant::now()), None);
        }
    }
    if ended.is_ok() {
        ended = writer.show(since(Instant::now()), None);
    }
    writer.finish().and(ended)
}

/// Where something is on the desktop, in pixels: left, top, width and height.
pub type Area = [i32; 4];

/// Where `at` on the desktop is in a video of `size` that shows `area`, in fractions from its top-left.
pub fn share([left, top, width, height]: Area, size: (u32, u32), at: (i32, i32)) -> [f32; 2] {
    let (width, height) = (width.max(1), height.max(1));
    let [x, y, shown_width, shown_height] = placed((width as u32, height as u32), size);
    let along = |at: i32, length: i32, start: u32, shown: u32, whole: u32| {
        ((f64::from(start) + f64::from(at) / f64::from(length) * f64::from(shown)) / f64::from(whole)) as f32
    };
    [along(at.0 - left, width, x, shown_width, size.0), along(at.1 - top, height, y, shown_height, size.1)]
}

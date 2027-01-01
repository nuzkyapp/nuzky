//! Drawing on the GPU and hardware encoding held while the process may not use them. iOS takes both from an app in the
//! background, which would fail an export or the preview half way, so the phone's shell holds them there and lets them
//! go on when the user comes back. A computer never holds.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::Result;

struct Gate {
    held: bool,
    drawing: usize,
}

static GATE: Mutex<Gate> = Mutex::new(Gate { held: false, drawing: 0 });
static CHANGED: Condvar = Condvar::new();
static HOLDS: AtomicU64 = AtomicU64::new(0);

/// How long `hold` waits for the frames being drawn: far longer than one takes, and within the seconds iOS gives an
/// app that goes to the background.
const SETTLE: Duration = Duration::from_secs(2);
/// How often a wait looks at the flag that stops it.
const LOOK: Duration = Duration::from_millis(100);

fn gate() -> MutexGuard<'static, Gate> {
    GATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Holds drawing until it is called with `false`. Answers once no frame is being drawn any more.
pub fn hold(on: bool) {
    let mut gate = gate();
    if on && !gate.held {
        HOLDS.fetch_add(1, Ordering::AcqRel);
    }
    gate.held = on;
    CHANGED.notify_all();
    let deadline = Instant::now() + SETTLE;
    while on && gate.held && gate.drawing > 0 {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            log::warn!("A frame is still being drawn while drawing is held");
            return;
        }
        gate = CHANGED.wait_timeout(gate, left).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
    }
}

/// Whether drawing is held now.
pub(crate) fn held() -> bool {
    gate().held
}

/// Waits while drawing is held; false once `stop` is set.
pub fn wait(stop: &AtomicBool) -> bool {
    drop(released(stop));
    !stop.load(Ordering::Relaxed)
}

fn released(stop: &AtomicBool) -> MutexGuard<'static, Gate> {
    let mut gate = gate();
    while gate.held && !stop.load(Ordering::Relaxed) {
        gate = CHANGED.wait_timeout(gate, LOOK).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
    }
    gate
}

/// How often drawing was held so far, which tells work that failed whether a hold broke it.
pub fn count() -> u64 {
    HOLDS.load(Ordering::Acquire)
}

/// Runs `work` once drawing is allowed, and again from its start when it failed while drawing was held: iOS takes the
/// hardware encoder away for good, so what it was writing cannot go on.
pub fn again_after_hold<T>(stop: &AtomicBool, mut work: impl FnMut() -> Result<T>) -> Result<T> {
    loop {
        wait(stop);
        let holds = count();
        match work() {
            Err(error) if count() != holds && wait(stop) => {
                log::warn!("Starting again after the background: {error:#}");
            }
            done => return done,
        }
    }
}

/// A frame being drawn or a model running on the graphics chip, which `hold` waits for.
pub struct Drawing;

/// Waits until drawing is allowed and says that a frame is being drawn until the answer is dropped; `None` once `stop`
/// is set.
pub fn drawing(stop: &AtomicBool) -> Option<Drawing> {
    let mut gate = released(stop);
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    gate.drawing += 1;
    Some(Drawing)
}

/// As `drawing`, for work the processor can do as well: `None` at once while drawing is held.
pub fn drawing_now() -> Option<Drawing> {
    let mut gate = gate();
    if gate.held {
        return None;
    }
    gate.drawing += 1;
    Some(Drawing)
}

impl Drop for Drawing {
    fn drop(&mut self) {
        gate().drawing -= 1;
        CHANGED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, since the gate is the process's: a frame waits for the end of a hold, a stopped one leaves, and only
    /// work that failed across a hold runs again.
    #[test]
    fn a_hold_stops_drawing_and_work_it_broke_starts_again() {
        let go_on = AtomicBool::new(false);
        let started = drawing(&go_on).unwrap();
        let holding = std::thread::spawn(|| hold(true));
        while !gate().held {
            std::thread::yield_now();
        }
        assert!(!holding.is_finished(), "the hold waits for the frame being drawn");
        drop(started);
        holding.join().unwrap();

        assert!(drawing(&AtomicBool::new(true)).is_none(), "a stopped export does not wait for the user to come back");
        let waiting = std::thread::spawn(|| drawing(&AtomicBool::new(false)).is_some());
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished());
        hold(false);
        assert!(waiting.join().unwrap());

        let mut tries = 0;
        let broken: Result<i32> = again_after_hold(&go_on, || {
            tries += 1;
            if tries == 1 {
                hold(true);
                hold(false);
            }
            anyhow::bail!("the encoder is gone")
        });
        assert!(broken.is_err());
        assert_eq!(tries, 2, "again after a hold, not after a failure of its own");
    }
}

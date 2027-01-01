//! Whether Nuzky rests. A phone's app does in the background, so what Nuzky does by itself there, syncing with the
//! account and sending what the person shares, waits until they are back.

use std::sync::{Condvar, Mutex};

static RESTS: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

pub fn rest(on: bool) {
    *RESTS.0.lock().unwrap() = on;
    RESTS.1.notify_all();
}

/// Returns at once unless Nuzky rests, else when it no longer does.
pub(crate) fn wait() {
    drop(RESTS.1.wait_while(RESTS.0.lock().unwrap(), |rests| *rests).unwrap());
}

pub(crate) fn resting() -> bool {
    *RESTS.0.lock().unwrap()
}

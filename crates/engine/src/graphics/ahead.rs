//! Draws the pictures of an export's graphics before their frames need them, on threads of their own: one can take
//! longer than the rest of its frame.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

use super::{MAX_PICTURE_BYTES, Parts, State, drawn_ahead, has_fields, has_three};
use crate::model::{Clip, ClipContent, Project};
use crate::proxy::PHONE;

/// Each has fonts and drawn texts of its own.
const THREADS: usize = 3;
/// Frames ahead of the one being drawn, fewer when their pictures are large.
const FRAMES: u64 = 8;

/// The frame an export draws now, which its graphics are drawn ahead of.
#[derive(Default)]
struct Now {
    frame: Mutex<u64>,
    moved: Condvar,
    over: AtomicBool,
}

impl Now {
    /// Waits until `frame` is at most `ahead` frames away; false once the export is over.
    fn wait_for(&self, frame: u64, ahead: u64) -> bool {
        let mut now = self.frame.lock().unwrap_or_else(PoisonError::into_inner);
        while !self.over.load(Ordering::Relaxed) && frame > *now + ahead {
            now = self.moved.wait(now).unwrap_or_else(PoisonError::into_inner);
        }
        !self.over.load(Ordering::Relaxed)
    }

    fn set(&self, frame: u64) {
        *self.frame.lock().unwrap_or_else(PoisonError::into_inner) = frame;
        self.moved.notify_all();
    }
}

struct Ends<'a>(&'a Now);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        let _now = self.0.frame.lock().unwrap_or_else(PoisonError::into_inner);
        self.0.over.store(true, Ordering::Relaxed);
        self.0.moved.notify_all();
    }
}

/// Whether the graphic has a flat picture, alone or over its 3D part.
fn is_flat(clip: &Clip) -> bool {
    let root = |parts: Parts| parts.scene.get("root").is_some_and(|root| !root.is_null());
    matches!(clip.content, ClipContent::Graphic { .. })
        && !has_fields(clip)
        && (!has_three(clip) || Parts::of(clip).is_some_and(root))
}

/// Runs `export` over `frames` frames, which calls what it is given with each frame it starts, while the graphics of the
/// next ones are drawn. `shown` lists the graphics of a frame with the time and the scale they are drawn at.
pub fn drawing_ahead<'p, T>(
    project: &'p Project,
    frames: u64,
    shown: impl Fn(u64, fn(&Clip) -> bool) -> Vec<(&'p Clip, i64, f32)> + Sync,
    export: impl FnOnce(&dyn Fn(u64)) -> T,
) -> T {
    // A phone has no memory for a second set of drawn texts.
    if PHONE || !project.tracks.iter().any(|t| !t.hidden && t.clips.iter().any(is_flat)) {
        return export(&|_| {});
    }
    let (now, next) = (Now::default(), AtomicU64::new(0));
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                let mut own = State::new();
                loop {
                    let frame = next.fetch_add(1, Ordering::Relaxed);
                    if frame >= frames || !now.wait_for(frame, FRAMES) {
                        return;
                    }
                    let graphics = shown(frame, is_flat);
                    let together = graphics.len();
                    for (clip, t_us, scale) in graphics {
                        let room = |bytes: usize| {
                            let ahead = (MAX_PICTURE_BYTES / 2 / (bytes * together).max(1)) as u64;
                            now.wait_for(frame, ahead.clamp(1, FRAMES))
                        };
                        drawn_ahead(&mut own, project, clip, t_us, scale, room);
                    }
                }
            });
        }
        let _ends = Ends(&now);
        export(&|frame| now.set(frame))
    })
}

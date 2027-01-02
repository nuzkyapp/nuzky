//! Background decoding: one thread per clip keeps a short queue of converted frames
//! around the requested time, so the render thread never waits on a seek it can skip.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ffmpeg_next::frame;

use crate::media::{Activity, DecodedFrame, RgbaFrame, VideoDecoder};

const LOOKAHEAD_PLAYING: usize = 4;
/// Jumping further ahead than this seeks instead of decoding through.
const FORWARD_SEEK_US: i64 = 1_000_000;
/// A decoder that reads no packet and gives no picture for this long while a frame is awaited is stuck. A slow one,
/// seeking through a long keyframe interval of 4K on a busy computer, reads and decodes several frames a second.
pub const STALL: Duration = Duration::from_secs(30);
/// How often a wait looks at the decoder's progress and its caller's stop. Time it slept longer, while the computer
/// or the app was suspended, counts as one tick: Windows' clock goes on through sleep.
const TICK: Duration = Duration::from_millis(100);
/// A wait longer than this is worth a line in the log.
const SLOW_WAIT: Duration = Duration::from_secs(8);
/// A decoder thread that has not ended this long after it was told to is stuck reading, as on a drive that stopped
/// answering, and is left to end by itself so the caller can say so.
const LET_GO: Duration = Duration::from_secs(2);
/// A clip played backwards decodes its file forwards in pieces of about this many bytes of converted frames, at least
/// 4 frames, and keeps about two pieces, so playback neither seeks for every frame nor holds a whole file's frames.
const BACKWARD_BYTES: usize = 48 << 20;
const BACKWARD_FRAMES: std::ops::RangeInclusive<usize> = 4..=32;
/// What an export keeps of the pictures decoded on the way to a piece played backwards, for the pieces before it. Enough
/// that a long keyframe interval is decoded a few times instead of once for every piece.
const KEPT_BYTES: usize = if cfg!(any(target_os = "ios", target_os = "android")) { 96 << 20 } else { 250 << 20 };

#[derive(Default)]
struct State {
    want_us: i64,
    size: (u32, u32),
    playing: bool,
    /// The clip plays its file backwards, so frames before the wanted one are decoded ahead.
    backward: bool,
    /// Every frame is waited for, as in an export, so decoding many ahead delays none that would show in time.
    unhurried: bool,
    /// Ascending by time. frames[i] is shown for [frames[i].t, frames[i+1].t).
    frames: VecDeque<RgbaFrame>,
    /// The frame shown before `size` changed, shown in the meantime until one of the new size is decoded.
    resized: Option<RgbaFrame>,
    /// Where what can be read starts: later than 0 in a copy made of a part of a video.
    start_us: i64,
    /// Time the queue was seeked to; frames[0] also covers [base_us, frames[0].t).
    base_us: i64,
    /// The decoder has no frames after the last queued one.
    eof: bool,
    /// The decoder's next frame does not follow the last queued one: it decoded a piece before the queue, or frames
    /// after the shown one were dropped while playing backwards. Frames after the queue then need a seek.
    detached: bool,
    /// HDR frames come in 16-bit floats, twice the bytes of 8-bit ones.
    deep: bool,
    /// The hardware's pictures come as they are (`VideoDecoder::coded`).
    coded: bool,
    /// Bumped when the queue is invalidated, so in-flight work is discarded.
    epoch: u64,
    error: Option<String>,
    shutdown: bool,
}

impl State {
    fn covering(&self, t: i64) -> Option<(usize, bool)> {
        let first = self.frames.front()?;
        if t < self.base_us {
            return None;
        }
        let idx = self.frames.iter().rposition(|f| f.t_us <= t).unwrap_or(0);
        if t < first.t_us && idx == 0 {
            // Between the seek point and the first real frame.
            return Some((0, true));
        }
        let exact = idx + 1 < self.frames.len() || self.eof;
        Some((idx, exact))
    }

    /// The frame to show at `t` while the exact one is not decoded.
    fn nearest(&self, t: i64, backward: bool) -> Option<&RgbaFrame> {
        let nearest = match self.covering(t) {
            Some((idx, _)) => self.frames.get(idx),
            None if backward => self.frames.back(),
            None => self.frames.front(),
        };
        nearest.or(self.resized.as_ref())
    }

    fn needs_seek(&self) -> bool {
        match (self.frames.front(), self.frames.back()) {
            (Some(_), Some(last)) => {
                self.want_us < self.base_us
                    || (!self.eof && self.want_us > last.t_us + FORWARD_SEEK_US)
                    || (self.detached && (self.want_us > last.t_us || (!self.reads_backward() && self.needs_ahead())))
                    || (self.reads_backward() && !self.eof && self.want_us >= last.t_us)
            }
            _ => true,
        }
    }

    /// Converted frames in one piece of backward decoding.
    fn backward_frames(&self) -> usize {
        let texel = if self.deep { 8 } else { 4 };
        (BACKWARD_BYTES / (self.size.0 as usize * self.size.1 as usize * texel).max(1))
            .clamp(*BACKWARD_FRAMES.start(), *BACKWARD_FRAMES.end())
    }

    fn reads_backward(&self) -> bool {
        self.backward && self.playing
    }

    fn needs_more(&self) -> bool {
        if self.reads_backward() {
            let before = self.frames.iter().filter(|f| f.t_us <= self.want_us).count();
            return self.base_us > self.start_us && before <= self.backward_frames() / 2;
        }
        self.needs_ahead()
    }

    /// Frames after the wanted one, as playing forwards decodes them.
    fn needs_ahead(&self) -> bool {
        if self.eof {
            return false;
        }
        let ahead = self.frames.iter().filter(|f| f.t_us > self.want_us).count();
        ahead == 0 || (self.playing && ahead < LOOKAHEAD_PLAYING)
    }

    fn has_work(&self) -> bool {
        self.size.0 > 0 && self.error.is_none() && (self.needs_seek() || self.needs_more())
    }
}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
}

pub struct VideoWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Disconnects when the decoder thread ends.
    ended: Receiver<()>,
    activity: Arc<Activity>,
    /// The decoder's steps when a wait last looked, and how long waits have seen them unchanged since.
    seen_steps: u64,
    idle: Duration,
    pub last_used: Instant,
    pub exact: bool,
    /// The preview proxy it decodes instead of the original file, if any.
    pub proxy: Option<PathBuf>,
}

/// How `VideoWorker::get` waits for the exact frame.
#[derive(Clone, Copy)]
pub struct Patience<'a> {
    /// Waiting ends at once when it is set, as an export's Cancel does.
    pub stop: &'a AtomicBool,
    /// Waiting ends after this long while decoding goes on, for a caller that asks again.
    pub within: Option<Duration>,
}

/// Why a waiting `VideoWorker::get` returned without the exact frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missed {
    Stopped,
    /// `Patience::within` passed while the decoder was still working on it.
    Pending,
    /// The decoder did nothing for `STALL`.
    Stalled,
}

impl VideoWorker {
    pub fn spawn(path: PathBuf) -> Self {
        Self::start(path.clone(), None, false, move || VideoDecoder::open(&path))
    }

    /// For an HDR renderer, whose HDR frames it gives in 16-bit floats (`VideoDecoder::deep`).
    pub fn spawn_deep(path: PathBuf) -> Self {
        Self::start(path.clone(), None, true, move || VideoDecoder::open(&path))
    }

    /// For an export, which reads whole files (`VideoDecoder::open_for_export`), in 16-bit floats when `deep`.
    pub(crate) fn spawn_for_export(path: PathBuf, deep: bool) -> Self {
        Self::start(path.clone(), None, deep, move || VideoDecoder::open_for_export(&path))
    }

    /// For the preview, which jumps around the file (`VideoDecoder::open_for_seeking`).
    pub fn spawn_for_seeking(path: PathBuf) -> Self {
        Self::start(path.clone(), None, false, move || VideoDecoder::open_for_seeking(&path))
    }

    /// Decodes a preview proxy (`crate::proxy`), which gives the frames of its original at the same times.
    pub fn spawn_proxy(proxy: PathBuf) -> Self {
        Self::start(proxy.clone(), Some(proxy.clone()), false, move || VideoDecoder::open_proxy(&proxy))
    }

    /// Decodes an enhanced copy (`crate::enhance`), which gives larger frames than its original at the same times.
    pub(crate) fn spawn_enhanced(copy: crate::enhance::Copy) -> Self {
        let state = State { start_us: copy.start_us(), ..State::default() };
        Self::start_from(state, PathBuf::from(copy.id()), None, move || copy.open())
    }

    fn start(
        path: PathBuf,
        proxy: Option<PathBuf>,
        deep: bool,
        open: impl FnOnce() -> anyhow::Result<VideoDecoder> + Send + 'static,
    ) -> Self {
        Self::start_from(State { deep, ..State::default() }, path, proxy, open)
    }

    fn start_from(
        state: State,
        path: PathBuf,
        proxy: Option<PathBuf>,
        open: impl FnOnce() -> anyhow::Result<VideoDecoder> + Send + 'static,
    ) -> Self {
        let deep = state.deep;
        let shared = Arc::new(Shared { state: Mutex::new(state), cv: Condvar::new() });
        let s = shared.clone();
        let activity = Arc::new(Activity::default());
        let a = activity.clone();
        let (ending, ended) = channel();
        let thread = std::thread::Builder::new()
            .name("video-decode".into())
            .spawn(move || {
                let _ending = ending;
                run(s, a, path, deep, open)
            })
            .expect("spawn decoder thread");
        Self {
            shared,
            thread: Some(thread),
            ended,
            activity,
            seen_steps: 0,
            idle: Duration::ZERO,
            last_used: Instant::now(),
            exact: false,
            proxy,
        }
    }

    pub fn error(&self) -> Option<String> {
        self.shared.state.lock().unwrap().error.clone()
    }

    /// Whether the next frames come as the hardware decoded them, for the graphics chip alone.
    pub(crate) fn give_coded(&mut self, coded: bool) {
        let mut st = self.shared.state.lock().unwrap();
        if st.coded != coded {
            st.coded = coded;
            st.frames.clear();
            st.epoch += 1;
        }
    }

    /// Returns the frame to show at `t_us`. With `wait`, waits for the exact frame as long as the decoder works on it;
    /// otherwise returns the nearest ready frame or `None` and lets decoding catch up. After a decoding error it gives
    /// the nearest frame and `error` tells why. `backward` when the clip plays its file backwards.
    pub fn get(
        &mut self,
        t_us: i64,
        size: (u32, u32),
        playing: bool,
        wait: Option<Patience>,
        backward: bool,
    ) -> Result<Option<RgbaFrame>, Missed> {
        let got = self.wait_for(t_us, size, playing, wait, backward);
        // Used until the wait ended, so a long one does not leave it looking idle to `Renderer::drop_stale_workers`.
        self.last_used = Instant::now();
        got
    }

    fn wait_for(
        &mut self,
        t_us: i64,
        size: (u32, u32),
        playing: bool,
        wait: Option<Patience>,
        backward: bool,
    ) -> Result<Option<RgbaFrame>, Missed> {
        self.exact = false;
        let started = Instant::now();
        let mut st = self.shared.state.lock().unwrap();
        if st.size != size {
            st.resized = st.nearest(t_us, backward).cloned();
            st.size = size;
            st.frames.clear();
            st.epoch += 1;
        }
        st.want_us = t_us;
        st.playing = playing;
        st.backward = backward;
        st.unhurried = wait.as_ref().is_some_and(|wait| wait.within.is_none());
        loop {
            if let Some((idx, exact)) = st.covering(t_us) {
                // Drop frames that can no longer be shown: those already passed, and played backwards those after
                // the next one, which only tells the shown frame is exact.
                let shown = if backward {
                    if st.frames.len() > idx + 2 {
                        st.frames.truncate(idx + 2);
                        st.eof = false;
                        st.detached = true;
                    }
                    idx
                } else {
                    for _ in 0..idx {
                        st.frames.pop_front();
                    }
                    if idx > 0 {
                        st.base_us = st.frames[0].t_us;
                    }
                    0
                };
                let frame = st.frames[shown].clone();
                if exact || wait.is_none() {
                    self.exact = exact;
                    self.shared.cv.notify_all();
                    if wait.is_some() {
                        self.idle = Duration::ZERO;
                        let waited = started.elapsed();
                        if waited > SLOW_WAIT {
                            log::info!("Decoding took {:.1} s to give the frame at {t_us} us", waited.as_secs_f64());
                        }
                    }
                    return Ok(Some(frame));
                }
            }
            self.shared.cv.notify_all();
            let Some(wait) = wait.filter(|_| st.error.is_none()) else {
                return Ok(st.nearest(t_us, backward).cloned());
            };
            if wait.stop.load(Ordering::Relaxed) {
                return Err(Missed::Stopped);
            }
            let left = wait.within.map(|within| within.saturating_sub(started.elapsed()));
            if left == Some(Duration::ZERO) {
                return Err(Missed::Pending);
            }
            let steps = self.activity.steps();
            if steps != self.seen_steps {
                (self.seen_steps, self.idle) = (steps, Duration::ZERO);
            }
            if self.idle >= STALL {
                log::warn!(
                    "The decoder gave nothing for {} s while the frame at {t_us} us was awaited",
                    STALL.as_secs()
                );
                return Err(Missed::Stalled);
            }
            let tick = left.map_or(TICK, |left| left.min(TICK));
            let asleep = Instant::now();
            st = self.shared.cv.wait_timeout(st, tick).unwrap().0;
            self.idle += asleep.elapsed().min(tick);
        }
    }
}

impl Drop for VideoWorker {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().shutdown = true;
        // A thread in the middle of a long seek stops at its next packet, so a cancelled export ends soon.
        self.activity.abandon();
        self.shared.cv.notify_all();
        if let Some(t) = self.thread.take() {
            match self.ended.recv_timeout(LET_GO) {
                Err(RecvTimeoutError::Timeout) => log::warn!("A video decoder did not stop; it ends by itself"),
                _ => drop(t.join()),
            }
        }
    }
}

fn run(
    shared: Arc<Shared>,
    activity: Arc<Activity>,
    path: PathBuf,
    deep: bool,
    open: impl FnOnce() -> anyhow::Result<VideoDecoder>,
) {
    let mut decoder = match open() {
        Ok(mut d) => {
            d.deep = deep;
            d.activity = activity.clone();
            d
        }
        Err(e) => {
            let mut st = shared.state.lock().unwrap();
            st.error = Some(format!("{e:#}"));
            shared.cv.notify_all();
            return;
        }
    };

    let mut kept = Kept::default();
    loop {
        let (want, size, seek, epoch, backward, unhurried, first, span, start, each) = {
            let mut st = shared.state.lock().unwrap();
            while !st.shutdown && !st.has_work() {
                st = shared.cv.wait(st).unwrap();
            }
            if st.shutdown {
                return;
            }
            decoder.coded = st.coded;
            let span = st.backward_frames() as i64 * decoder.frame_duration_us.max(1);
            (
                st.want_us,
                st.size,
                st.needs_seek(),
                st.epoch,
                st.reads_backward(),
                st.unhurried,
                st.frames.front().map(|f| f.t_us),
                span,
                st.start_us,
                // A decoder that plays late still shows each frame it gets to, instead of none until it caught up.
                st.frames.back().is_some_and(|f| f.t_us >= st.want_us) || (st.playing && !st.unhurried),
            )
        };

        if !backward || !unhurried {
            kept = Kept::default();
        }
        let leads = decoder.leads_to(want);
        let mut piece = |from, until| match unhurried {
            true => kept.piece(&mut decoder, from, until, size),
            false => decode_piece(&mut decoder, from, until, size),
        };
        let result = match (seek, backward, first) {
            (true, true, _) => piece((want - span).max(start), want),
            (true, false, _) if leads => match decode_on(&mut decoder, want, size) {
                Ok(Step::Next(_)) => seek_to(&mut decoder, want, size),
                on => on,
            },
            (true, false, _) => seek_to(&mut decoder, want, size),
            (false, true, Some(first)) => piece((first - span).max(start), first - 1).map(|step| match step {
                Step::Piece { frames, base, .. } => {
                    Step::Before { frames: frames.into_iter().filter(|f| f.t_us < first).collect(), base, first }
                }
                other => other,
            }),
            (false, _, _) if each => decode_next(&mut decoder, size),
            (false, _, _) => decode_on(&mut decoder, want, size),
        };
        let nothing = matches!(&result, Ok(Step::Piece { frames, .. }) if frames.is_empty());
        if decoder.on_hardware() && (result.is_err() || nothing) && !activity.abandon.load(Ordering::Relaxed) {
            let why = result.err().map_or("no picture came".into(), |e| format!("{e:#}"));
            log::warn!("Decoding {} in software: {why}", path.display());
            match VideoDecoder::open(&path) {
                Ok(software) => {
                    decoder = software;
                    (decoder.deep, decoder.activity) = (deep, activity.clone());
                    kept = Kept::default();
                    // The new decoder starts at the file's start, not after the frames in the queue.
                    shared.state.lock().unwrap().detached = true;
                    continue;
                }
                Err(e) => {
                    shared.state.lock().unwrap().error = Some(format!("{e:#}"));
                    shared.cv.notify_all();
                    continue;
                }
            }
        }
        let mut st = shared.state.lock().unwrap();
        if st.shutdown {
            return;
        }
        if st.epoch != epoch {
            continue;
        }
        match result {
            // A seek that found no picture before the end decoded from the file's start, so none of it decodes.
            Ok(Step::Piece { frames, .. }) if frames.is_empty() => {
                st.error = Some("No picture in the video decodes".into());
            }
            Ok(Step::Piece { frames, base, eof, detached }) => {
                st.frames = frames.into();
                st.base_us = base;
                st.eof = eof;
                st.detached = detached;
            }
            // Only onto the piece it was decoded before; its start moves back even without a frame, so the next
            // piece starts earlier.
            Ok(Step::Before { frames, base, first }) => {
                if st.frames.front().is_some_and(|f| f.t_us == first) {
                    for frame in frames.into_iter().rev() {
                        st.frames.push_front(frame);
                    }
                    st.base_us = base.min(st.frames[0].t_us);
                    st.detached = true;
                }
            }
            Ok(Step::Next(Some(frame))) => st.frames.push_back(frame),
            Ok(Step::Next(None)) => st.eof = true,
            Err(e) => {
                log::error!("Decoding {} failed: {e:#}", path.display());
                st.error = Some(format!("{e:#}"));
            }
        }
        if !st.frames.is_empty() {
            st.resized = None;
        }
        shared.cv.notify_all();
    }
}

enum Step {
    /// The frames from the one covering `base` on: after a seek, or for playing backwards.
    Piece {
        frames: Vec<RgbaFrame>,
        base: i64,
        eof: bool,
        /// They were kept from an earlier pass, so the decoder's next frame does not follow them.
        detached: bool,
    },
    /// Frames before the queue's first frame `first`.
    Before {
        frames: Vec<RgbaFrame>,
        base: i64,
        first: i64,
    },
    Next(Option<RgbaFrame>),
}

/// The last pictures decoded before a piece played backwards, ascending by time.
#[derive(Default)]
struct Kept {
    pictures: VecDeque<(i64, KeptPicture)>,
    size: (u32, u32),
    /// The file has no frames after `pictures`.
    eof: bool,
}

/// Whichever takes less memory.
enum KeptPicture {
    Decoded(frame::Video),
    Converted(RgbaFrame),
}

fn decoded_bytes(f: &frame::Video) -> usize {
    (0..f.planes()).map(|plane| f.data(plane).len()).sum()
}

impl Kept {
    /// What `decode_piece` gives, decoding only when the pictures kept do not reach back to `from`.
    fn piece(&mut self, decoder: &mut VideoDecoder, from: i64, until: i64, size: (u32, u32)) -> anyhow::Result<Step> {
        let reaches = self.size == size
            && self.pictures.front().is_some_and(|(t, _)| *t <= from)
            && (self.eof || self.pictures.back().is_some_and(|(t, _)| *t > until));
        if !reaches {
            self.fill(decoder, from, until, size)?;
        }
        if let Some(after) = self.pictures.iter().position(|(t, _)| *t > until)
            && after + 1 < self.pictures.len()
        {
            self.pictures.truncate(after + 1);
            self.eof = false;
        }
        let covering = self.pictures.iter().rposition(|(t, _)| *t <= from).unwrap_or(0);
        let first = covering.max(self.pictures.len().saturating_sub(*BACKWARD_FRAMES.end() * 2));
        let base = self.pictures.get(first).map_or(from, |(t, _)| (*t).min(from));
        let mut frames = Vec::with_capacity(self.pictures.len() - first);
        for (t, picture) in self.pictures.range(first..) {
            frames.push(match picture {
                KeptPicture::Decoded(frame) => decoder.convert(frame, *t, size.0, size.1)?,
                KeptPicture::Converted(frame) => frame.clone(),
            });
        }
        Ok(Step::Piece { frames, base, eof: self.eof, detached: reaches && !self.eof })
    }

    /// Decodes from the keyframe before `from` to the frame after `until`, keeping the last pictures that fit.
    fn fill(&mut self, decoder: &mut VideoDecoder, from: i64, until: i64, size: (u32, u32)) -> anyhow::Result<()> {
        *self = Self { size, ..Self::default() };
        decoder.seek(from)?;
        let converted_bytes = size.0 as usize * size.1 as usize * if decoder.deep { 8 } else { 4 };
        let fit = (KEPT_BYTES / converted_bytes.max(1)) as i64 * decoder.frame_duration_us.max(1);
        let mut bytes = VecDeque::new();
        // Pictures that would not stay are not converted, except the last of them, which may cover `from`.
        let mut passed: Option<DecodedFrame> = None;
        while self.pictures.back().is_none_or(|(t, _)| *t <= until) {
            let next = decoder.next_frame()?;
            let ended = next.is_none();
            let keep = match next {
                Some((t, frame)) if converted_bytes < decoded_bytes(&frame) && t < from.min(until - fit) => {
                    passed = Some((t, frame));
                    continue;
                }
                next => [passed.take(), next],
            };
            for (t, frame) in keep.into_iter().flatten() {
                let decoded = decoded_bytes(&frame);
                bytes.push_back(decoded.min(converted_bytes));
                self.pictures.push_back((
                    t,
                    match converted_bytes < decoded {
                        true => KeptPicture::Converted(decoder.convert(&frame, t, size.0, size.1)?),
                        false => KeptPicture::Decoded(frame),
                    },
                ));
            }
            while bytes.iter().sum::<usize>() > KEPT_BYTES
                && (self.pictures.get(1).is_some_and(|(t, _)| *t <= from)
                    || self.pictures.len() > *BACKWARD_FRAMES.end() * 2)
            {
                bytes.pop_front();
                self.pictures.pop_front();
            }
            if ended {
                break;
            }
        }
        self.eof = decoder.is_eof();
        Ok(())
    }
}

/// Decodes from the frame covering `from` up to the frame after `until`, or to the end of the file, and converts
/// them. A file whose frame rate says less than it has keeps only the last frames, so memory stays bounded.
fn decode_piece(decoder: &mut VideoDecoder, from: i64, until: i64, size: (u32, u32)) -> anyhow::Result<Step> {
    decoder.seek(from)?;
    let [covering, next] = decoder.frame_covering(from, [None, None])?;
    let mut decoded: VecDeque<DecodedFrame> = [covering, next].into_iter().flatten().collect();
    while decoded.back().is_some_and(|(t, _)| *t <= until) {
        match decoder.next_frame()? {
            Some(frame) => decoded.push_back(frame),
            None => break,
        }
        if decoded.len() > *BACKWARD_FRAMES.end() * 2 {
            decoded.pop_front();
        }
    }
    let base = decoded.front().map_or(from, |(t, _)| (*t).min(from));
    let mut frames = Vec::with_capacity(decoded.len());
    for (t, frame) in &decoded {
        frames.push(decoder.convert(frame, *t, size.0, size.1)?);
    }
    Ok(Step::Piece { frames, base, eof: decoder.is_eof(), detached: false })
}

/// Seeks to the frame covering `want`, keeping any decoded successor.
/// Only those frames get converted, so seeking through a long GOP stays cheap.
fn seek_to(decoder: &mut VideoDecoder, want: i64, size: (u32, u32)) -> anyhow::Result<Step> {
    decoder.seek(want)?;
    let [covering, next] = decoder.frame_covering(want, [None, None])?;
    let eof = decoder.is_eof();
    let mut frames = Vec::with_capacity(2);
    for (t, frame) in [covering, next].into_iter().flatten() {
        frames.push(decoder.convert(&frame, t, size.0, size.1)?);
    }
    Ok(Step::Piece { frames, base: want, eof, detached: false })
}

/// Decodes on from where the decoder is up to the frame after `want`, converting only the frames that show: a piece
/// from the frame covering `want` on, or the next frame alone where the one decoded last covers it.
fn decode_on(decoder: &mut VideoDecoder, want: i64, size: (u32, u32)) -> anyhow::Result<Step> {
    let [covering, next] = decoder.frame_covering(want, [None, None])?;
    let next = next.map(|(t, frame)| decoder.convert(&frame, t, size.0, size.1)).transpose()?;
    let Some((base, frame)) = covering else { return Ok(Step::Next(next)) };
    let eof = next.is_none() && decoder.is_eof();
    let shown = decoder.convert(&frame, base, size.0, size.1)?;
    Ok(Step::Piece { frames: std::iter::once(shown).chain(next).collect(), base, eof, detached: false })
}

fn decode_next(decoder: &mut VideoDecoder, size: (u32, u32)) -> anyhow::Result<Step> {
    Ok(Step::Next(match decoder.next_frame()? {
        Some((t, f)) => Some(decoder.convert(&f, t, size.0, size.1)?),
        None => None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Pieces;

    const WANT_US: i64 = 9_000_000;
    const SIZE: (u32, u32) = (64, 64);

    fn until(what: &str, reached: impl Fn() -> bool) {
        let started = Instant::now();
        while !reached() {
            assert!(started.elapsed() < STALL * 2, "never happened: {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[derive(Default)]
    struct GateInsideSeek {
        reached: AtomicBool,
        open: AtomicBool,
    }

    fn held_worker(video: &std::path::Path) -> (VideoWorker, Arc<GateInsideSeek>) {
        let gate = Arc::new(GateInsideSeek::default());
        let (video, held) = (video.to_path_buf(), gate.clone());
        const PIECE_SOUGHT: i64 = 1;
        let piece = move |at| {
            if at == PIECE_SOUGHT {
                held.reached.store(true, Ordering::Relaxed);
                until("the gate opens", || held.open.load(Ordering::Acquire));
            }
            video.clone()
        };
        let pieces = Pieces::new(WANT_US, Box::new(piece));
        let worker = VideoWorker::start("held".into(), None, false, move || VideoDecoder::open_pieces(pieces, 0));
        (worker, gate)
    }

    fn get_and_once_asleep(
        worker: &mut VideoWorker,
        stop: &AtomicBool,
        then: impl FnOnce() + Send,
    ) -> Result<i64, Missed> {
        let shared = worker.shared.clone();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                until("the caller waits", || shared.state.lock().unwrap().unhurried);
                then();
            });
            let got = worker.get(WANT_US, SIZE, false, Some(Patience { stop, within: None }), false);
            got.map(|frame| frame.expect("a frame").t_us)
        })
    }

    #[test]
    fn waiting_through_a_long_seek_gives_way_to_stop_and_to_a_caller_that_asks_again() {
        let video = std::env::temp_dir().join(format!("nuzky-long-seek-{}.mp4", uuid::Uuid::new_v4()));
        let encoded = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=64x64:r=25:d=10", "-c:v", "libx264"])
            .args(["-preset", "ultrafast", "-threads", "2", "-g", "250", "-keyint_min", "250", "-sc_threshold", "0"])
            .arg(&video)
            .status();
        assert!(encoded.unwrap().success());

        let (mut worker, gate) = held_worker(&video);
        let stop = AtomicBool::new(false);
        let stopped = get_and_once_asleep(&mut worker, &stop, || {
            until("the decoder seeks", || gate.reached.load(Ordering::Relaxed));
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(stopped, Err(Missed::Stopped));

        stop.store(false, Ordering::Relaxed);
        let soon = Patience { stop: &stop, within: Some(Duration::from_millis(1)) };
        let pending = worker.get(WANT_US, SIZE, false, Some(soon), false);
        assert_eq!(pending.map(|_| ()), Err(Missed::Pending));

        let mut resumed = None;
        let frame = get_and_once_asleep(&mut worker, &stop, || {
            resumed = Some(Instant::now());
            gate.open.store(true, Ordering::Release);
        });
        assert_eq!((frame, worker.exact), (Ok(WANT_US), true));
        assert!(worker.last_used >= resumed.unwrap(), "a renderer would drop it as idle after a long wait");
        drop(worker);

        let (worker, gate) = held_worker(&video);
        {
            let mut state = worker.shared.state.lock().unwrap();
            (state.want_us, state.size) = (WANT_US, SIZE);
        }
        worker.shared.cv.notify_all();
        until("the decoder seeks", || gate.reached.load(Ordering::Relaxed));
        let activity = worker.activity.clone();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                until("the decoder is told to stop", || activity.abandon.load(Ordering::Relaxed));
                gate.open.store(true, Ordering::Release);
            });
            drop(worker);
        });
        until("the decoder ends", || Arc::strong_count(&activity) == 1);
        assert_eq!(activity.steps(), 0, "the decoder went on with its seek after it was let go");
        std::fs::remove_file(video).ok();
    }
}

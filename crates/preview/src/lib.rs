//! The preview thread: owns the GPU renderer, follows the audio clock while playing
//! and renders the exact frame when paused.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use nuzky_engine::export::frame_time_us;
use nuzky_engine::gpu::GpuFault;
use nuzky_engine::render::Simpler;
use nuzky_engine::{DecodeStalled, FramePending, Pending, Project, Renderer, Wait, Whole};
use pace::{Drawn, Pace, drawn_at};
use serde::Serialize;

pub use audio_out::{AudioOut, on_sound};

mod audio_out;
pub mod microphone;
mod pace;
pub const FLAG_PLAYING: u32 = 1;

pub trait FrameSink: Send + Sync + 'static {
    #[allow(clippy::too_many_arguments)]
    fn publish(&self, width: u32, height: u32, flags: u32, t_us: i64, due: Instant, generation: u32, rgba: &[u8]);
}

/// Longest preview side in pixels; keeps the socket well under its throughput limit.
const MAX_PREVIEW_SIDE: f32 = 1280.0;

pub enum Msg {
    Project(Arc<Project>),
    Seek(i64),
    Play,
    /// The preview's playback speed, below zero backwards; it plays at once. Not part of the project.
    PlayAt(f64),
    Pause,
    /// Available preview box in device pixels.
    Resize(u32, u32),
    /// The box of the preview window in device pixels while it is open; frames are drawn for the larger of the two.
    WindowBox(Option<(u32, u32)>),
    /// Draws the frame again, as something it reads from the cache was made.
    Redraw,
    /// Reads the fonts again and draws the frame, after the user added a font.
    Fonts,
    /// The share of the width, from the left, drawn without the clips' adjustments; `None` ends the comparison.
    Compare(Option<f32>),
    /// The clip drawn without its chroma key while its screen's colour is picked; `None` once it is.
    Unkeyed(Option<Whole>),
}

impl Msg {
    /// Whether the person waits for a new picture, so a preview without a renderer tries to start one again.
    fn asks_for_a_picture(&self) -> bool {
        matches!(self, Self::Project(_) | Self::Seek(_) | Self::Play | Self::PlayAt(_))
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transport {
    pub playing: bool,
    pub t_us: i64,
    /// The speed it plays at, below zero backwards; 1 when paused.
    pub rate: f64,
    /// Counts the changes of playing and position; frames carry it, so a frame drawn before a change can be told.
    pub generation: u32,
}

/// Where the preview thread reports playback and errors: the webview in the app.
pub trait Events: Send + 'static {
    fn transport(&self, transport: Transport);
    /// `None` once the preview renders again after an error.
    fn error(&self, error: Option<&str>);
    /// The plugin effects the preview now draws without, by name, whenever they change.
    fn effects_skipped(&self, _names: &[String]) {}
    /// The computer has a sound output, but it did not open, so playback is silent. Linux does not tell.
    fn sound_failed(&self) {}
}

impl Default for Transport {
    fn default() -> Self {
        Self { playing: false, t_us: 0, rate: 1.0, generation: 0 }
    }
}

/// Draws preview frames: the GPU renderer in the app.
trait Frames {
    fn frame(&mut self, project: &Project, t_us: i64, w: u32, h: u32, wait: Wait, playing: bool) -> Result<Vec<u8>>;
    /// The plugin effects the last frame was drawn without.
    fn skipped_effects(&self) -> &[String] {
        &[]
    }
    fn compare(&mut self, _split: Option<f32>) {}
    fn unkeyed(&mut self, _clip: Option<Whole>) {}
    fn reverse(&mut self, _reverse: bool) {}
    fn reload_fonts(&mut self) {}
    fn simpler(&mut self, _simpler: Option<Simpler>) {}
    /// What the last frame, which took `whole`, was made of.
    fn drawn(&self, whole: Duration) -> Drawn {
        Drawn { whole, gpu: Duration::ZERO, effects: Default::default(), three: false }
    }
}

impl Frames for Renderer {
    fn frame(&mut self, project: &Project, t_us: i64, w: u32, h: u32, wait: Wait, playing: bool) -> Result<Vec<u8>> {
        self.render(project, t_us, w, h, wait, playing)
    }

    fn skipped_effects(&self) -> &[String] {
        Renderer::skipped_effects(self)
    }

    fn compare(&mut self, split: Option<f32>) {
        self.set_compare(split);
    }

    fn unkeyed(&mut self, clip: Option<Whole>) {
        self.set_unkeyed(clip);
    }

    fn reload_fonts(&mut self) {
        Renderer::reload_fonts(self);
    }

    fn reverse(&mut self, reverse: bool) {
        self.set_reverse(reverse);
    }

    fn simpler(&mut self, simpler: Option<Simpler>) {
        self.set_simpler(simpler);
    }

    fn drawn(&self, whole: Duration) -> Drawn {
        let (effects, three) = self.drew();
        Drawn { whole, gpu: self.drawing(), effects, three }
    }
}

pub struct Engine {
    tx: Sender<Msg>,
    pub transport: Arc<Mutex<Transport>>,
    /// Why the preview is unavailable; kept for a UI that subscribes after the event.
    pub error: Arc<Mutex<Option<String>>>,
    /// Silences playback on this computer only; the project and the export keep their sound.
    pub muted: Arc<AtomicBool>,
}

impl Engine {
    pub fn start(
        events: impl Events,
        server: Arc<dyn FrameSink>,
        project: Arc<Project>,
        cache_dir: PathBuf,
        renderer: impl Fn() -> Result<Renderer> + Send + 'static,
    ) -> Self {
        Self::start_with(events, server, project, cache_dir, renderer)
    }

    fn start_with<F: Frames>(
        events: impl Events,
        server: Arc<dyn FrameSink>,
        project: Arc<Project>,
        cache_dir: PathBuf,
        renderer: impl Fn() -> Result<F> + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let transport = Arc::new(Mutex::new(Transport::default()));
        let error = Arc::new(Mutex::new(None));
        let muted = Arc::new(AtomicBool::new(false));
        let (t, e, m) = (transport.clone(), error.clone(), muted.clone());
        std::thread::Builder::new()
            .name("preview-engine".into())
            .spawn(move || run(rx, events, server, project, cache_dir, t, e, m, renderer))
            .expect("spawn preview engine");
        Self { tx, transport, error, muted }
    }

    pub fn send(&self, msg: Msg) {
        self.tx.send(msg).ok();
    }
}

pub fn renderer(cache_dir: PathBuf) -> impl Fn() -> Result<Renderer> + Send + 'static {
    move || {
        let mut renderer = Renderer::for_preview()?;
        log::info!("Preview renderer on {}", renderer.adapter_name());
        renderer.use_proxies(cache_dir.clone());
        // Clips with a background show as recorded until their person outline is made.
        renderer.use_mattes(cache_dir.clone(), Pending::Original);
        // A plugin effect that holds the GPU longer is dropped, so the preview keeps going.
        renderer.set_gpu_timeout(Duration::from_secs(2));
        Ok(renderer)
    }
}

fn preview_size(project: &Project, box_w: u32, box_h: u32) -> (u32, u32) {
    let (cw, ch) = (project.canvas.width as f32, project.canvas.height as f32);
    let scale = (box_w as f32 / cw).min(box_h as f32 / ch).min(MAX_PREVIEW_SIDE / cw.max(ch));
    let even = |v: f32| ((v.round() as u32).max(32)) & !1;
    (even(cw * scale), even(ch * scale))
}

/// One frame serves the editor's preview and the preview window, so it is drawn for the larger of them.
fn render_size(project: &Project, editor: (u32, u32), window: Option<(u32, u32)>) -> (u32, u32) {
    let own = preview_size(project, editor.0, editor.1);
    window.map(|(w, h)| preview_size(project, w, h)).filter(|other| other.0 > own.0).unwrap_or(own)
}

struct State {
    project: Arc<Project>,
    shared_project: Arc<Mutex<Arc<Project>>>,
    t_us: i64,
    box_size: (u32, u32),
    window_box: Option<(u32, u32)>,
    audio: Option<AudioOut>,
    /// When playback last went on with another output, after the device it played on was lost.
    reopened: Option<Instant>,
    dirty: bool,
    /// The last paused frame was still decoding, so it is asked for again.
    decoding: bool,
    compare: Option<f32>,
    unkeyed: Option<Whole>,
    /// The timeline time of the last frame drawn while playing, which may be ahead of the sound.
    drawn: Option<i64>,
    /// Microseconds since `PACE_START` minus the sound's time over the speed, smoothed over the frames drawn while
    /// playing.
    pace: Option<f64>,
    /// When a paused picture drawn simply is drawn whole, unless something changes before.
    whole_at: Option<Instant>,
    generation: u32,
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown")
}

/// What the preview says in place of the picture: why it cannot draw it and what to do.
fn failure(error: &anyhow::Error) -> String {
    if let Some(stalled) = error.downcast_ref::<DecodeStalled>() {
        return stalled.to_string();
    }
    let why = match error.is::<GpuFault>() {
        true => "The graphics card fails to draw the picture. Update the graphics driver".to_owned(),
        false => format!("{error:#}"),
    };
    format!("{}. Nuzky tries again when you move the playhead or change the project.", why.trim_end_matches('.'))
}

#[allow(clippy::too_many_arguments)]
fn run<F: Frames>(
    rx: Receiver<Msg>,
    events: impl Events,
    server: Arc<dyn FrameSink>,
    project: Arc<Project>,
    cache_dir: PathBuf,
    transport: Arc<Mutex<Transport>>,
    error: Arc<Mutex<Option<String>>>,
    muted: Arc<AtomicBool>,
    make_renderer: impl Fn() -> Result<F>,
) {
    let report = |message: Option<String>| {
        *error.lock().unwrap() = message.clone();
        events.error(message.as_deref());
    };
    let open_renderer = || {
        let made = catch_unwind(AssertUnwindSafe(&make_renderer));
        made.unwrap_or_else(|panic| Err(anyhow!("Starting the preview failed ({})", panic_message(&*panic))))
            .inspect_err(|e| {
                log::error!("Preview renderer failed: {e:#}");
                report(Some(failure(e)));
            })
            .ok()
    };
    let mut renderer = open_renderer();
    // Frames in a row that failed to draw.
    let mut failed = 0;
    let mut skipped: Vec<String> = Vec::new();
    let mut sound_failed = false;
    let mut detail = Pace::default();
    let mut three = false;
    let mut st = State {
        shared_project: Arc::new(Mutex::new(project.clone())),
        project,
        t_us: 0,
        box_size: (540, 960),
        window_box: None,
        audio: None,
        reopened: None,
        dirty: true,
        decoding: false,
        compare: None,
        unkeyed: None,
        drawn: None,
        pace: None,
        whole_at: None,
        generation: 0,
    };

    let emit = |st: &State| {
        let tr = Transport {
            playing: st.audio.is_some(),
            t_us: st.t_us,
            rate: st.audio.as_ref().map_or(1.0, AudioOut::rate),
            generation: st.generation,
        };
        *transport.lock().unwrap() = tr;
        events.transport(tr);
    };

    loop {
        // While playing, wake up to draw the next frame a little before it is due; otherwise sleep until a message.
        let msg = if let Some(audio) = &st.audio {
            let wait = match next_frame(&st, audio) {
                Some((_, due)) => until(due, audio).saturating_sub(AHEAD).min(Duration::from_millis(50)),
                None => Duration::from_millis(4),
            };
            match rx.recv_timeout(wait) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else if st.decoding {
            // The last frame was still decoding: take what came meanwhile and ask for it again.
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        } else if let Some(at) = st.whole_at {
            match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        };

        let mut pending = msg.into_iter().collect::<Vec<_>>();
        pending.extend(rx.try_iter());
        if renderer.is_none() && pending.iter().any(Msg::asks_for_a_picture) {
            renderer = open_renderer();
        }
        // A panic must not end the preview: one bad frame or project would otherwise need a restart.
        let step = catch_unwind(AssertUnwindSafe(|| {
            let mut state_changed = false;
            for m in pending {
                match m {
                    Msg::Project(p) => {
                        *st.shared_project.lock().unwrap() = p.clone();
                        st.project = p;
                        st.dirty = true;
                    }
                    Msg::Seek(t) => {
                        st.t_us = t.clamp(0, st.project.duration_us().max(0));
                        if let Some(rate) = st.audio.as_ref().map(AudioOut::rate) {
                            st.audio = Some(AudioOut::start(
                                st.shared_project.clone(),
                                st.t_us,
                                rate,
                                cache_dir.clone(),
                                muted.clone(),
                            ));
                        }
                        st.dirty = true;
                        state_changed = true;
                    }
                    Msg::Play | Msg::PlayAt(_) if renderer.is_none() => {}
                    Msg::Play if st.audio.is_none() => {
                        state_changed |= play(&mut st, 1.0, &cache_dir, &muted);
                    }
                    Msg::Play => {
                        if let Some(a) = st.audio.take_if(|a| a.rate() != 1.0) {
                            st.t_us = a.now_us().clamp(0, st.project.duration_us().max(0));
                            play(&mut st, 1.0, &cache_dir, &muted);
                            st.dirty = true;
                            state_changed = true;
                        }
                    }
                    Msg::PlayAt(rate) => {
                        let rate = if rate.is_finite() { rate.clamp(-MAX_RATE, MAX_RATE) } else { 1.0 };
                        if rate.abs() < MIN_RATE {
                            continue;
                        }
                        if let Some(a) = st.audio.take() {
                            st.t_us = a.now_us().clamp(0, st.project.duration_us().max(0));
                        }
                        play(&mut st, rate, &cache_dir, &muted);
                        st.dirty = true;
                        state_changed = true;
                    }
                    Msg::Pause => {
                        if let Some(a) = st.audio.take() {
                            st.t_us = a.now_us().clamp(0, st.project.duration_us().max(0));
                            st.dirty = true;
                            state_changed = true;
                        }
                    }
                    Msg::Resize(w, h) => {
                        st.box_size = (w.max(32), h.max(32));
                        st.dirty = true;
                    }
                    Msg::WindowBox(size) => {
                        st.window_box = size.map(|(w, h)| (w.max(32), h.max(32)));
                        st.dirty = true;
                    }
                    Msg::Redraw => st.dirty = true,
                    Msg::Fonts => {
                        if let Some(renderer) = &mut renderer {
                            renderer.reload_fonts();
                        }
                        st.dirty = true;
                    }
                    Msg::Compare(split) => {
                        st.compare = split;
                        st.dirty = true;
                    }
                    Msg::Unkeyed(clip) => {
                        st.unkeyed = clip;
                        st.dirty = true;
                    }
                }
            }

            if let Some(lost) = st.audio.take_if(|audio| audio.lost()) {
                st.t_us = lost.now_us().clamp(0, st.project.duration_us().max(0));
                // A device lost again at once has nothing to play on, so playback pauses instead of trying for ever.
                if st.reopened.replace(Instant::now()).is_none_or(|at| at.elapsed() > REOPEN_AFTER) {
                    play(&mut st, lost.rate(), &cache_dir, &muted);
                }
                st.dirty = true;
                state_changed = true;
            }
            let sound_fails = st.audio.as_ref().map_or(sound_failed, AudioOut::failed);
            if sound_fails && !sound_failed {
                events.sound_failed();
            }
            sound_failed = sound_fails;
            if let Some(audio) = &st.audio {
                let end = st.project.duration_us();
                let now = audio.now_us();
                let backward = audio.rate() < 0.0;
                if if backward { now <= 0 } else { now >= end } {
                    st.audio = None;
                    st.t_us = now.clamp(0, end);
                    st.dirty = true;
                    state_changed = true;
                } else {
                    st.t_us = now;
                }
            }
            if state_changed {
                st.generation = st.generation.wrapping_add(1);
                (st.drawn, st.pace) = (None, None);
                if st.audio.is_some() {
                    detail.plays(three);
                }
                emit(&st);
            }
            let Some(renderer) = &mut renderer else { return };
            renderer.reverse(st.audio.as_ref().is_some_and(|a| a.rate() < 0.0));

            let playing = st.audio.is_some();
            // Playing draws each frame once, ahead of its time, and the webview shows it when it is due.
            let ahead = match &st.audio {
                Some(audio) => match next_frame(&st, audio) {
                    Some(next) if until(next.1, audio) <= AHEAD => Some(next),
                    _ => return,
                },
                None => None,
            };
            let due = match (ahead, &st.audio) {
                (Some((_, due_us)), Some(audio)) => due_at(&mut st.pace, audio, due_us),
                _ => Instant::now(),
            };
            let settled = !playing && !st.dirty && st.whole_at.is_some_and(|at| at <= Instant::now());
            if playing || st.dirty || settled {
                let level = if settled { 0 } else { detail.level(playing) };
                let stage = st.unkeyed.as_ref().filter(|_| !playing).and_then(|whole| whole.stage(&st.project));
                let drawn = stage.as_ref().unwrap_or(&st.project);
                let whole = render_size(drawn, st.box_size, st.window_box);
                let ((w, h), simpler) = drawn_at(level, whole);
                let t_us = ahead.map_or(st.t_us, |(t, _)| t);
                if playing {
                    st.drawn = Some(t_us);
                }
                let wait = if playing { Wait::Ready } else { Wait::Within(PATIENCE) };
                let started = Instant::now();
                st.decoding = false;
                renderer.compare(st.compare);
                renderer.unkeyed(st.unkeyed.clone());
                renderer.simpler(simpler);
                st.whole_at = None;
                match renderer.frame(drawn, last_frame_at_end(&st.project, t_us), w, h, wait, playing) {
                    Ok(rgba) => {
                        let flags = if playing { FLAG_PLAYING } else { 0 };
                        server.publish(w, h, flags, t_us, due, st.generation, &rgba);
                        if renderer.skipped_effects() != skipped.as_slice() {
                            skipped = renderer.skipped_effects().to_vec();
                            events.effects_skipped(&skipped);
                        }
                        if error.lock().unwrap().is_some() {
                            report(None);
                        }
                        let took = started.elapsed();
                        if took > Duration::from_millis(40) {
                            log::debug!("Slow preview frame: {took:?}");
                        }
                        let drawn = renderer.drawn(took);
                        three = drawn.three;
                        if let Some(audio) = &st.audio {
                            let frame = Duration::from_micros(st.project.frame_duration_us() as u64);
                            detail.played(drawn, frame.div_f64(audio.rate().abs().max(1.0)));
                        } else {
                            detail.stood(drawn, level);
                            st.whole_at = (level > 0).then(|| Instant::now() + SETTLED);
                        }
                        st.dirty = false;
                        failed = 0;
                    }
                    // The picture shown stays until the frame is decoded; the next turn asks for it again.
                    Err(e) if e.is::<FramePending>() => (st.decoding, st.dirty) = (true, true),
                    Err(e) => {
                        log::error!("Preview render failed: {e:#}");
                        failed += 1;
                        // A frame may fail once, as when the GPU was lost; the next one says whether it lasts.
                        let lasts = failed > 1 || e.is::<DecodeStalled>();
                        if lasts {
                            let why = Some(failure(&e));
                            if *error.lock().unwrap() != why {
                                report(why);
                            }
                        }
                        st.dirty = !lasts;
                        st.decoding = !lasts && !playing;
                    }
                }
            }
        }));
        if let Err(panic) = step {
            let reason = panic_message(&*panic);
            log::error!("Preview panicked: {reason}");
            report(Some(format!("Rendering failed ({reason}). Change the project or move the playhead to try again.")));
            // The renderer may have stopped half way through a frame, so the next one starts fresh.
            // Playback stops and nothing renders until the next message, so a bad frame cannot loop.
            let broken = renderer;
            catch_unwind(AssertUnwindSafe(move || drop(broken))).ok();
            renderer = open_renderer();
            st.audio = None;
            (st.dirty, st.decoding, st.whole_at) = (false, false, None);
            emit(&st);
        }
    }
}

/// How long before a frame is due the preview draws it while playing: longer than drawing a frame usually takes, so it
/// reaches the webview in time, and not much longer, so an edit or a seek shows soon.
const AHEAD: Duration = Duration::from_millis(40);

/// The next frame to draw while playing and when the sound reaches it, both in timeline time: the frame after the last
/// one drawn, or the frame at the sound's time when that one is due already or nothing was drawn yet. `None` while the
/// sound has not started moving after the first frame, and backwards after the first frame of the timeline.
fn next_frame(st: &State, audio: &AudioOut) -> Option<(i64, i64)> {
    let now = audio.now_us();
    let Some(drawn) = st.drawn else { return Some((now, now)) };
    if !audio.moving() {
        return None;
    }
    let (t, due) = frame_after(drawn, st.project.canvas.fps, audio.rate() > 0.0)?;
    Some(if (due - now) as f64 * audio.rate().signum() < 0.0 { (now, now) } else { (t, due) })
}

/// The frame after the one at `t_us`, or before it backwards, at `fps`, and when it is due. Frames are drawn at the
/// times export draws them, so the preview shows the same pictures. Backwards the frame before is due as soon as the
/// sound leaves the start of the one at `t_us`. `None` backwards from the first frame.
fn frame_after(t_us: i64, fps: u32, forward: bool) -> Option<(i64, i64)> {
    let fps = fps.max(1);
    let at = |index: i64| frame_time_us(index as u64, fps);
    let index = ((2 * t_us + 1) * i64::from(fps) - 1).div_euclid(2_000_000);
    match forward {
        true => Some((at(index + 1), at(index + 1))),
        false if index > 0 => Some((at(index - 1), at(index))),
        false => None,
    }
}

/// How long until the sound reaches timeline time `t_us`.
fn until(t_us: i64, audio: &AudioOut) -> Duration {
    Duration::from_micros(((t_us - audio.now_us()) as f64 / audio.rate()).max(0.0) as u64)
}

static PACE_START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);

/// When the sound reaches timeline time `t_us`. The sound's clock moves in steps of its buffers and, on a busy
/// computer, now and then runs a buffer ahead for a moment, which would show a frame a refresh early; smoothed over the
/// last frames, it follows only lasting changes, and at once one larger than a frame or two, as when the sound
/// stalled.
fn due_at(pace: &mut Option<f64>, audio: &AudioOut, t_us: i64) -> Instant {
    let offset = PACE_START.elapsed().as_micros() as f64 - audio.now_us() as f64 / audio.rate();
    let smooth = match *pace {
        Some(was) if (offset - was).abs() < 40_000.0 => was + (offset - was) * 0.05,
        _ => offset,
    };
    *pace = Some(smooth);
    *PACE_START + Duration::from_micros((t_us as f64 / audio.rate() + smooth).max(0.0) as u64)
}

/// How long a paused frame waits for its video before the preview handles what came meanwhile and waits again.
const PATIENCE: Duration = Duration::from_millis(500);

/// How long nothing changes before a paused picture drawn simply is drawn whole: longer than between the steps of a
/// dragged slider or playhead, so a slow graphics card is free for the next one.
const SETTLED: Duration = Duration::from_millis(150);

const REOPEN_AFTER: Duration = Duration::from_secs(2);

/// The preview's playback speed stays within these, as faster sound cannot be followed and slower barely moves.
const MAX_RATE: f64 = 4.0;
const MIN_RATE: f64 = 0.25;

/// Starts playback at `rate` from the playhead, from the start when forwards at the end, from the end when
/// backwards at the start. Returns whether it plays.
fn play(st: &mut State, rate: f64, cache_dir: &std::path::Path, muted: &Arc<AtomicBool>) -> bool {
    let end = st.project.duration_us();
    if end <= 0 {
        return false;
    }
    let frame = st.project.frame_duration_us() as i64;
    if rate > 0.0 && st.t_us >= end - frame {
        st.t_us = 0;
    } else if rate < 0.0 && st.t_us <= frame {
        st.t_us = end;
    }
    st.audio = Some(AudioOut::start(st.shared_project.clone(), st.t_us, rate, cache_dir.to_path_buf(), muted.clone()));
    true
}

/// The playhead may rest on the very end, where no clip plays; the preview then keeps the last frame.
pub fn last_frame_at_end(project: &Project, t_us: i64) -> i64 {
    let end = project.duration_us();
    if end > 0 && t_us >= end { end - 1 } else { t_us }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Recorder(Arc<Mutex<Vec<Option<String>>>>);

    impl Events for Recorder {
        fn transport(&self, _: Transport) {}

        fn error(&self, error: Option<&str>) {
            self.0.lock().unwrap().push(error.map(str::to_owned));
        }
    }

    /// Panics on one project, like a renderer bug that a particular project triggers.
    struct Fake;

    impl Frames for Fake {
        fn frame(&mut self, project: &Project, _: i64, w: u32, h: u32, _: Wait, _: bool) -> Result<Vec<u8>> {
            assert_ne!(project.name, "broken", "bad project");
            Ok(vec![0; (w * h * 4) as usize])
        }
    }

    #[test]
    fn playing_draws_every_frame_at_the_time_export_draws_it_both_ways() {
        for fps in [24, 25, 30, 60] {
            let mut index = 0;
            while let Some((t, due)) =
                frame_after(frame_time_us(index, fps), fps, true).filter(|(t, _)| *t < 10_000_000)
            {
                index += 1;
                assert_eq!((t, due), (frame_time_us(index, fps), t), "{fps} fps forwards to frame {index}");
            }
            assert_eq!(index, 10 * fps as u64 - 1);
            while let Some((t, due)) = frame_after(frame_time_us(index, fps), fps, false) {
                assert_eq!(
                    (t, due),
                    (frame_time_us(index - 1, fps), frame_time_us(index, fps)),
                    "{fps} fps back from {index}"
                );
                index -= 1;
            }
            assert_eq!(index, 0, "{fps} fps backwards stops at the first frame");
        }
    }

    struct NoopSink;

    impl FrameSink for NoopSink {
        fn publish(&self, _: u32, _: u32, _: u32, _: i64, _: Instant, _: u32, _: &[u8]) {}
    }

    /// Waits until the preview has said `count` things about errors and a moment longer, for one too many.
    fn said(events: &Mutex<Vec<Option<String>>>, count: usize) -> Vec<Option<String>> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while events.lock().unwrap().len() < count {
            assert!(Instant::now() < deadline, "events: {:?}", events.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100));
        events.lock().unwrap().clone()
    }

    #[test]
    fn a_preview_that_could_not_start_starts_again_when_the_playhead_moves() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let working = Arc::new(AtomicBool::new(false));
        let works = working.clone();
        let engine = Engine::start_with(
            Recorder(events.clone()),
            Arc::new(NoopSink),
            Arc::new(Project::new("project")),
            std::env::temp_dir(),
            move || if works.load(Ordering::SeqCst) { Ok(Fake) } else { Err(anyhow!("Update the graphics driver.")) },
        );
        let first = said(&events, 1);
        assert!(first[0].as_deref().is_some_and(|e| e.starts_with("Update the graphics driver. Nuzky tries again")));
        engine.send(Msg::Seek(0));
        assert_eq!(said(&events, 2).len(), 2, "one try for each time the playhead moves");
        working.store(true, Ordering::SeqCst);
        engine.send(Msg::Resize(64, 64));
        assert_eq!(said(&events, 2).len(), 2, "a new size does not ask for a try");
        engine.send(Msg::Seek(0));
        assert_eq!(said(&events, 3).last(), Some(&None));
        assert!(engine.error.lock().unwrap().is_none());
    }

    /// Takes 200 ms to draw a whole frame of 540 × 960, less with fewer pixels, as a weak graphics card does.
    #[derive(Default)]
    struct Slow(Duration);

    impl Frames for Slow {
        fn frame(&mut self, _: &Project, _: i64, w: u32, h: u32, _: Wait, _: bool) -> Result<Vec<u8>> {
            self.0 = Duration::from_millis(200).mul_f32((w * h) as f32 / (540.0 * 960.0));
            std::thread::sleep(self.0);
            Ok(vec![0; (w * h * 4) as usize])
        }

        fn drawn(&self, whole: Duration) -> Drawn {
            Drawn { whole, gpu: self.0, effects: Default::default(), three: false }
        }
    }

    /// The height of each frame shown, whether it played and when it came.
    #[derive(Default)]
    struct Heights(Mutex<Vec<(u32, bool, Instant)>>);

    impl FrameSink for Heights {
        fn publish(&self, _: u32, height: u32, flags: u32, _: i64, _: Instant, _: u32, _: &[u8]) {
            self.0.lock().unwrap().push((height, flags & FLAG_PLAYING != 0, Instant::now()));
        }
    }

    #[test]
    fn a_slow_card_plays_simpler_frames_answers_edits_at_once_and_shows_the_whole_picture_when_it_rests() {
        let shown = Arc::new(Heights::default());
        let mut project = Project::new("project");
        (project.canvas.width, project.canvas.height) = (1080, 1920);
        project.tracks[0].clips.push(nuzky_engine::model::Clip::new(
            "clip".into(),
            0,
            60_000_000,
            nuzky_engine::model::ClipContent::Adjustment { adjust: Default::default(), lut: Default::default() },
        ));
        let project = Arc::new(project);
        let engine =
            Engine::start_with(Recorder(Arc::default()), shown.clone(), project.clone(), std::env::temp_dir(), || {
                Ok(Slow::default())
            });
        let rests = || {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !matches!(shown.0.lock().unwrap().last(), Some((960, false, at)) if at.elapsed() > Duration::from_millis(400))
            {
                assert!(Instant::now() < deadline, "the picture at rest is not whole");
                std::thread::sleep(Duration::from_millis(10));
            }
            shown.0.lock().unwrap().drain(..).collect::<Vec<_>>()
        };
        engine.send(Msg::Redraw);
        rests();
        engine.muted.store(true, std::sync::atomic::Ordering::Relaxed);
        engine.send(Msg::Play);
        // Counted in frames, not in time: a busy computer's sleeps last longer, and so does each frame.
        let shows = |simpler: usize| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while shown.0.lock().unwrap().iter().filter(|(height, ..)| *height < 960).count() < simpler {
                assert!(
                    Instant::now() < deadline,
                    "{simpler} simpler frames did not come: {:?}",
                    shown.0.lock().unwrap()
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        shows(8);
        engine.send(Msg::Pause);
        let played = rests().into_iter().filter(|(_, playing, _)| *playing).collect::<Vec<_>>();
        assert!(played.last().unwrap().0 < 960, "the last frame played whole");

        for answered in 1..=5 {
            engine.send(Msg::Project(project.clone()));
            shows(answered);
        }
        assert!(rests()[0].0 < 960, "the first edit waited for a whole frame");
    }

    /// Fails to draw as many frames as it is told to.
    struct Failing(Arc<AtomicUsize>);

    impl Frames for Failing {
        fn frame(&mut self, _: &Project, _: i64, w: u32, h: u32, _: Wait, _: bool) -> Result<Vec<u8>> {
            if self.0.load(Ordering::SeqCst) == 0 {
                return Ok(vec![0; (w * h * 4) as usize]);
            }
            self.0.fetch_sub(1, Ordering::SeqCst);
            Err(GpuFault::Lost("removed".into()).into())
        }
    }

    #[test]
    fn a_picture_that_keeps_failing_is_reported_and_one_failure_is_not() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let failures = Arc::new(AtomicUsize::new(1));
        let left = failures.clone();
        let engine = Engine::start_with(
            Recorder(events.clone()),
            Arc::new(NoopSink),
            Arc::new(Project::new("project")),
            std::env::temp_dir(),
            move || Ok(Failing(left.clone())),
        );
        engine.send(Msg::Seek(0));
        assert_eq!(said(&events, 0), [], "drawn at the second try");
        failures.store(1000, Ordering::SeqCst);
        engine.send(Msg::Seek(0));
        let lasting = said(&events, 1);
        assert_eq!(lasting.len(), 1);
        assert!(lasting[0].as_deref().is_some_and(|e| e.contains("Update the graphics driver. Nuzky")), "{lasting:?}");
        assert_eq!(failures.load(Ordering::SeqCst), 998, "a frame that fails is tried twice, not in a loop");
        failures.store(0, Ordering::SeqCst);
        engine.send(Msg::Seek(0));
        assert_eq!(said(&events, 2).last(), Some(&None));
    }

    #[test]
    fn a_panic_is_reported_and_the_preview_renders_the_next_project() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let made = Arc::new(AtomicUsize::new(0));
        let counter = made.clone();
        let engine = Engine::start_with(
            Recorder(events.clone()),
            Arc::new(NoopSink),
            Arc::new(Project::new("broken")),
            std::env::temp_dir(),
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(Fake)
            },
        );
        let wait_for = |count: usize| said(&events, count);
        engine.send(Msg::Resize(64, 64));
        let first = wait_for(1);
        assert_eq!(first.len(), 1, "a broken frame is tried once, not in a loop");
        assert!(first[0].as_deref().is_some_and(|e| e.contains("bad project")), "{first:?}");
        assert!(engine.error.lock().unwrap().is_some());
        // Later commands are still handled: the same project fails again, a fixed one renders.
        engine.send(Msg::Seek(0));
        assert_eq!(wait_for(2).len(), 2);
        engine.send(Msg::Project(Arc::new(Project::new("fixed"))));
        assert_eq!(wait_for(3).last(), Some(&None));
        assert!(engine.error.lock().unwrap().is_none());
        assert_eq!(made.load(Ordering::SeqCst), 3, "each panic starts a fresh renderer");
    }
}

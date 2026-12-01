//! The preview: draws the frame at the playhead, and while playing each frame when the sound reaches it, as the
//! desktop preview does (`src-tauri/src/engine.rs`). It also counts what the measurements need.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use nuzky_engine::Project;
use nuzky_engine::export::frame_time_us;
use nuzky_engine::render::{FramePending, Renderer, Wait};
use serde_json::{Value, json};

use crate::audio_out::AudioOut;
use crate::emit;

const MAX_SIDE: f32 = 1280.0;
const AHEAD: Duration = Duration::from_millis(40);
const PATIENCE: Duration = Duration::from_millis(500);

pub enum Msg {
    Project(Arc<Project>),
    View(u32, u32),
    Play,
    Pause,
    Seek(i64),
    Stats(bool, Sender<Value>),
}

pub struct Player {
    tx: Sender<Msg>,
}

impl Player {
    pub fn start(project: Arc<Project>, cache: PathBuf) -> Self {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("preview".into()).spawn(move || run(rx, project, cache)).ok();
        Self { tx }
    }

    pub fn send(&self, msg: Msg) -> Result<Value> {
        self.tx.send(msg).map_err(|_| anyhow!("The preview stopped"))?;
        Ok(Value::Null)
    }

    pub fn stats(&self, reset: bool) -> Result<Value> {
        let (tx, rx) = channel();
        self.send(Msg::Stats(reset, tx))?;
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| anyhow!("The preview did not answer"))
    }
}

#[derive(Default)]
struct Stats {
    drawn: u64,
    late: u64,
    dropped: u64,
    playing_for: Duration,
    render_ms: Vec<f32>,
    seek_ms: Vec<f32>,
}

impl Stats {
    fn value(&self) -> Value {
        let quantile = |values: &[f32], q: f32| {
            let mut sorted = values.to_vec();
            sorted.sort_by(f32::total_cmp);
            sorted.get(((sorted.len() as f32 - 1.0) * q).round() as usize).copied()
        };
        json!({
            "drawn": self.drawn, "late": self.late, "dropped": self.dropped,
            "fps": self.drawn as f64 / self.playing_for.as_secs_f64().max(1e-6),
            "playingSeconds": self.playing_for.as_secs_f64(),
            "renderMsMedian": quantile(&self.render_ms, 0.5), "renderMsP95": quantile(&self.render_ms, 0.95),
            "seeks": self.seek_ms.len(), "seekMsMedian": quantile(&self.seek_ms, 0.5),
            "seekMsP95": quantile(&self.seek_ms, 0.95),
        })
    }
}

fn preview_size(project: &Project, (box_w, box_h): (u32, u32)) -> (u32, u32) {
    let (cw, ch) = (project.canvas.width as f32, project.canvas.height as f32);
    let scale = (box_w as f32 / cw).min(box_h as f32 / ch).min(MAX_SIDE / cw.max(ch));
    let even = |v: f32| ((v.round() as u32).max(32)) & !1;
    (even(cw * scale), even(ch * scale))
}

fn run(rx: Receiver<Msg>, project: Arc<Project>, cache: PathBuf) {
    let mut renderer = match Renderer::new() {
        Ok(renderer) => renderer,
        Err(error) => {
            log::error!("Preview renderer: {error:#}");
            return emit("error", &json!({ "message": format!("Preview: {error:#}") }), &[]);
        }
    };
    renderer.set_gpu_timeout(Duration::from_secs(2));
    let shared = Arc::new(Mutex::new(project.clone()));
    let muted = Arc::new(AtomicBool::new(false));
    let (mut project, mut t_us, mut view) = (project, 0i64, (540u32, 960u32));
    let mut audio: Option<AudioOut> = None;
    let (mut dirty, mut decoding, mut drawn) = (true, false, None::<i64>);
    let mut seek_from: Option<Instant> = None;
    let mut play_from: Option<Instant> = None;
    let mut stats = Stats::default();
    let transport = |playing: bool, t_us: i64| emit("transport", &json!({ "playing": playing, "tUs": t_us }), &[]);
    loop {
        let msg = if let Some(audio) = &audio {
            let wait = match next_frame(&project, drawn, audio) {
                Some((_, due)) => until(due, audio).saturating_sub(AHEAD).min(Duration::from_millis(50)),
                None => Duration::from_millis(4),
            };
            match rx.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else if decoding || dirty {
            match rx.try_recv() {
                Ok(msg) => Some(msg),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(msg) => Some(msg),
                Err(_) => return,
            }
        };
        let end = project.duration_us().max(0);
        for msg in msg.into_iter().chain(rx.try_iter()) {
            match msg {
                Msg::Project(p) => {
                    *shared.lock().unwrap() = p.clone();
                    project = p;
                    dirty = true;
                }
                Msg::View(w, h) => {
                    view = (w.max(32), h.max(32));
                    dirty = true;
                }
                Msg::Seek(t) => {
                    t_us = t.clamp(0, end);
                    if audio.is_some() {
                        audio = Some(AudioOut::start(shared.clone(), t_us, 1.0, cache.clone(), muted.clone()));
                        drawn = None;
                    }
                    seek_from.get_or_insert_with(Instant::now);
                    dirty = true;
                }
                Msg::Play if audio.is_none() && end > 0 => {
                    if t_us >= end - project.frame_duration_us() as i64 {
                        t_us = 0;
                    }
                    audio = Some(AudioOut::start(shared.clone(), t_us, 1.0, cache.clone(), muted.clone()));
                    (drawn, play_from) = (None, Some(Instant::now()));
                    transport(true, t_us);
                }
                Msg::Play => {}
                Msg::Pause => {
                    if let Some(a) = audio.take() {
                        t_us = a.now_us().clamp(0, end);
                        dirty = true;
                        transport(false, t_us);
                    }
                }
                Msg::Stats(reset, tx) => {
                    if let Some(from) = play_from.take() {
                        stats.playing_for += from.elapsed();
                        play_from = audio.as_ref().map(|_| Instant::now());
                    }
                    tx.send(stats.value()).ok();
                    if reset {
                        stats = Stats::default();
                    }
                }
            }
        }
        if let Some(a) = &audio {
            let now = a.now_us();
            if now >= end {
                audio = None;
                (t_us, dirty) = (end, true);
                if let Some(from) = play_from.take() {
                    stats.playing_for += from.elapsed();
                }
                transport(false, t_us);
            } else {
                t_us = now;
            }
        }
        let (w, h) = preview_size(&project, view);
        if let Some(a) = &audio {
            let Some((t, due)) = next_frame(&project, drawn, a) else { continue };
            if until(due, a) > AHEAD {
                continue;
            }
            if let Some(last) = drawn {
                let frame = project.frame_duration_us() as i64;
                stats.dropped += ((t - last) / frame.max(1) - 1).max(0) as u64;
            }
            drawn = Some(t);
            let started = Instant::now();
            match renderer.render(&project, t.min(end - 1).max(0), w, h, Wait::Ready, true) {
                Ok(rgba) => {
                    stats.render_ms.push(started.elapsed().as_secs_f32() * 1000.0);
                    let wait = until(due, a);
                    if wait.is_zero() {
                        stats.late += 1;
                    }
                    std::thread::sleep(wait);
                    stats.drawn += 1;
                    emit("frame", &json!({ "width": w, "height": h, "tUs": t, "playing": true }), &rgba);
                }
                Err(error) => log::error!("Preview frame failed: {error:#}"),
            }
        } else if dirty || decoding {
            decoding = false;
            let at = if t_us >= end { (end - 1).max(0) } else { t_us };
            match renderer.render(&project, at, w, h, Wait::Within(PATIENCE), false) {
                Ok(rgba) => {
                    if let Some(from) = seek_from.take() {
                        stats.seek_ms.push(from.elapsed().as_secs_f32() * 1000.0);
                    }
                    dirty = false;
                    log::info!("Preview frame {w}x{h} at {t_us}");
                    emit("frame", &json!({ "width": w, "height": h, "tUs": t_us, "playing": false }), &rgba);
                }
                Err(error) if error.is::<FramePending>() => {
                    log::info!("Preview frame at {at} still decoding");
                    decoding = true
                }
                Err(error) => {
                    dirty = false;
                    emit("error", &json!({ "message": format!("Preview: {error:#}") }), &[]);
                }
            }
        }
    }
}

fn next_frame(project: &Project, drawn: Option<i64>, audio: &AudioOut) -> Option<(i64, i64)> {
    let now = audio.now_us();
    let Some(drawn) = drawn else { return Some((now, now)) };
    if !audio.moving() {
        return None;
    }
    let fps = project.canvas.fps.max(1);
    let index = ((2 * drawn + 1) * i64::from(fps) - 1).div_euclid(2_000_000);
    let next = frame_time_us((index + 1) as u64, fps);
    Some(if next < now { (now, now) } else { (next, next) })
}

fn until(t_us: i64, audio: &AudioOut) -> Duration {
    Duration::from_micros((t_us - audio.now_us()).max(0) as u64)
}

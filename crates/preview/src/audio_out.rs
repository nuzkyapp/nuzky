//! Audio output for playback. The sound card is the master clock: the playhead is
//! derived from how many mixed samples the device has consumed.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::ErrorKind;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use nuzky_engine::audio::{Mixer, us_to_samples};
use nuzky_engine::model::{CHANNELS, SAMPLE_RATE};
use nuzky_engine::{Project, Tempo};

const CHUNK: usize = 1024;
const RING_FRAMES: usize = SAMPLE_RATE as usize / 5; // 200 ms

static SHELL: OnceLock<fn(bool)> = OnceLock::new();
static OPEN: Mutex<usize> = Mutex::new(0);

/// Names who hears `true` before the first output opens and `false` after the last one closed, on the thread that
/// plays: a phone takes the system's sound from other apps for that time only. A computer shares its sound and names
/// nobody.
pub fn on_sound(heard: fn(bool)) {
    SHELL.set(heard).ok();
}

/// Counts an output, so changing one for another, as a seek does, tells the shell nothing.
fn sounding(on: bool) {
    let Some(shell) = SHELL.get() else { return };
    let mut open = OPEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let before = *open;
    *open = if on { before + 1 } else { before.saturating_sub(1) };
    if (before == 0) != (*open == 0) {
        shell(on);
    }
}

/// How loud this computer plays the preview; the project and the export keep their sound.
pub struct Loudness {
    muted: AtomicBool,
    /// The bits of an `f32`.
    gain: AtomicU32,
}

impl Default for Loudness {
    fn default() -> Self {
        Self { muted: AtomicBool::new(false), gain: AtomicU32::new(1f32.to_bits()) }
    }
}

impl Loudness {
    /// Silences playback while its clock runs on, so the picture plays on in time.
    pub fn mute(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
    }

    /// `volume` goes from 0 to 1 in steps the ear hears as even, so half of it is a quarter of the amplitude.
    pub fn set_volume(&self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        self.gain.store((volume * volume).to_bits(), Ordering::Relaxed);
    }

    /// Takes over how loud `other` plays.
    pub fn copy(&self, other: &Self) {
        self.muted.store(other.muted.load(Ordering::Relaxed), Ordering::Relaxed);
        self.gain.store(other.gain.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    fn gain(&self) -> f32 {
        if self.muted.load(Ordering::Relaxed) { 0.0 } else { f32::from_bits(self.gain.load(Ordering::Relaxed)) }
    }
}

/// Scales the stereo frames of `buf` from the gain `from` evenly to `to`, so a change of volume does not click.
fn fade(buf: &mut [f32], from: f32, to: f32) {
    let frames = (buf.len() / CHANNELS) as f32;
    for (i, frame) in buf.chunks_mut(CHANNELS).enumerate() {
        let gain = from + (to - from) * ((i + 1) as f32 / frames);
        frame.iter_mut().for_each(|sample| *sample *= gain);
    }
}

#[derive(Default)]
struct Clock {
    consumed: AtomicU64,
    /// Nanoseconds since `started` at the last callback.
    last_callback_ns: AtomicU64,
    latency_us: AtomicI64,
    lost: AtomicBool,
}

pub struct AudioOut {
    failed: bool,
    stream: Option<cpal::Stream>,
    clock: Arc<Clock>,
    stop: Arc<AtomicBool>,
    mixer: Option<JoinHandle<()>>,
    start_us: i64,
    rate: f64,
    started: Instant,
}

impl AudioOut {
    /// `rate` is the preview's playback speed, below zero backwards; faster sound keeps its pitch.
    pub fn start(
        project: Arc<Mutex<Arc<Project>>>,
        start_us: i64,
        rate: f64,
        cache_dir: PathBuf,
        loudness: Arc<Loudness>,
    ) -> Self {
        let (mut producer, mut consumer) = rtrb::RingBuffer::<f32>::new(RING_FRAMES * CHANNELS);
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();

        let stop_mix = stop.clone();
        let mixer = std::thread::Builder::new()
            .name("audio-mix".into())
            .spawn(move || {
                let mut mixer = Mixer::new(cache_dir);
                let mut pos = us_to_samples(start_us);
                let mut buf = vec![0f32; CHUNK * CHANNELS];
                let mut tempo = (rate.abs() != 1.0).then(|| Tempo::new(rate.abs()));
                let mut ready: Vec<f32> = Vec::new();
                while !stop_mix.load(Ordering::Relaxed) {
                    if ready.is_empty() {
                        let snapshot = project.lock().unwrap().clone();
                        if rate < 0.0 {
                            pos -= CHUNK as i64;
                            mixer.mix(&snapshot, pos, &mut buf);
                            reverse_frames(&mut buf);
                        } else {
                            mixer.mix(&snapshot, pos, &mut buf);
                            pos += CHUNK as i64;
                        }
                        match &mut tempo {
                            Some(tempo) => {
                                tempo.push(&buf);
                                tempo.pull(&mut ready);
                            }
                            None => ready.extend_from_slice(&buf),
                        }
                        continue;
                    }
                    let n = producer.slots().min(ready.len()) / CHANNELS * CHANNELS;
                    if n == 0 {
                        std::thread::sleep(Duration::from_millis(4));
                        continue;
                    }
                    if let Ok(chunk) = producer.write_chunk_uninit(n) {
                        chunk.fill_from_iter(ready.drain(..n));
                    }
                }
            })
            .ok();

        sounding(true);
        let clock = Arc::new(Clock::default());
        let mut gain = loudness.gain();
        let stream = open_stream(clock.clone(), started, move |out: &mut [f32]| {
            let n = out.len().min(consumer.slots());
            if let Ok(chunk) = consumer.read_chunk(n) {
                let (a, b) = chunk.as_slices();
                out[..a.len()].copy_from_slice(a);
                out[a.len()..a.len() + b.len()].copy_from_slice(b);
                chunk.commit_all();
            }
            let before = std::mem::replace(&mut gain, loudness.gain());
            fade(&mut out[..n], before, gain);
            out[n..].fill(0.0);
            n / CHANNELS
        });
        // ALSA names a default output on a computer that has none.
        let has_output = !cfg!(target_os = "linux") && cpal::default_host().default_output_device().is_some();
        let failed = stream.is_none() && has_output;
        if stream.is_none() {
            log::warn!("No audio output; playback runs silent on the system clock");
        }
        Self { failed, stream, clock, stop, mixer, start_us, rate, started }
    }

    /// Whether the computer has a sound output that did not open; never on Linux, which does not tell.
    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Whether the device it played on is gone or changed, as when headphones are plugged in on Android: its clock
    /// stands, and playing on takes another output.
    pub fn lost(&self) -> bool {
        self.clock.lost.load(Ordering::Acquire)
    }

    /// Whether the sound heard has moved from where playback started, which takes the output's latency.
    pub fn moving(&self) -> bool {
        self.now_us() != self.start_us
    }

    /// Where on the timeline the sound now heard plays.
    pub fn now_us(&self) -> i64 {
        let along = |played_us: i64| self.start_us + (played_us as f64 * self.rate).round() as i64;
        if self.stream.is_none() {
            return along(self.started.elapsed().as_micros() as i64);
        }
        let consumed = self.clock.consumed.load(Ordering::Acquire) as i64;
        let at = Duration::from_nanos(self.clock.last_callback_ns.load(Ordering::Acquire));
        // Interpolate between callbacks so the clock moves smoothly.
        let since = self.started.elapsed().saturating_sub(at).min(Duration::from_millis(60)).as_micros() as i64;
        let played = consumed * 1_000_000 / SAMPLE_RATE as i64;
        let latency = self.clock.latency_us.load(Ordering::Relaxed);
        if consumed == 0 {
            return self.start_us;
        }
        along((played + since - latency).max(0))
    }
}

/// Puts the stereo frames of `buf` in reverse order.
fn reverse_frames(buf: &mut [f32]) {
    let frames = buf.len() / CHANNELS;
    for i in 0..frames / 2 {
        for c in 0..CHANNELS {
            buf.swap(i * CHANNELS + c, (frames - 1 - i) * CHANNELS + c);
        }
    }
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.stream.take();
        if let Some(m) = self.mixer.take() {
            m.join().ok();
        }
        sounding(false);
    }
}

/// Opens the default output at 48 kHz stereo f32 when possible. `fill` writes interleaved
/// stereo and returns how many timeline frames it consumed.
fn open_stream(
    clock: Arc<Clock>,
    started: Instant,
    mut fill: impl FnMut(&mut [f32]) -> usize + Send + 'static,
) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let supports_native = device.supported_output_configs().ok()?.any(|c| {
        c.channels() as usize == CHANNELS
            && c.sample_format() == cpal::SampleFormat::F32
            && c.min_sample_rate() <= SAMPLE_RATE
            && c.max_sample_rate() >= SAMPLE_RATE
    });
    let (config, channels, rate) = if supports_native {
        (
            cpal::StreamConfig {
                channels: CHANNELS as u16,
                sample_rate: SAMPLE_RATE,
                buffer_size: cpal::BufferSize::Default,
            },
            CHANNELS,
            SAMPLE_RATE,
        )
    } else {
        let def = device.default_output_config().ok()?;
        if def.sample_format() != cpal::SampleFormat::F32 {
            log::warn!("Audio device does not offer f32 output");
            return None;
        }
        let c = def.config();
        (c, c.channels as usize, c.sample_rate)
    };

    // Nearest-sample rate conversion and channel mapping for unusual devices.
    let step = SAMPLE_RATE as f64 / rate as f64;
    let mut phase = 0.0f64;
    let mut scratch: Vec<f32> = Vec::new();
    let mut last = [0f32; 2];
    let failed = clock.clone();
    // The UI walks play everything as users hear it, only without a sound.
    let silent = cfg!(debug_assertions) && std::env::var("NUZKY_TEST_SILENT").is_ok_and(|silent| silent == "1");
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let frames_out = out.len() / channels;
                let consumed = if channels == CHANNELS && step == 1.0 {
                    fill(out)
                } else {
                    let need = ((phase + frames_out as f64 * step).floor() - phase.floor()) as usize;
                    scratch.resize(need * CHANNELS, 0.0);
                    let got = fill(&mut scratch);
                    let mut src = 0usize;
                    for f in 0..frames_out {
                        let next = ((phase + (f + 1) as f64 * step).floor() - phase.floor()) as usize;
                        while src < next && src < need {
                            last = [scratch[src * 2], scratch[src * 2 + 1]];
                            src += 1;
                        }
                        let frame = &mut out[f * channels..(f + 1) * channels];
                        match channels {
                            1 => frame[0] = (last[0] + last[1]) * 0.5,
                            _ => {
                                frame[0] = last[0];
                                frame[1] = last[1];
                                frame[2..].fill(0.0);
                            }
                        }
                    }
                    phase += frames_out as f64 * step;
                    got
                };
                if silent {
                    out.fill(0.0);
                }
                let ts = info.timestamp();
                if let Some(lat) = ts.playback.checked_duration_since(ts.callback) {
                    clock.latency_us.store(lat.as_micros() as i64, Ordering::Relaxed);
                }
                clock.consumed.fetch_add(consumed as u64, Ordering::AcqRel);
                clock.last_callback_ns.store(started.elapsed().as_nanos() as u64, Ordering::Release);
            },
            move |e| {
                log::error!("Audio stream error: {e}");
                if matches!(e.kind(), ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated) {
                    failed.lost.store(true, Ordering::Release);
                }
            },
            None,
        )
        .map_err(|e| log::warn!("Cannot open audio output: {e}"))
        .ok()?;
    stream.play().map_err(|e| log::warn!("Cannot start audio output: {e}")).ok()?;
    Some(stream)
}

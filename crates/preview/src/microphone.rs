//! The microphone a voiceover is recorded from, through the audio library playback uses. Where the system asks the
//! user before an app may listen, the shell asks before it opens the microphone here.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// The open microphone: its sound mixed to mono, and the thread that keeps it open.
pub struct Microphone {
    pub name: String,
    pub rate: u32,
    pub sound: rtrb::Consumer<f32>,
    pub thread: JoinHandle<()>,
}

/// The file a debug build plays in place of the microphone, for the UI flows.
pub fn stand_in() -> Option<PathBuf> {
    std::env::var_os("NUZKY_FAKE_MICROPHONE").filter(|_| cfg!(debug_assertions)).map(PathBuf::from)
}

/// Opens the system's default microphone in a thread of its own, which keeps it until `stop`; `lost` hears that it
/// went away.
pub fn open(stop: Arc<AtomicBool>, lost: impl Fn() + Send + 'static) -> Result<Microphone, String> {
    let (mut sink, sound) = rtrb::RingBuffer::<f32>::new(192_000 * 2);
    if let Some(path) = stand_in() {
        let thread = std::thread::spawn(move || play_stand_in(path, sink, stop));
        return Ok(Microphone { name: "Test microphone".into(), rate: STAND_IN_RATE, sound, thread });
    }
    let (opened, result) = sync_channel(1);
    let stopped = stop.clone();
    let thread = std::thread::Builder::new()
        .name("mic-capture".into())
        .spawn(move || {
            let open = || -> Result<(String, u32, cpal::Stream), String> {
                let device = cpal::default_host().default_input_device().ok_or(MISSING)?;
                let config = device.default_input_config().map_err(|e| open_error(&e))?;
                let (rate, channels) = (config.sample_rate(), config.channels() as usize);
                let lost = move |e: cpal::Error| {
                    log::warn!("Microphone stream error: {e}");
                    if gone(e.kind()) {
                        lost();
                    }
                };
                let mut mono = Vec::new();
                let mut push = move |data: &[f32]| {
                    mono.clear();
                    mono.extend(data.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
                    let n = mono.len().min(sink.slots());
                    if let Ok(chunk) = sink.write_chunk_uninit(n) {
                        chunk.fill_from_iter(mono.iter().copied());
                    }
                };
                let stream_config = config.config();
                let stream = match config.sample_format() {
                    cpal::SampleFormat::F32 => {
                        device.build_input_stream::<f32, _, _>(stream_config, move |d, _| push(d), lost, None)
                    }
                    cpal::SampleFormat::I16 => device.build_input_stream::<i16, _, _>(
                        stream_config,
                        move |d, _| push(&d.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()),
                        lost,
                        None,
                    ),
                    cpal::SampleFormat::I32 => device.build_input_stream::<i32, _, _>(
                        stream_config,
                        move |d, _| push(&d.iter().map(|&s| s as f32 / 2_147_483_648.0).collect::<Vec<_>>()),
                        lost,
                        None,
                    ),
                    cpal::SampleFormat::U16 => device.build_input_stream::<u16, _, _>(
                        stream_config,
                        move |d, _| push(&d.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).collect::<Vec<_>>()),
                        lost,
                        None,
                    ),
                    other => {
                        return Err(format!("The microphone gives sound as {other}, which Nuzky cannot record yet."));
                    }
                }
                .map_err(|e| open_error(&e))?;
                stream.play().map_err(|e| open_error(&e))?;
                Ok((device.to_string(), rate, stream))
            };
            match open() {
                Ok((name, rate, stream)) => {
                    opened.send(Ok((name, rate))).ok();
                    while !stopped.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    drop(stream);
                }
                Err(error) => {
                    opened.send(Err(error)).ok();
                }
            }
        })
        .map_err(|e| e.to_string())?;
    match result.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok((name, rate))) => Ok(Microphone { name, rate, sound, thread }),
        Ok(Err(error)) => {
            thread.join().ok();
            Err(error)
        }
        Err(_) => {
            stop.store(true, Ordering::Release);
            Err("The microphone did not answer. Check it in the system's sound settings and try again.".into())
        }
    }
}

/// Whether a stream that failed this way hears nothing more. iOS invalidates every open stream when the app changes
/// what its sound session is for, which opening the microphone does, and goes on recording; there only losing the
/// device counts, as when earphones are unplugged.
fn gone(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::{DeviceChanged, DeviceNotAvailable, StreamInvalidated};
    match kind {
        DeviceNotAvailable => true,
        StreamInvalidated => cfg!(not(target_os = "ios")),
        DeviceChanged => cfg!(target_os = "ios"),
        _ => false,
    }
}

const MISSING: &str = "MIC_MISSING: Nuzky finds no microphone. Connect one, or choose one in the system's sound settings, then try again.";
/// E_ACCESSDENIED, which cpal passes on only in the error's text.
const WINDOWS_DENIED: &str = "(os error -2147024891)";

fn open_error(e: &cpal::Error) -> String {
    match e.kind() {
        _ if cfg!(windows) && (e.kind() == cpal::ErrorKind::PermissionDenied || e.to_string().contains(WINDOWS_DENIED)) => {
            "MIC_PERMISSION: Let desktop apps use the microphone in Windows Settings › Privacy & security › Microphone, then try again.".into()
        }
        cpal::ErrorKind::PermissionDenied if cfg!(any(target_os = "ios", target_os = "android")) => {
            "MIC_PERMISSION: Allow Nuzky to use the microphone in Settings, then try again.".into()
        }
        cpal::ErrorKind::PermissionDenied => {
            "MIC_PERMISSION: The system does not let Nuzky use the microphone. Allow it in the system's privacy settings, then try again.".into()
        }
        cpal::ErrorKind::DeviceBusy => "Another app is using the microphone. Close it, then try again.".into(),
        cpal::ErrorKind::DeviceNotAvailable => MISSING.into(),
        _ => format!("Nuzky could not open the microphone ({e}). Check it in the system's sound settings and try again."),
    }
}

const STAND_IN_RATE: u32 = 48_000;

/// The UI flows' microphone: raw 32-bit float mono samples at 48 kHz from a file, played in real time and over again.
/// A new file put in its place is heard from its start, so a flow can change what the microphone hears.
fn play_stand_in(path: PathBuf, mut sink: rtrb::Producer<f32>, stop: Arc<AtomicBool>) {
    let read = |path: &PathBuf| -> (Vec<f32>, Option<std::time::SystemTime>) {
        let bytes = std::fs::read(path).unwrap_or_default();
        let samples = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        (samples, std::fs::metadata(path).and_then(|m| m.modified()).ok())
    };
    let (mut samples, mut modified) = read(&path);
    let mut at = 0;
    let chunk = STAND_IN_RATE as usize / 100;
    let started = std::time::Instant::now();
    let mut sent = 0u64;
    while !stop.load(Ordering::Acquire) {
        let now = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if now != modified {
            (samples, modified) = read(&path);
            at = 0;
        }
        let due = started.elapsed().as_micros() as u64 * STAND_IN_RATE as u64 / 1_000_000;
        while sent + chunk as u64 <= due {
            let block: Vec<f32> =
                (0..chunk).map(|i| if samples.is_empty() { 0.0 } else { samples[(at + i) % samples.len()] }).collect();
            at = if samples.is_empty() { 0 } else { (at + chunk) % samples.len() };
            if let Ok(c) = sink.write_chunk_uninit(chunk.min(sink.slots())) {
                c.fill_from_iter(block);
            }
            sent += chunk as u64;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

//! Record voiceover: the microphone into a WAV file in Nuzky's folder while the timeline plays from the playhead,
//! added there as one undo step. The microphone is open only while the user has the voiceover panel open, and
//! agents never record.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use nuzky_engine::model::Asset;
use nuzky_session::Expect;
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, CmdResult, Snapshot};

use nuzky_core::voiceover::{BLOCKS_PER_SECOND, Meter, Take};
pub use nuzky_core::voiceover::{MicLevel, VoiceoverState};

/// The open microphone: a thread that captures it and one that meters it and writes the take.
struct Mic {
    name: String,
    rate: u32,
    stop: Arc<AtomicBool>,
    take: Arc<Mutex<Option<Take>>>,
    threads: Vec<JoinHandle<()>>,
}

impl Mic {
    fn close(mut self) -> Option<Take> {
        self.stop.store(true, Ordering::Release);
        for thread in self.threads.drain(..) {
            thread.join().ok();
        }
        self.take.lock().unwrap().take()
    }
}

/// A finished take the project refused, kept until it is added or deleted.
struct Unsaved {
    asset: Asset,
    start_us: i64,
    project: PathBuf,
}

#[derive(Default)]
pub struct Voiceover {
    mic: Mutex<Option<Mic>>,
    unsaved: Mutex<Option<Unsaved>>,
}

impl Voiceover {
    pub fn recording(&self) -> bool {
        let mic = self.mic.lock().unwrap();
        mic.as_ref().is_some_and(|m| m.take.lock().unwrap().is_some()) || self.unsaved.lock().unwrap().is_some()
    }

    /// Closes the microphone, as quitting does, and deletes a take that is not in the project.
    pub fn quit(&self) {
        if let Some(take) = self.mic.lock().unwrap().take().and_then(Mic::close) {
            let path = take.path.clone();
            drop(take);
            std::fs::remove_file(path).ok();
        }
        if let Some(unsaved) = self.unsaved.lock().unwrap().take() {
            std::fs::remove_file(unsaved.asset.path).ok();
        }
    }
}

/// Samples, mixed to mono, from the capture thread to the meter.
type Sink = rtrb::Producer<f32>;

/// Opens the system's default microphone in a thread of its own, which keeps the stream until `stop`.
fn capture(app: AppHandle, mut sink: Sink, stop: Arc<AtomicBool>) -> CmdResult<(String, u32, JoinHandle<()>)> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("NUZKY_FAKE_MICROPHONE") {
        let thread = std::thread::spawn(move || fake_capture(PathBuf::from(path), sink, stop));
        return Ok(("Test microphone".into(), FAKE_RATE, thread));
    }
    #[cfg(target_os = "macos")]
    {
        // Until the user answers, the system holds every call to the microphone, so Nuzky asks first and waits.
        let asked = mac::undecided();
        if asked {
            app.emit("voiceover-asking", ()).ok();
            mac::ask();
            if mac::undecided() {
                return Err(UNANSWERED.into());
            }
        }
        if mac::denied() {
            // Settings open for a refusal the user made before, not for the one they just clicked.
            if !asked {
                std::process::Command::new("open")
                    .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
                    .spawn()
                    .ok();
            }
            return Err(PERMISSION.into());
        }
    }
    let (opened, result) = sync_channel(1);
    let stopped = stop.clone();
    let thread = std::thread::Builder::new()
        .name("mic-capture".into())
        .spawn(move || {
            use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
            let open = || -> CmdResult<(String, u32, cpal::Stream)> {
                let device = cpal::default_host().default_input_device().ok_or(MISSING)?;
                let config = device.default_input_config().map_err(|e| open_error(&e))?;
                let (rate, channels) = (config.sample_rate(), config.channels() as usize);
                let lost = move |e: cpal::Error| {
                    log::warn!("Microphone stream error: {e}");
                    if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated) {
                        app.emit("voiceover-microphone-lost", ()).ok();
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
        .map_err(crate::err)?;
    match result.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok((name, rate))) => Ok((name, rate, thread)),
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

const MISSING: &str = "MIC_MISSING: Nuzky finds no microphone. Connect one, or choose one in the system's sound settings, then try again.";
#[cfg(target_os = "macos")]
const UNANSWERED: &str =
    "MIC_PERMISSION: macOS is still asking whether Nuzky may use the microphone. Answer it, then try again.";
#[cfg(target_os = "macos")]
const PERMISSION: &str =
    "MIC_PERMISSION: Allow Nuzky in System Settings › Privacy & Security › Microphone, then open the voiceover again.";

/// E_ACCESSDENIED, which cpal passes on only in the error's text.
const WINDOWS_DENIED: &str = "(os error -2147024891)";

fn open_error(e: &cpal::Error) -> String {
    match e.kind() {
        _ if cfg!(windows) && (e.kind() == cpal::ErrorKind::PermissionDenied || e.to_string().contains(WINDOWS_DENIED)) => {
            "MIC_PERMISSION: Let desktop apps use the microphone in Windows Settings › Privacy & security › Microphone, then try again.".into()
        }
        cpal::ErrorKind::PermissionDenied => {
            "MIC_PERMISSION: The system does not let Nuzky use the microphone. Allow it in the system's privacy settings, then try again.".into()
        }
        cpal::ErrorKind::DeviceBusy => "Another app is using the microphone. Close it, then try again.".into(),
        cpal::ErrorKind::DeviceNotAvailable => MISSING.into(),
        _ => format!("Nuzky could not open the microphone ({e}). Check it in the system's sound settings and try again."),
    }
}

#[cfg(debug_assertions)]
const FAKE_RATE: u32 = 48_000;

/// The UI flows' microphone: raw 32-bit float mono samples at 48 kHz from a file, played in real time and over again.
/// A new file put in its place is heard from its start, so a flow can change what the microphone hears.
#[cfg(debug_assertions)]
fn fake_capture(path: PathBuf, mut sink: Sink, stop: Arc<AtomicBool>) {
    let read = |path: &PathBuf| -> (Vec<f32>, Option<std::time::SystemTime>) {
        let bytes = std::fs::read(path).unwrap_or_default();
        let samples = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        (samples, std::fs::metadata(path).and_then(|m| m.modified()).ok())
    };
    let (mut samples, mut modified) = read(&path);
    let mut at = 0;
    let chunk = FAKE_RATE as usize / 100;
    let started = std::time::Instant::now();
    let mut sent = 0u64;
    while !stop.load(Ordering::Acquire) {
        let now = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if now != modified {
            (samples, modified) = read(&path);
            at = 0;
        }
        let due = started.elapsed().as_micros() as u64 * FAKE_RATE as u64 / 1_000_000;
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

/// Meters what the microphone hears and writes it into the take while one records.
fn meter(
    app: AppHandle,
    mut source: rtrb::Consumer<f32>,
    rate: u32,
    take: Arc<Mutex<Option<Take>>>,
    stop: Arc<AtomicBool>,
) {
    let block = (rate as usize / BLOCKS_PER_SECOND).max(1);
    let mut meter = Meter::default();
    let mut pending: Vec<f32> = Vec::with_capacity(block);
    let mut buf = vec![0f32; 4096];
    while !stop.load(Ordering::Acquire) {
        let n = source.slots().min(buf.len());
        if n == 0 {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        if let Ok(chunk) = source.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            buf[..a.len()].copy_from_slice(a);
            buf[a.len()..a.len() + b.len()].copy_from_slice(b);
            chunk.commit_all();
        }
        let got = &buf[..n];
        let recorded_us = {
            let mut take = take.lock().unwrap();
            take.as_mut().map(|t| {
                t.write(got);
                t.recorded_us()
            })
        };
        for &s in got {
            pending.push(s);
            if pending.len() == block {
                let (peak_db, warning) = meter.push(&pending);
                pending.clear();
                app.emit("voiceover-level", MicLevel { peak_db, warning, recorded_us }).ok();
            }
        }
    }
}

/// Opens the microphone for the meter; recording starts with `voiceover_record_start`. Off the main thread, as the
/// system may take a moment to start the microphone.
#[tauri::command]
pub async fn voiceover_open(app: AppHandle) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || open(app)).await.map_err(crate::err)?
}

fn open(app: AppHandle) -> CmdResult<String> {
    let state = app.state::<AppState>();
    if let Some(mic) = state.voiceover.mic.lock().unwrap().as_ref() {
        return Ok(mic.name.clone());
    }
    // Opening may wait minutes for the user's answer to macOS, so nothing the main thread takes, such as closing the
    // window asking whether a voiceover records, is locked meanwhile.
    let (sink, source) = rtrb::RingBuffer::<f32>::new(192_000 * 2);
    let stop = Arc::new(AtomicBool::new(false));
    let (name, rate, capturing) = capture(app.clone(), sink, stop.clone())?;
    let take = Arc::new(Mutex::new(None));
    let (a, t, s) = (app.clone(), take.clone(), stop.clone());
    let metering = std::thread::Builder::new()
        .name("mic-meter".into())
        .spawn(move || meter(a, source, rate, t, s))
        .map_err(crate::err)?;
    let mic = Mic { name: name.clone(), rate, stop, take, threads: vec![capturing, metering] };
    let mut current = state.voiceover.mic.lock().unwrap();
    if let Some(open) = current.as_ref() {
        let name = open.name.clone();
        drop(current);
        mic.close();
        return Ok(name);
    }
    log::info!(target: "action", "voiceover microphone open");
    *current = Some(mic);
    Ok(name)
}

/// Closes the microphone. A take still recording is deleted; stop it with `voiceover_record_stop` to keep it.
#[tauri::command]
pub fn voiceover_close(app: AppHandle) {
    let state = app.state::<AppState>();
    let mic = state.voiceover.mic.lock().unwrap().take();
    if let Some(take) = mic.and_then(Mic::close) {
        let path = take.path.clone();
        drop(take);
        std::fs::remove_file(path).ok();
    }
}

#[tauri::command]
pub fn voiceover_state(app: AppHandle) -> VoiceoverState {
    let state = app.state::<AppState>();
    let mic = state.voiceover.mic.lock().unwrap();
    VoiceoverState {
        microphone: mic.as_ref().map(|m| m.name.clone()),
        recording_from_us: mic.as_ref().and_then(|m| m.take.lock().unwrap().as_ref().map(|t| t.start_us)),
        unsaved: state.voiceover.unsaved.lock().unwrap().is_some(),
    }
}

/// Starts writing what the microphone hears, to go on the timeline at `start_us`.
#[tauri::command]
pub fn voiceover_record_start(app: AppHandle, start_us: i64) -> CmdResult<()> {
    let state = app.state::<AppState>();
    if state.voiceover.unsaved.lock().unwrap().is_some() {
        return Err("VOICEOVER_BUSY: Add or discard the last voiceover first.".into());
    }
    let mic = state.voiceover.mic.lock().unwrap();
    let mic = mic.as_ref().ok_or("VOICEOVER_BUSY: Open the voiceover again; its microphone was closed.")?;
    let mut take = mic.take.lock().unwrap();
    if take.is_some() {
        return Err("VOICEOVER_BUSY: A voiceover is already being recorded.".into());
    }
    let project = state.session.lock().unwrap().path.clone();
    *take = Some(Take::create(start_us.max(0), mic.rate, project).map_err(crate::err)?);
    log::info!(target: "action", "voiceover record");
    Ok(())
}

/// Stops the take. `keep` puts it on the timeline where it started, with its file in Media, as one undo step;
/// otherwise it is deleted. A take the project refuses, as while the AI edits, is kept for another stop.
#[tauri::command]
pub async fn voiceover_record_stop(
    app: AppHandle,
    keep: bool,
    expected_epoch: Option<String>,
) -> CmdResult<Option<Snapshot>> {
    let take = {
        let state = app.state::<AppState>();
        let mic = state.voiceover.mic.lock().unwrap();
        mic.as_ref().and_then(|m| m.take.lock().unwrap().take())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let unsaved = match take {
            Some(take) => {
                let (start_us, project) = (take.start_us, take.project.clone());
                let (path, length) = take.finish().map_err(|(path, error)| {
                    std::fs::remove_file(path).ok();
                    error
                })?;
                if !keep || length < 200_000 {
                    std::fs::remove_file(&path).ok();
                    return if keep { Err("Nothing was recorded. Record a little longer.".into()) } else { Ok(None) };
                }
                let asset = nuzky_core::voiceover::take_asset(&path, &state.project()?.assets)?;
                Unsaved { asset, start_us, project }
            }
            None => match state.voiceover.unsaved.lock().unwrap().take() {
                Some(unsaved) => unsaved,
                None => return Ok(None),
            },
        };
        if !keep {
            std::fs::remove_file(&unsaved.asset.path).ok();
            return Ok(None);
        }
        let elsewhere = state.session.lock().unwrap().path != unsaved.project;
        if elsewhere {
            let name = unsaved.project.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            *state.voiceover.unsaved.lock().unwrap() = Some(unsaved);
            return Err(format!(
                "VOICEOVER_BUSY: The last voiceover was recorded in another project, {name}. Open it to add the voiceover, or discard it."
            ));
        }
        let edits = nuzky_core::voiceover::add_edits(&unsaved.asset, unsaved.start_us);
        match state.apply_batch(edits, None, Expect::default(), expected_epoch.as_deref()) {
            Ok(snap) => {
                crate::jobs::prepare_media(&state, &snap.project);
                Ok(Some(snap))
            }
            Err(error) => {
                *state.voiceover.unsaved.lock().unwrap() = Some(unsaved);
                Err(error)
            }
        }
    })
    .await
    .map_err(crate::err)?
}

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, Bool};
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: &'static NSString;
    }

    /// AVAuthorizationStatus: 0 not determined, 1 restricted, 2 denied, 3 authorized.
    fn status() -> isize {
        let Some(class) = AnyClass::get(c"AVCaptureDevice") else { return 3 };
        unsafe { msg_send![class, authorizationStatusForMediaType: AVMediaTypeAudio] }
    }

    /// The user has not been asked yet.
    pub fn undecided() -> bool {
        status() == 0
    }

    /// The user or a policy refused Nuzky the microphone.
    pub fn denied() -> bool {
        matches!(status(), 1 | 2)
    }

    /// Shows macOS's question and waits for the answer, at most two minutes.
    pub fn ask() {
        let Some(class) = AnyClass::get(c"AVCaptureDevice") else { return };
        let (answered, answer) = std::sync::mpsc::channel();
        let done = RcBlock::new(move |_: Bool| {
            answered.send(()).ok();
        });
        unsafe {
            let _: () = msg_send![class, requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*done];
        }
        answer.recv_timeout(Duration::from_secs(120)).ok();
    }
}

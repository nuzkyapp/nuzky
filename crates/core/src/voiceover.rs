//! Recording a voiceover from the microphone (`nuzky_preview::microphone`): the meter and its warnings, the WAV file a
//! take is written to, its name and the edits that put it on the timeline. Each shell asks the user for the microphone
//! its own way.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nuzky_engine::audio::wav_header;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Asset, AssetKind};
use nuzky_preview::microphone::{self, Microphone};
use nuzky_session::Expect;
use serde::Serialize;

/// The microphone as the meter shows it, 20 times a second.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MicLevel {
    /// The loudest sample of the last 50 ms in dBFS, -60 at the least.
    pub peak_db: f32,
    pub warning: Option<MicWarning>,
    /// How long the take being recorded is, in microseconds; null while nothing records.
    pub recorded_us: Option<i64>,
}

/// What the creator should change before or while recording.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MicWarning {
    /// The voice reached -1 dBFS in the last 2 s, so it may distort.
    Loud,
    /// Something is said, but its loudest moments stay under -24 dBFS.
    Quiet,
    /// Nothing at all comes from the microphone, as when the system does not let Nuzky use it.
    Silent,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceoverState {
    /// The microphone listened to, or null while it is closed.
    pub microphone: Option<String>,
    /// Where on the timeline the take being recorded starts.
    pub recording_from_us: Option<i64>,
    /// A take the project refused, as while the AI edits, kept until it is added or deleted.
    pub unsaved: bool,
}

pub const BLOCKS_PER_SECOND: usize = 20;
/// How far back the quiet check looks.
const WINDOW_BLOCKS: usize = 3 * BLOCKS_PER_SECOND;
const LOUD: f32 = 0.891; // -1 dBFS
const LOUD_HOLD_BLOCKS: u32 = 2 * BLOCKS_PER_SECOND as u32;
const QUIET_DB: f32 = -24.0;
/// Speech rises and falls between syllables and pauses; steady room noise does not.
const SPEECH_RANGE_DB: f32 = 12.0;
const SILENT_BLOCKS: u32 = 2 * BLOCKS_PER_SECOND as u32;
const FLOOR_DB: f32 = -60.0;

fn db(v: f32) -> f32 {
    20.0 * v.max(1e-7).log10()
}

/// Turns 50 ms blocks of the microphone's sound into the meter's level and warning.
#[derive(Default)]
pub struct Meter {
    /// Peak and RMS in dB of the last blocks, oldest first.
    window: VecDeque<(f32, f32)>,
    loud_for: u32,
    silent_for: u32,
}

impl Meter {
    pub fn push(&mut self, block: &[f32]) -> (f32, Option<MicWarning>) {
        let peak = block.iter().fold(0f32, |m, x| m.max(x.abs()));
        let rms = (block.iter().map(|x| x * x).sum::<f32>() / block.len().max(1) as f32).sqrt();
        self.loud_for = if peak >= LOUD { LOUD_HOLD_BLOCKS } else { self.loud_for.saturating_sub(1) };
        self.silent_for = if peak < 1e-6 { self.silent_for + 1 } else { 0 };
        self.window.push_back((db(peak), db(rms)));
        if self.window.len() > WINDOW_BLOCKS {
            self.window.pop_front();
        }
        let loudest = self.window.iter().map(|b| b.0).fold(f32::MIN, f32::max);
        let (high, low) = self.window.iter().fold((f32::MIN, f32::MAX), |(h, l), b| (h.max(b.1), l.min(b.1)));
        let warning = if self.loud_for > 0 {
            Some(MicWarning::Loud)
        } else if self.silent_for >= SILENT_BLOCKS {
            Some(MicWarning::Silent)
        } else if self.window.len() >= BLOCKS_PER_SECOND && loudest < QUIET_DB && high - low >= SPEECH_RANGE_DB {
            Some(MicWarning::Quiet)
        } else {
            None
        };
        (db(peak).max(FLOOR_DB), warning)
    }
}

/// A take being written: 16-bit mono PCM at the microphone's rate.
pub struct Take {
    file: BufWriter<File>,
    pub path: PathBuf,
    rate: u32,
    frames: u64,
    pub start_us: i64,
    /// The project it was recorded in, the only one it is added to, and the timeline by id.
    pub project: PathBuf,
    pub timeline: String,
    failed: Option<String>,
}

impl Take {
    /// A new take in Nuzky's recordings folder, to go on `timeline` of `project` at `start_us`.
    pub fn create(start_us: i64, rate: u32, project: PathBuf, timeline: String) -> std::io::Result<Self> {
        let dir = nuzky_session::store::data_dir().join("recordings");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("voiceover-{}.wav", new_id()));
        let mut file = BufWriter::new(File::create_new(&path)?);
        file.write_all(&wav_header(rate, 0))?;
        Ok(Self { file, path, rate, frames: 0, start_us, project, timeline, failed: None })
    }

    pub fn write(&mut self, samples: &[f32]) {
        if self.failed.is_some() {
            return;
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            bytes.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
        }
        match self.file.write_all(&bytes) {
            Ok(()) => self.frames += samples.len() as u64,
            Err(e) => {
                self.failed =
                    Some(format!("Nuzky could not write the voiceover ({e}). Free some disk space and record again."))
            }
        }
    }

    pub fn recorded_us(&self) -> i64 {
        (self.frames * 1_000_000 / self.rate as u64) as i64
    }

    /// Writes the sizes into the header, so the file is whole.
    pub fn finish(mut self) -> Result<(PathBuf, i64), (PathBuf, String)> {
        if let Some(error) = self.failed.take() {
            return Err((self.path, error));
        }
        let header = wav_header(self.rate, self.frames);
        let done = self.file.flush().and_then(|_| {
            let file = self.file.get_mut();
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&header)?;
            file.sync_all()
        });
        let length = self.recorded_us();
        match done {
            Ok(()) => Ok((self.path, length)),
            Err(e) => Err((self.path, format!("Nuzky could not finish the voiceover ({e})."))),
        }
    }
}

/// "Voiceover", then "Voiceover 2" and on, after those the project has.
pub fn take_name(assets: &[Asset]) -> String {
    let taken = |n: usize| {
        let name = if n == 1 { "Voiceover".to_owned() } else { format!("Voiceover {n}") };
        assets.iter().any(|a| a.name == name).then_some(()).ok_or(name)
    };
    (1..).find_map(|n| taken(n).err()).unwrap_or_default()
}

/// The finished take at `path` as a file of the project, named after those it has; the file goes when it is not a
/// sound Nuzky reads.
pub fn take_asset(path: &Path, assets: &[Asset]) -> Result<Asset, String> {
    let mut asset = nuzky_engine::media::probe(path, new_id()).map_err(|e| {
        std::fs::remove_file(path).ok();
        format!("Nuzky could not read the voiceover it recorded ({e:#})")
    })?;
    if asset.kind != AssetKind::Audio {
        std::fs::remove_file(path).ok();
        return Err("Nuzky could not read the voiceover it recorded".into());
    }
    asset.name = take_name(assets);
    Ok(asset)
}

/// The edits that put a take on the timeline where it started, with its file in Media, as one undo step.
pub fn add_edits(asset: &Asset, start_us: i64) -> Vec<EditCmd> {
    vec![
        EditCmd::AddAssets { assets: vec![asset.clone()] },
        EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some(start_us), track_id: None },
    ]
}

/// What a person said into the microphone to make a voice of their own (`own_voice`), only ever in memory. Nothing but
/// `Recorder` makes one, so no file can take its place.
pub struct Sample {
    pub(crate) sound: Vec<f32>,
    pub(crate) rate: u32,
}

impl Sample {
    /// More than anyone needs to read the text.
    const LONGEST_S: usize = 90;

    fn write(&mut self, samples: &[f32]) {
        let room = (Self::LONGEST_S * self.rate as usize).saturating_sub(self.sound.len());
        self.sound.extend_from_slice(&samples[..samples.len().min(room)]);
    }

    fn recorded_us(&self) -> i64 {
        (self.sound.len() as u64 * 1_000_000 / u64::from(self.rate)) as i64
    }
}

/// What the microphone's sound goes into while it records.
#[derive(Default)]
struct Into {
    take: Mutex<Option<Take>>,
    sample: Mutex<Option<Sample>>,
}

/// The open microphone: a thread that captures it and one that meters it and writes the take.
struct Mic {
    name: String,
    rate: u32,
    stop: Arc<AtomicBool>,
    into: Arc<Into>,
    threads: Vec<JoinHandle<()>>,
}

impl Mic {
    fn close(mut self) -> Option<Take> {
        self.stop.store(true, Ordering::Release);
        for thread in self.threads.drain(..) {
            thread.join().ok();
        }
        self.into.take.lock().unwrap().take()
    }
}

/// A finished take the project refused, kept until it is added or deleted.
struct Unsaved {
    asset: Asset,
    start_us: i64,
    project: PathBuf,
    timeline: String,
}

/// Takes shorter than this are a slip of the finger.
const SHORTEST_US: i64 = 200_000;

/// The microphone while the voiceover is open, the take it records and one the project refused.
#[derive(Default)]
pub struct Recorder {
    mic: Mutex<Option<Mic>>,
    unsaved: Mutex<Option<Unsaved>>,
}

impl Recorder {
    /// Whether a take is not in a project yet.
    pub fn recording(&self) -> bool {
        let mic = self.mic.lock().unwrap();
        mic.as_ref().is_some_and(|m| m.into.take.lock().unwrap().is_some()) || self.unsaved.lock().unwrap().is_some()
    }

    /// Closes the microphone, as quitting does, and deletes a take that is not in the project.
    pub fn quit(&self) {
        self.close();
        if let Some(unsaved) = self.unsaved.lock().unwrap().take() {
            std::fs::remove_file(unsaved.asset.path).ok();
        }
    }

    /// The name of the open microphone.
    pub fn microphone(&self) -> Option<String> {
        self.mic.lock().unwrap().as_ref().map(|m| m.name.clone())
    }

    /// Opens the microphone for the meter, unless it is open, and answers its name; `start` records from it. `level`
    /// hears it 20 times a second. `lost` hears that it went away, also once it gave nothing for `silence`, as when a
    /// call takes the phone's microphone without a word to the stream.
    pub fn open(
        &self,
        level: impl Fn(MicLevel) + Send + 'static,
        lost: impl Fn() + Clone + Send + 'static,
        silence: Option<Duration>,
    ) -> Result<String, String> {
        if let Some(name) = self.microphone() {
            return Ok(name);
        }
        // The system may take a moment to start the microphone, so nothing is locked meanwhile.
        let stop = Arc::new(AtomicBool::new(false));
        let Microphone { name, rate, sound, thread } = microphone::open(stop.clone(), lost.clone())?;
        let into = Arc::new(Into::default());
        let (i, s) = (into.clone(), stop.clone());
        let metering = std::thread::Builder::new()
            .name("mic-meter".into())
            .spawn(move || meter(sound, rate, i, s, level, lost, silence))
            .map_err(|e| e.to_string())?;
        let mic = Mic { name: name.clone(), rate, stop, into, threads: vec![thread, metering] };
        let mut current = self.mic.lock().unwrap();
        if let Some(open) = current.as_ref() {
            let name = open.name.clone();
            drop(current);
            mic.close();
            return Ok(name);
        }
        *current = Some(mic);
        Ok(name)
    }

    /// Closes the microphone. A take still recording is deleted; `end` it first to keep it.
    pub fn close(&self) {
        let mic = self.mic.lock().unwrap().take();
        if let Some(take) = mic.and_then(Mic::close) {
            let path = take.path.clone();
            drop(take);
            std::fs::remove_file(path).ok();
        }
    }

    pub fn state(&self) -> VoiceoverState {
        let mic = self.mic.lock().unwrap();
        VoiceoverState {
            microphone: mic.as_ref().map(|m| m.name.clone()),
            recording_from_us: mic.as_ref().and_then(|m| m.into.take.lock().unwrap().as_ref().map(|t| t.start_us)),
            unsaved: self.unsaved.lock().unwrap().is_some(),
        }
    }

    /// Starts writing what the microphone hears, to go on `timeline` of `project` at `start_us`.
    pub fn start(&self, start_us: i64, project: PathBuf, timeline: String) -> Result<(), String> {
        if self.unsaved.lock().unwrap().is_some() {
            return Err("VOICEOVER_BUSY: Add or discard the last voiceover first.".into());
        }
        let mic = self.mic.lock().unwrap();
        let mic = mic.as_ref().ok_or("VOICEOVER_BUSY: Open the voiceover again; its microphone was closed.")?;
        let mut take = mic.into.take.lock().unwrap();
        if take.is_some() {
            return Err("VOICEOVER_BUSY: A voiceover is already being recorded.".into());
        }
        *take = Some(Take::create(start_us.max(0), mic.rate, project, timeline).map_err(|e| e.to_string())?);
        Ok(())
    }

    /// Stops recording and answers the take, for `settle`.
    pub fn end(&self) -> Option<Take> {
        self.mic.lock().unwrap().as_ref().and_then(|m| m.into.take.lock().unwrap().take())
    }

    /// Starts keeping what the microphone hears as the sample of a person's voice.
    pub fn start_sample(&self) -> Result<(), String> {
        let mic = self.mic.lock().unwrap();
        let mic = mic.as_ref().ok_or("VOICEOVER_BUSY: The microphone was closed. Open your voice again.")?;
        if mic.into.take.lock().unwrap().is_some() {
            return Err("VOICEOVER_BUSY: A voiceover is already being recorded.".into());
        }
        *mic.into.sample.lock().unwrap() = Some(Sample { sound: Vec::new(), rate: mic.rate });
        Ok(())
    }

    /// Stops keeping it and answers the sample, which is gone once it is dropped.
    pub fn end_sample(&self) -> Option<Sample> {
        self.mic.lock().unwrap().as_ref().and_then(|m| m.into.sample.lock().unwrap().take())
    }

    /// `keep` puts the take, or without one the take a project refused before, on the timeline of the project it was
    /// recorded in where it started, with its file in Media, by the edits it gives `add`; otherwise it is deleted. A
    /// take that `open`, the project open now, cannot take or `add` refuses, as while the AI edits, is kept for
    /// another call.
    pub fn settle<T>(
        &self,
        take: Option<Take>,
        keep: bool,
        open: &Path,
        assets: impl FnOnce() -> Result<Vec<Asset>, String>,
        add: impl FnOnce(Vec<EditCmd>, Expect) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let unsaved = match take {
            Some(take) => {
                let (start_us, project, timeline) = (take.start_us, take.project.clone(), take.timeline.clone());
                let (path, length) = take.finish().map_err(|(path, error)| {
                    std::fs::remove_file(path).ok();
                    error
                })?;
                if !keep || length < SHORTEST_US {
                    std::fs::remove_file(&path).ok();
                    return if keep { Err("Nothing was recorded. Record a little longer.".into()) } else { Ok(None) };
                }
                Unsaved { asset: take_asset(&path, &assets()?)?, start_us, project, timeline }
            }
            None => match self.unsaved.lock().unwrap().take() {
                Some(unsaved) => unsaved,
                None => return Ok(None),
            },
        };
        if !keep {
            std::fs::remove_file(&unsaved.asset.path).ok();
            return Ok(None);
        }
        if open != unsaved.project {
            let name = unsaved.project.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            *self.unsaved.lock().unwrap() = Some(unsaved);
            return Err(format!(
                "VOICEOVER_BUSY: The last voiceover was recorded in another project, {name}. Open it to add the voiceover, or discard it."
            ));
        }
        let there = Expect { timeline: Some(unsaved.timeline.clone()), ..Expect::default() };
        match add(add_edits(&unsaved.asset, unsaved.start_us), there) {
            Ok(done) => Ok(Some(done)),
            Err(error) => {
                *self.unsaved.lock().unwrap() = Some(unsaved);
                Err(error)
            }
        }
    }
}

/// Meters what the microphone hears and writes it into the take while one records.
fn meter(
    mut source: rtrb::Consumer<f32>,
    rate: u32,
    into: Arc<Into>,
    stop: Arc<AtomicBool>,
    level: impl Fn(MicLevel),
    lost: impl Fn(),
    silence: Option<Duration>,
) {
    let block = (rate as usize / BLOCKS_PER_SECOND).max(1);
    let mut meter = Meter::default();
    let mut pending: Vec<f32> = Vec::with_capacity(block);
    let mut buf = vec![0f32; 4096];
    // Bluetooth microphones take a moment to start, so the wait counts from the first sound.
    let mut heard: Option<Instant> = None;
    while !stop.load(Ordering::Acquire) {
        let n = source.slots().min(buf.len());
        if n == 0 {
            if silence.zip(heard).is_some_and(|(longest, at)| at.elapsed() > longest) {
                heard = None;
                lost();
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        heard = Some(Instant::now());
        if let Ok(chunk) = source.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            buf[..a.len()].copy_from_slice(a);
            buf[a.len()..a.len() + b.len()].copy_from_slice(b);
            chunk.commit_all();
        }
        let got = &buf[..n];
        let recorded_us = {
            let mut take = into.take.lock().unwrap();
            let of_take = take.as_mut().map(|t| {
                t.write(got);
                t.recorded_us()
            });
            of_take.or_else(|| {
                into.sample.lock().unwrap().as_mut().map(|sample| {
                    sample.write(got);
                    sample.recorded_us()
                })
            })
        };
        for &s in got {
            pending.push(s);
            if pending.len() == block {
                let (peak_db, warning) = meter.push(&pending);
                pending.clear();
                level(MicLevel { peak_db, warning, recorded_us });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_that_stops_giving_sound_is_lost_once_and_only_after_it_gave_some() {
        let (mut sink, source) = rtrb::RingBuffer::<f32>::new(4_800);
        let (stop, told) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(0)));
        let (ends, count) = (stop.clone(), told.clone());
        let lost = move || *count.lock().unwrap() += 1;
        let silence = Some(Duration::from_millis(60));
        let metering = std::thread::spawn(move || meter(source, 48_000, Arc::default(), ends, |_| {}, lost, silence));
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(*told.lock().unwrap(), 0, "a Bluetooth microphone still starting is not lost");
        sink.push(0.1).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Release);
        metering.join().unwrap();
        assert_eq!(*told.lock().unwrap(), 1);
    }

    #[test]
    fn a_finished_take_is_a_wav_that_ffmpeg_reads_at_its_length() {
        let dir = std::env::temp_dir().join(format!("nuzky-voiceover-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("take.wav");
        let mut take = Take {
            file: BufWriter::new(File::create(&path).unwrap()),
            path: path.clone(),
            rate: 44_100,
            frames: 0,
            start_us: 0,
            project: PathBuf::new(),
            timeline: String::new(),
            failed: None,
        };
        take.file.write_all(&wav_header(44_100, 0)).unwrap();
        let tone: Vec<f32> = (0..44_100 * 3 / 2).map(|n| 0.5 * (n as f32 * 0.06).sin()).collect();
        take.write(&tone);
        let (written, length) = take.finish().map_err(|(_, e)| e).unwrap();
        assert_eq!(length, 1_500_000);
        let asset = nuzky_engine::media::probe(&written, "a".into()).unwrap();
        assert_eq!(asset.kind, AssetKind::Audio);
        assert!((asset.duration_us - 1_500_000).abs() < 1_000, "{}", asset.duration_us);
        std::fs::remove_dir_all(dir).ok();
    }
}

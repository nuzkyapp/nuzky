//! Long-running work off the UI path: audio preparation, export, transcripts, auto captions and
//! learning the creator's style from their videos.
//! Every job reports through `job` events.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use anyhow::Context;
use nuzky_analysis::CaptionGrouping;
use nuzky_analysis::models_dir;
use nuzky_engine::audio::{Chain, chains, ensure_pcm, has_audio};
use nuzky_engine::edit::{CaptionPreset, TimeRange, new_id};
use nuzky_engine::export::{AudioLoudness, Delivery, ExportOptions, Quality, check_options, export};
use nuzky_engine::model::{Animation, Asset, AssetKind, ClipContent, Project, TextStyle};
use nuzky_engine::proxy;
use nuzky_mcp::model_download::{self, Integrity, huggingface};
use nuzky_mcp::transcript::{
    self, MODELS, VAD_INTEGRITY, download_failed, download_speech, missing_model_bytes, model_path,
};
use nuzky_session::{host::Host, transcripts::TranscriptStore};
use nuzky_vision::models::{self as vision, Model};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, CmdResult, err};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct JobEvent {
    pub id: String,
    #[cfg_attr(
        test,
        ts(
            type = r#""audio" | "proxy" | "matte" | "eyes" | "export" | "captions" | "transcript" | "style" | "vision-models" | "scene-model" | "cover" | "reframe" | "follow" | "faces" | "reels" | "speech-model" | "agent" | "beats" | "zooms""#
        )
    )]
    pub kind: &'static str,
    pub label: String,
    #[cfg_attr(test, ts(type = r#""running" | "done" | "failed" | "cancelled""#))]
    pub status: &'static str,
    pub progress: f32,
    pub phase: Option<String>,
    pub message: Option<String>,
    pub output: Option<String>,
}

pub(crate) struct Reporter {
    app: AppHandle,
    event: JobEvent,
    last: Instant,
    started: Instant,
    _awake: Option<crate::awake::Awake>,
}

/// Work the person may leave the computer to, which keeps it awake until the job ends. Speech recognition downloads its
/// model within its own job.
const KEEPS_AWAKE: [&str; 3] = ["export", "captions", "transcript"];

impl Reporter {
    pub(crate) fn new(app: &AppHandle, id: &str, kind: &'static str, label: String) -> Self {
        log::info!(target: "action", "job {kind} started");
        let event = JobEvent {
            id: id.into(),
            kind,
            label,
            status: "running",
            progress: 0.0,
            phase: None,
            message: None,
            output: None,
        };
        app.emit("job", &event).ok();
        let awake = KEEPS_AWAKE.contains(&kind).then(crate::awake::hold);
        Self { app: app.clone(), event, last: Instant::now(), started: Instant::now(), _awake: awake }
    }

    pub(crate) fn progress(&mut self, p: f32, phase: Option<&str>) {
        let phase_changed = phase.map(String::from) != self.event.phase;
        self.event.progress = p.clamp(0.0, 1.0);
        self.event.phase = phase.map(String::from);
        if phase_changed || self.last.elapsed() > Duration::from_millis(100) {
            self.last = Instant::now();
            self.app.emit("job", &self.event).ok();
        }
    }

    /// A sentence the finished job shows beside its output, such as what an export was drawn without.
    pub(crate) fn note(&mut self, message: Option<String>) {
        self.event.message = message;
    }

    pub(crate) fn finish(mut self, result: anyhow::Result<Option<String>>, cancelled: bool) {
        match result {
            Ok(output) => {
                self.event.status = "done";
                self.event.progress = 1.0;
                self.event.output = output;
            }
            Err(_) if cancelled => self.event.status = "cancelled",
            Err(e) => {
                log::error!(target: "job", "{} failed: {e:#}", self.event.kind);
                self.event.status = "failed";
                self.event.message = Some(format!("{e:#}"));
            }
        }
        log::info!(target: "action", "job {} {}", self.event.kind, self.event.status);
        let error = (self.event.status == "failed").then(|| self.event.message.clone()).flatten();
        let seconds = self.started.elapsed().as_secs_f64();
        crate::telemetry::job(&self.app, self.event.kind, self.event.status, seconds, error);
        crate::export_destination::remember(&self.event);
        self.app.emit("job", &self.event).ok();
    }
}

pub(crate) fn register(app: &AppHandle, id: &str) -> Option<Arc<AtomicBool>> {
    let state = app.state::<AppState>();
    let mut jobs = state.jobs.lock().unwrap();
    if busy(&jobs, id) {
        return None;
    }
    let flag = Arc::new(AtomicBool::new(false));
    jobs.insert(id.to_string(), flag.clone());
    Some(flag)
}

/// Exports run one at a time; captions, transcripts and style learning share one recognition slot. Project work
/// being stopped leaves its slot at once, so the project opened next can start its own: the lock beside the models
/// (`transcript::recognise`) makes recognition wait until the last one has let go.
fn busy(jobs: &HashMap<String, Arc<AtomicBool>>, id: &str) -> bool {
    let kind = id.split(':').next().unwrap_or(id);
    let conflicts = |(running, cancel): (&String, &Arc<AtomicBool>)| {
        let running = running.split(':').next().unwrap_or(running);
        let stopping = PROJECT_WORK.contains(&running) && cancel.load(Ordering::Relaxed);
        match kind {
            "export" => running == "export",
            "captions" | "transcript" | "style" => matches!(running, "captions" | "transcript" | "style") && !stopping,
            "vision-models" | "scene-model" | "cover-pick" | "cover-mask" | "cover-export" | "reframe" | "follow"
            | "faces" | "reels" | "zooms" => running == kind && !stopping,
            // Each one decodes a whole video; the next file waits, so the preview keeps some of the machine.
            "proxy" => running == "proxy",
            "matte" => running == "matte",
            "eyes" => running == "eyes",
            _ => false,
        }
    };
    jobs.contains_key(id) || jobs.iter().any(conflicts)
}

pub(crate) fn unregister(app: &AppHandle, id: &str) {
    app.state::<AppState>().jobs.lock().unwrap().remove(id);
}

/// Work on the open project whose result only that project can take: recognition (files recognised by then keep their
/// transcript), Reframe, following, the face check, picking the cover and finding its person, making reels and finding
/// moments to zoom on.
const PROJECT_WORK: [&str; 9] =
    ["captions", "transcript", "reframe", "follow", "faces", "reels", "cover-pick", "cover-mask", "zooms"];

/// Opening `next` stops the project work of the one open before, so `next` shows none of it, and preparing the sound or
/// finding the beat of files `next` does not have; `prepare_media` stops what else no clip of `next` needs. Exports,
/// downloads and learning the style go on.
pub(crate) fn stop_project_work(state: &AppState, next: &Project) {
    for (id, cancel) in state.jobs.lock().unwrap().iter() {
        let (kind, asset) = id.split_once(':').unwrap_or((id, ""));
        let gone = matches!(kind, "audio" | "beats") && !next.assets.iter().any(|a| a.id == asset);
        if PROJECT_WORK.contains(&kind) || gone {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Decodes the audio of every asset once into the PCM cache used for playback, waveforms, export and
/// captions, cleans the voice of files whose clips ask for it and makes the preview proxies of heavy video.
pub fn prepare_media(state: &AppState, project: &Project) {
    let app = state.app.clone();
    // Missing media waits for relinking, and a source that failed is not retried on every edit.
    for asset in project.assets.iter().filter(|a| has_audio(a) && Path::new(&a.path).is_file()) {
        let path = nuzky_engine::audio::pcm_path(&state.cache_dir, asset);
        if path.exists() || state.audio_failed.lock().unwrap().contains(&path) {
            continue;
        }
        let id = format!("audio:{}", asset.id);
        let Some(flag) = register(&app, &id) else { continue };
        let (app, asset, cache) = (app.clone(), asset.clone(), state.cache_dir.clone());
        std::thread::spawn(move || {
            let mut rep = Reporter::new(&app, &id, "audio", format!("Preparing audio for {}", asset.name));
            let result = ensure_pcm(&cache, &asset, |p| {
                check_cancelled(&flag)?;
                rep.progress(p, None);
                Ok(())
            })
            .map(|_| None);
            let ok = result.is_ok();
            let cancelled = flag.load(Ordering::Relaxed);
            if !ok && !cancelled {
                app.state::<AppState>().audio_failed.lock().unwrap().insert(path.clone());
            }
            rep.finish(result, cancelled);
            unregister(&app, &id);
            if ok {
                app.emit("audio-ready", asset.id.clone()).ok();
            }
            // A project opened meanwhile can use this asset id for another file (a copy keeps the
            // ids), or the project stopped for it opened again; its request found this job running and was skipped,
            // so it is made now.
            let state = app.state::<AppState>();
            let quitting = state.session.lock().unwrap().stopped.load(Ordering::Acquire);
            let again = |a: &Asset| {
                a.id == asset.id && (cancelled && !quitting || nuzky_engine::audio::pcm_path(&cache, a) != path)
            };
            if let Ok(open) = state.project() {
                if open.assets.iter().any(again) {
                    prepare_media(&state, &open);
                } else {
                    ensure_sound(&state, &open);
                }
            }
        });
    }
    ensure_sound(state, project);
    ensure_proxies(state, project);
    ensure_mattes(state, project);
}

/// Finds the person in the frames that clips with a background show (`nuzky_engine::matte`), one file at a time as
/// a job per file; the preview shows them as recorded until then and switches as parts get done. Work no clip needs
/// any more stops (the background turned off, the clip deleted, another project opened); what is done stays. Nothing
/// starts while the person model is missing, and a file that failed is not tried again until the app restarts.
pub(crate) fn ensure_mattes(state: &AppState, project: &Project) {
    ensure_eyes(state, project);
    let app = state.app.clone();
    let missing = nuzky_engine::matte::missing(&state.cache_dir, project);
    let wanted: HashSet<&str> = missing.iter().map(|(asset, _)| asset.path.as_str()).collect();
    for (id, cancel) in state.jobs.lock().unwrap().iter() {
        if id.strip_prefix("matte:").is_some_and(|source| !wanted.contains(source)) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    if missing.is_empty() || nuzky_vision::models::require(nuzky_vision::models::BACKGROUND, &models_dir()).is_err() {
        return;
    }
    for (asset, chunks) in missing {
        if !Path::new(&asset.path).is_file() || state.matte_failed.lock().unwrap().contains(&asset.path) {
            continue;
        }
        let id = format!("matte:{}", asset.path);
        let Some(flag) = register(&app, &id) else { continue };
        let (worker, job, cache) = (app.clone(), id.clone(), state.cache_dir.clone());
        let spawned = std::thread::Builder::new().name("person-matte".into()).spawn(move || {
            let (app, id) = (worker, job);
            let mut rep = Reporter::new(&app, &id, "matte", format!("Finding the person in {}", asset.name));
            let mut drawn = Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                nuzky_vision::matte::prepare_file(&asset, &chunks, &cache, &models_dir(), &flag, &mut |p| {
                    rep.progress(p, None);
                    // A paused preview shows each part as it gets done.
                    if drawn.elapsed() > Duration::from_secs(1) {
                        drawn = Instant::now();
                        app.state::<AppState>().engine.send(crate::engine::Msg::Redraw);
                    }
                })
            }))
            .unwrap_or_else(|p| Err(crashed(&p)));
            let cancelled = flag.load(Ordering::Relaxed);
            if result.is_err() && !cancelled {
                app.state::<AppState>().matte_failed.lock().unwrap().insert(asset.path.clone());
            }
            rep.finish(result.map(|()| None), cancelled);
            unregister(&app, &id);
            let state = app.state::<AppState>();
            state.engine.send(crate::engine::Msg::Redraw);
            // The next file was waiting for this one, or the background came back meanwhile.
            let quitting = state.session.lock().unwrap().stopped.load(Ordering::Acquire);
            if !quitting && let Ok(open) = state.project() {
                ensure_mattes(&state, &open);
            }
        });
        if spawned.is_err() {
            unregister(&app, &id);
        }
    }
}

/// Measures the eyes in the frames that clips with eye contact show (`nuzky_engine::eyes`), as `ensure_mattes` finds
/// the person: a job per file, the preview showing the clips as recorded until each part is done, work no clip needs
/// any more stopped, nothing started while the face models are missing, and a failed file not tried again until the
/// app restarts.
fn ensure_eyes(state: &AppState, project: &Project) {
    let app = state.app.clone();
    let missing = nuzky_engine::eyes::missing(&state.cache_dir, project);
    let wanted: HashSet<&str> = missing.iter().map(|(asset, _)| asset.path.as_str()).collect();
    for (id, cancel) in state.jobs.lock().unwrap().iter() {
        if id.strip_prefix("eyes:").is_some_and(|source| !wanted.contains(source)) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    if missing.is_empty() || nuzky_vision::models::require(nuzky_vision::models::EYES, &models_dir()).is_err() {
        return;
    }
    for (asset, chunks) in missing {
        if !Path::new(&asset.path).is_file() || state.eyes_failed.lock().unwrap().contains(&asset.path) {
            continue;
        }
        let id = format!("eyes:{}", asset.path);
        let Some(flag) = register(&app, &id) else { continue };
        let (worker, job, cache) = (app.clone(), id.clone(), state.cache_dir.clone());
        let spawned = std::thread::Builder::new().name("eye-measure".into()).spawn(move || {
            let (app, id) = (worker, job);
            let mut rep = Reporter::new(&app, &id, "eyes", format!("Measuring the eyes in {}", asset.name));
            let mut drawn = Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                nuzky_vision::eyes::prepare_file(&asset, &chunks, &cache, &models_dir(), &flag, &mut |p| {
                    rep.progress(p, None);
                    if drawn.elapsed() > Duration::from_secs(1) {
                        drawn = Instant::now();
                        app.state::<AppState>().engine.send(crate::engine::Msg::Redraw);
                    }
                })
            }))
            .unwrap_or_else(|p| Err(crashed(&p)));
            let cancelled = flag.load(Ordering::Relaxed);
            if result.is_err() && !cancelled {
                app.state::<AppState>().eyes_failed.lock().unwrap().insert(asset.path.clone());
            }
            rep.finish(result.map(|()| None), cancelled);
            unregister(&app, &id);
            let state = app.state::<AppState>();
            state.engine.send(crate::engine::Msg::Redraw);
            let quitting = state.session.lock().unwrap().stopped.load(Ordering::Acquire);
            if !quitting && let Ok(open) = state.project() {
                ensure_eyes(&state, &open);
            }
        });
        if spawned.is_err() {
            unregister(&app, &id);
        }
    }
}

/// Prepares the sound clips play with their Voice settings, once per file, as a job per file and kind: `voice:`
/// cleans it, `dereverb:` takes the reverb out (and cleans that when a clip also cleans the voice), `level:` measures
/// the loudness of what is ready for Match loudness and Even out volume. Playback switches to each as it is ready;
/// after each job the open project is looked at again, so measuring follows the sound it measures. Work no clip needs
/// any more (a setting turned off, the clip deleted, another project opened) stops.
fn ensure_sound(state: &AppState, project: &Project) {
    let app = state.app.clone();
    for (kind, label) in [("voice", "Cleaning voice"), ("dereverb", "Reducing echo"), ("level", "Measuring loudness")] {
        let wanted = wanted_sound(project, kind);
        for (id, cancel) in state.jobs.lock().unwrap().iter() {
            if id.strip_prefix(&format!("{kind}:")).is_some_and(|asset| !wanted.contains_key(asset)) {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        for asset in project.assets.iter().filter(|a| wanted.contains_key(a.id.as_str()) && has_audio(a)) {
            if !Path::new(&asset.path).is_file() {
                continue;
            }
            let failed = state.audio_failed.lock().unwrap();
            let work: Vec<_> = wanted[asset.id.as_str()]
                .iter()
                .filter_map(|&chain| {
                    let cache = chain.path(&state.cache_dir, asset);
                    let path = if kind == "level" { nuzky_engine::level::blocks_path(&cache) } else { cache.clone() };
                    (!path.exists() && !failed.contains(&path) && (kind != "level" || cache.exists()))
                        .then_some((chain, path))
                })
                .collect();
            drop(failed);
            let Some((_, path)) = work.first() else { continue };
            let mut path = path.clone();
            let id = format!("{kind}:{}", asset.id);
            let Some(flag) = register(&app, &id) else { continue };
            let (worker, job, asset, cache) = (app.clone(), id.clone(), asset.clone(), state.cache_dir.clone());
            let spawned = std::thread::Builder::new().name(kind.into()).spawn(move || {
                let (app, id) = (worker, job);
                let mut rep = Reporter::new(&app, &id, "audio", format!("{label} in {}", asset.name));
                // A step no clip needs any more, as cleaning once Clean voice is off while Reduce echo stays, is
                // left out, or stops as if cancelled; what is still needed starts again after the job.
                let needed = |chain: &Chain| {
                    app.state::<AppState>().project().is_ok_and(|open| {
                        wanted_sound(&open, kind).get(&asset.id).is_some_and(|chains| chains.contains(chain))
                    })
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    for (index, (chain, output)) in work.iter().enumerate() {
                        if !needed(chain) {
                            continue;
                        }
                        path = output.clone();
                        check_cancelled(&flag)?;
                        let mut asked = Instant::now();
                        let progress = |p| {
                            if asked.elapsed() > Duration::from_millis(500) {
                                asked = Instant::now();
                                if !needed(chain) {
                                    flag.store(true, Ordering::Relaxed);
                                }
                            }
                            check_cancelled(&flag)?;
                            rep.progress((index as f32 + p) / work.len() as f32, None);
                            Ok(())
                        };
                        if kind == "level" {
                            nuzky_engine::level::ensure_blocks(&chain.path(&cache, &asset), progress)?;
                        } else {
                            chain.ensure(&cache, &asset, progress)?;
                        }
                    }
                    check_cancelled(&flag)
                }))
                .unwrap_or_else(|p| Err(crashed(&p)));
                let cancelled = flag.load(Ordering::Relaxed);
                if result.is_err() && !cancelled {
                    app.state::<AppState>().audio_failed.lock().unwrap().insert(path);
                }
                rep.finish(result.map(|_| None), cancelled);
                unregister(&app, &id);
                let state = app.state::<AppState>();
                if let Ok(open) = state.project() {
                    ensure_sound(&state, &open);
                }
            });
            if spawned.is_err() {
                unregister(&app, &id);
            }
        }
    }
}

/// What the clips of `project` need of the `kind` of preparation, per file: the chains to make, or for `level` the
/// chains to measure. Taking the reverb out comes before cleaning what is left, as a step of its own.
fn wanted_sound(project: &Project, kind: &str) -> HashMap<String, Vec<Chain>> {
    let mut wanted: HashMap<String, Vec<Chain>> = HashMap::new();
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
        let (mut chains, blocks) = chains(clip);
        chains.retain(|chain| match kind {
            "voice" => !chain.dereverb && chain.clean_voice,
            "dereverb" => chain.dereverb,
            _ => blocks,
        });
        if chains.is_empty() {
            continue;
        }
        if kind == "dereverb" {
            chains.insert(0, Chain { dereverb: true, clean_voice: false });
        }
        let work = wanted.entry(asset_id.clone()).or_default();
        for chain in chains {
            if !work.contains(&chain) {
                work.push(chain);
            }
        }
    }
    wanted
}

/// Makes the preview proxy of each video that decodes slowly (`nuzky_engine::proxy`), one file at a time; the
/// preview switches to it once it is there. Jobs are per file. A file that leaves the project stops its proxy,
/// and starts it again when it comes back. One that failed, or that the user stopped (`cancel_job`), is not
/// tried again until the app restarts.
fn ensure_proxies(state: &AppState, project: &Project) {
    let app = state.app.clone();
    let wanted: HashSet<&str> = project.assets.iter().map(|a| a.path.as_str()).collect();
    for (id, cancel) in state.jobs.lock().unwrap().iter() {
        if id.strip_prefix("proxy:").is_some_and(|source| !wanted.contains(source)) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    for asset in project.assets.iter().filter(|a| a.kind == AssetKind::Video && Path::new(&a.path).is_file()) {
        let path = proxy::proxy_path(&state.cache_dir, Path::new(&asset.path));
        if path.exists() || state.proxy_skipped.lock().unwrap().contains(&path) {
            continue;
        }
        let id = format!("proxy:{}", asset.path);
        let Some(flag) = register(&app, &id) else { continue };
        let (worker, job, asset, cache) = (app.clone(), id.clone(), asset.clone(), state.cache_dir.clone());
        let spawned = std::thread::Builder::new().name("preview-proxy".into()).spawn(move || {
            let (app, id) = (worker, job);
            let source = PathBuf::from(&asset.path);
            let skip = |path| app.state::<AppState>().proxy_skipped.lock().unwrap().insert(path);
            // Video that decodes fast enough needs none; a file that cannot be read shows its error in the preview.
            if !proxy::wanted(&source).unwrap_or(false) {
                skip(path);
            } else {
                let mut rep = Reporter::new(&app, &id, "proxy", format!("Preparing preview of {}", asset.name));
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    proxy::ensure_proxy(&cache, &source, |p| {
                        check_cancelled(&flag)?;
                        rep.progress(p, None);
                        Ok(())
                    })
                }))
                .unwrap_or_else(|p| Err(crashed(&p)));
                let cancelled = flag.load(Ordering::Relaxed);
                if result.is_err() && !cancelled {
                    skip(path);
                }
                rep.finish(result.map(|_| None), cancelled);
            }
            unregister(&app, &id);
            // The next file was waiting for this one, unless the app is quitting.
            let state = app.state::<AppState>();
            let quitting = state.session.lock().unwrap().stopped.load(Ordering::Acquire);
            if !quitting && let Ok(open) = state.project() {
                ensure_proxies(&state, &open);
            }
        });
        if spawned.is_err() {
            unregister(&app, &id);
        }
    }
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    /// Short side in pixels: 720, 1080, 1440 or 2160.
    pub resolution: u32,
    pub fps: u32,
    /// "high" | "recommended" | "small"
    pub quality: Quality,
    /// Delivery format and -14 LUFS sound level. Resolution must match the preset; YouTube and
    /// Shorts accept fps up to 60, the others require 30.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub preset: Option<Delivery>,
    /// Also save the captions beside the video as `.srt` files, one per language (`subtitles::files`).
    #[serde(default)]
    pub srt: bool,
    /// Also save the YouTube chapters beside the video (`chapters::file_path`).
    #[serde(default)]
    pub chapters: bool,
    /// HDR: 10-bit HEVC in HLG, keeping the light of HDR footage (`ExportOptions::hdr`).
    #[serde(default)]
    pub hdr: bool,
    /// Only the sound, in the format the path's extension names (`ExportOptions::audio_only`); the picture settings
    /// are not used.
    #[serde(default)]
    pub audio_only: bool,
    /// How loud the sound alone goes out.
    #[serde(default)]
    pub audio_loudness: AudioLoudness,
    /// Only this part of the timeline (`ExportOptions::range`); absent is all of it. Takes no `.srt` or chapters.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub range: Option<TimeRange>,
}

impl ExportRequest {
    fn options(&self, replace_existing: bool) -> ExportOptions {
        ExportOptions {
            crf: self.quality.crf(),
            replace_existing,
            resolution: Some(self.resolution),
            fps: Some(self.fps),
            delivery: self.preset,
            hdr: self.hdr,
            audio_only: self.audio_only,
            audio_loudness: self.audio_loudness,
            range: self.range,
            ..ExportOptions::default()
        }
    }
}

/// Without confirmed replacement, an existing destination fails before any work starts.
pub(crate) fn check_destination(out: &Path, replace_existing: bool) -> Result<(), String> {
    if !replace_existing && out.symlink_metadata().is_ok() {
        let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("DESTINATION_EXISTS: {name} already exists"));
    }
    Ok(())
}

pub fn start_export(
    app: &AppHandle,
    out: PathBuf,
    request: ExportRequest,
    replace_existing: bool,
    replace_credits: bool,
    (replace_captions, replace_chapters): (bool, bool),
    expected_epoch: Option<&str>,
) -> Result<String, String> {
    check_destination(&out, replace_existing)?;
    let state = app.state::<AppState>();
    let host = crate::lock_session(&state.session, expected_epoch)?.host.clone();
    let session = host.session.state().map_err(crate::err)?;
    let project = session.project;
    // What this cut teaches is checked against the project as exported, with the AI runs before it. A part of the
    // timeline is not the creator's cut.
    let moment = match request.range {
        None => nuzky_mcp::style::moment(&host.session, project.clone(), session.open_run.is_some(), false),
        Some(_) => Ok(None),
    };
    let transcripts = host.transcripts.clone();
    drop(host);
    if project.duration_us() <= 0 {
        return Err("Add something to the timeline before exporting.".into());
    }
    // CC BY sounds and footage bring a credits file beside the video; replacing one there is asked on its own.
    let credits = nuzky_engine::credits::credits_path(&out);
    if nuzky_engine::credits::credits(&project).is_some() && !replace_credits && credits.symlink_metadata().is_ok() {
        let name = credits.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("CREDITS_EXIST: {name} already exists"));
    }
    let captions = if request.srt { caption_files(&project, &transcripts, &out)? } else { Vec::new() };
    let chapters = if request.chapters { Some(chapters_file(&project, &transcripts, &out)?) } else { None };
    let unasked = captions.iter().filter(|_| !replace_captions).chain(chapters.iter().filter(|_| !replace_chapters));
    check_captions(&unasked.cloned().collect::<Vec<_>>())?;
    let options = ExportOptions {
        replace_credits,
        captions,
        chapters,
        replace_captions,
        replace_chapters,
        ..request.options(replace_existing)
    };
    check_options(&project, &options).map_err(|e| e.to_string())?;
    nuzky_engine::export::sound_format(&out, &options).map_err(|e| e.to_string())?;
    let id = format!("export:{}", new_id());
    let cancel = register(app, &id).ok_or("An export is already running")?;
    let (app, cache, job_id) = (app.clone(), state.cache_dir.clone(), id.clone());
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut rep = Reporter::new(&app, &job_id, "export", format!("Exporting {name}"));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // Clips with a background need the person found in every frame they show first, and the model that
                // finds them.
                if !options.audio_only && !nuzky_engine::matte::prepared(&cache, &project) {
                    let prepared = prepare_mattes(&project, &cache, &cancel, &mut rep);
                    refresh_mattes(&app);
                    prepared?;
                }
                export(&project, &cache, &out, &options, &cancel, |p| {
                    rep.progress(p.fraction, Some(p.phase.label()));
                })
            }))
            .unwrap_or_else(|p| Err(crashed(&p)));
            let cancelled = cancel.load(Ordering::Relaxed);
            let done = result.is_ok() && !cancelled;
            let without = result.as_ref().map_or(&[][..], |measured| &measured.drawn_without[..]);
            let mut notes = Vec::new();
            if !without.is_empty() {
                let issues = nuzky_engine::plugin_effects::issues(&project);
                notes.push(nuzky_engine::plugin_effects::exported_without(without, &issues));
            }
            let luts = nuzky_engine::color::missing_luts(&project, nuzky_engine::color::luts_dir().as_deref());
            if result.is_ok() && !options.audio_only && !luts.is_empty() {
                notes.push(nuzky_engine::color::exported_without_luts(&luts));
            }
            if !notes.is_empty() {
                rep.note(Some(notes.join(" ")));
            }
            rep.finish(result.map(|_| Some(out.to_string_lossy().into_owned())), cancelled);
            unregister(&app, &job_id);
            // Learned after the export is over, so it never holds the export up.
            if done {
                crate::style::learn(moment, transcripts);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// The project's captions as `.srt` files beside `base`, named as `subtitles::files` names them.
pub(crate) fn caption_files(
    project: &Project,
    transcripts: &TranscriptStore,
    base: &Path,
) -> Result<Vec<(PathBuf, String)>, String> {
    // Unknown, as when a file was moved, only leaves the language out of the name.
    let speech = crate::transcripts::heard_language(project, transcripts).unwrap_or_else(|e| {
        log::warn!("The language of the speech is unknown: {e:#}");
        None
    });
    Ok(nuzky_engine::subtitles::files(project, speech.as_deref(), base))
}

/// The YouTube chapters of the project as the file beside `base` holds them.
fn chapters_file(project: &Project, transcripts: &TranscriptStore, base: &Path) -> Result<(PathBuf, String), String> {
    let derived = nuzky_mcp::transcript::derive(project, transcripts).map_err(|e| format!("{e:#}"))?;
    let list = nuzky_mcp::chapters::list(project, &derived);
    if list.chapters.is_empty() {
        return Err("There are no chapters to save. Suggest them in the Transcript tab first.".into());
    }
    let text = nuzky_engine::chapters::file_text(&list).ok_or_else(|| list.problem.unwrap_or_default())?;
    Ok((nuzky_engine::chapters::file_path(base), text))
}

/// Captions and chapters files that are already there are replaced only once someone said so, as the credits are.
fn check_captions(files: &[(PathBuf, String)]) -> Result<(), String> {
    let name = |path: &PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let existing: Vec<String> =
        files.iter().filter(|(path, _)| path.symlink_metadata().is_ok()).map(|(p, _)| name(p)).collect();
    match existing.len() {
        0 => Ok(()),
        1 => Err(format!("CAPTIONS_EXIST: {} already exists", existing[0])),
        _ => Err(format!("CAPTIONS_EXIST: {} already exist", existing.join(" and "))),
    }
}

/// Saves only the captions, as `.srt` files beside `base` (`reel.srt`, or `reel.cs.srt` and `reel.en.srt`), and
/// returns where. An existing file is replaced only with `replace_existing`.
pub fn export_captions(
    app: &AppHandle,
    base: PathBuf,
    replace_existing: bool,
    expected_epoch: Option<&str>,
) -> Result<Vec<String>, String> {
    let state = app.state::<AppState>();
    let host = crate::lock_session(&state.session, expected_epoch)?.host.clone();
    let project = host.session.state().map_err(crate::err)?.project;
    let files = caption_files(&project, &host.transcripts, &base)?;
    if files.is_empty() {
        return Err("There are no captions to save. Make them in the Captions tab first.".into());
    }
    if !replace_existing {
        check_captions(&files)?;
    }
    nuzky_engine::subtitles::write(&files, replace_existing).map_err(|e| format!("{e:#}"))?;
    Ok(files.into_iter().map(|(path, _)| path.to_string_lossy().into_owned()).collect())
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModel {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: u32,
    pub downloaded: bool,
}

#[tauri::command]
pub fn speech_models() -> Vec<SpeechModel> {
    speech_models_in(&models_dir())
}

fn speech_models_in(dir: &Path) -> Vec<SpeechModel> {
    MODELS
        .iter()
        .map(|(id, label, integrity)| SpeechModel {
            id,
            label,
            size_mb: mb(integrity.size),
            downloaded: std::fs::metadata(dir.join(format!("ggml-{id}.bin")))
                .is_ok_and(|file| file.is_file() && file.len() == integrity.size),
        })
        .collect()
}

/// Deletes a downloaded speech model, and what was downloaded of it, to free its space; the next transcript with it
/// downloads it again. Refused while speech is recognised, here or in another Nuzky process, or a model downloads.
#[tauri::command]
pub async fn remove_speech_model(app: AppHandle, id: String) -> CmdResult<Vec<SpeechModel>> {
    let id = MODELS.iter().find(|(model, ..)| *model == id).map(|(id, ..)| *id).ok_or("Unknown speech model")?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = state.session.lock().unwrap().host.clone();
        // Held while the files go, so no recognition or download in this app starts in between.
        let jobs = state.jobs.lock().unwrap();
        let mut kinds = jobs.keys().map(|id| id.split(':').next().unwrap_or(id)).chain(host.jobs.running());
        let busy = |kind: &str| matches!(kind, "captions" | "transcript" | "transcription" | "style" | "speech-model");
        if let Some(kind) = kinds.find(|kind| busy(kind)) {
            return Err(if kind == "speech-model" {
                "MODEL_IN_USE: Wait for the speech model download to finish, then remove the model.".into()
            } else {
                "MODEL_IN_USE: Wait for speech recognition to finish, then remove the model.".into()
            });
        }
        let dir = models_dir();
        // Recognition anywhere on this computer holds this lock, the CLI's and agents' too.
        let _slot = match std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(".recognition.lock"))
        {
            Ok(lock) => match lock.try_lock() {
                Ok(()) => Some(lock),
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err("MODEL_IN_USE: Wait for speech recognition to finish, then remove the model.".into());
                }
                Err(std::fs::TryLockError::Error(_)) => None,
            },
            Err(_) => None,
        };
        remove_speech_files(&dir, id).map_err(err)?;
        drop(jobs);
        Ok(speech_models_in(&dir))
    })
    .await
    .map_err(err)?
}

/// Removes speech model `id` and its partial downloads from `dir`. Once no speech model is left, the voice detector
/// and the word timing models go too: only recognition uses them, and it downloads them again when needed.
fn remove_speech_files(dir: &Path, id: &str) -> std::io::Result<()> {
    let remove = |file: &str| -> std::io::Result<()> {
        let partial = format!("{file}.");
        for entry in std::fs::read_dir(dir)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = name == file || (name.starts_with(&partial) && name.ends_with(".part"));
            if ours && entry.file_type()?.is_file() {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    };
    if !dir.is_dir() {
        return Ok(());
    }
    remove(&format!("ggml-{id}.bin"))?;
    if MODELS.iter().all(|(id, ..)| !dir.join(format!("ggml-{id}.bin")).exists()) {
        remove(VAD_MODEL)?;
        for model in nuzky_analysis::ALIGN_MODELS {
            remove(model.file)?;
        }
    }
    Ok(())
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSetupModel {
    pub id: &'static str,
    /// What is left of the model's own file.
    pub missing_mb: u32,
}

/// What `start_speech_setup` would still download in a language, part by part, so Get set up can say what its
/// Download size is made of: the model picked, the voice detector and the language's word timing model.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSetup {
    /// Recognition runs on the GPU: Metal on macOS, Vulkan on Linux and Windows.
    pub gpu: bool,
    /// None when the language has no word timing model, so its word times are estimates.
    pub word_timing_mb: Option<u32>,
    pub word_timing_missing_mb: u32,
    pub voice_detector_missing_mb: u32,
    pub models: Vec<SpeechSetupModel>,
}

/// Bytes in MB, never 0 while bytes are left, so Download stays offered for the last half MB.
fn mb(bytes: u64) -> u32 {
    match bytes {
        0 => 0,
        bytes => ((bytes as f64 / 1_048_576.0).round() as u32).max(1),
    }
}

/// Where recognition runs, as Get set up shows it. With `NUZKY_TEST_SPEECH_CPU` a debug build shows the processor, so
/// the UI flows check a computer without a GPU on any machine; recognition itself does not change.
fn speech_on_gpu() -> bool {
    #[cfg(debug_assertions)]
    if std::env::var_os("NUZKY_TEST_SPEECH_CPU").is_some() {
        return false;
    }
    nuzky_analysis::use_gpu()
}

#[tauri::command]
pub async fn speech_setup(language: String) -> SpeechSetup {
    let align = nuzky_analysis::align_model(&language);
    SpeechSetup {
        gpu: speech_on_gpu(),
        word_timing_mb: align.map(|model| mb(model.size)),
        word_timing_missing_mb: align
            .map_or(0, |model| mb(missing_model_bytes(&models_dir().join(model.file), model.size))),
        voice_detector_missing_mb: mb(missing_model_bytes(&models_dir().join(VAD_MODEL), VAD_INTEGRITY.size)),
        models: MODELS
            .iter()
            .map(|(id, .., integrity)| SpeechSetupModel {
                id,
                missing_mb: mb(missing_model_bytes(&model_path(id), integrity.size)),
            })
            .collect(),
    }
}

fn missing_setup_bytes(id: &str, language: &str, model_size: u64) -> u64 {
    missing_model_bytes(&model_path(id), model_size)
        + missing_model_bytes(&models_dir().join(VAD_MODEL), VAD_INTEGRITY.size)
        + nuzky_analysis::align_model(language)
            .map_or(0, |model| missing_model_bytes(&models_dir().join(model.file), model.size))
}

fn free_bytes(path: &Path) -> Option<u64> {
    #[cfg(debug_assertions)]
    if let Some(mb) = std::env::var("NUZKY_TEST_FREE_MB").ok().and_then(|value| value.parse::<u64>().ok()) {
        return Some(mb * 1_048_576);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let existing = path.ancestors().find(|ancestor| ancestor.exists())?;
        let path = std::ffi::CString::new(existing.as_os_str().as_bytes()).ok()?;
        let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: path is NUL-terminated and stats points to writable storage of the required size.
        if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: statvfs initialized stats on success.
        let stats = unsafe { stats.assume_init() };
        #[allow(clippy::unnecessary_cast, reason = "statvfs field widths differ between Unix targets")]
        Some(stats.f_bavail as u64 * stats.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let existing = path.ancestors().find(|ancestor| ancestor.exists())?;
        let wide: Vec<u16> = existing.as_os_str().encode_wide().chain([0]).collect();
        let mut available = 0u64;
        // SAFETY: wide is NUL-terminated, available is writable, and the two totals may be null.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(available)
    }
}

#[tauri::command]
pub fn start_speech_setup(app: AppHandle, model: String, language: String) -> Result<String, String> {
    let Some((.., integrity)) = MODELS.iter().find(|(id, ..)| *id == model) else {
        return Err("Unknown speech model".into());
    };
    nuzky_analysis::check_language(&language).map_err(crate::err)?;
    let missing = missing_setup_bytes(&model, &language, integrity.size);
    if let Some(free) = free_bytes(&models_dir())
        && missing > free
    {
        return Err(format!("NO_SPACE: {} MB", (missing - free).div_ceil(1_048_576)));
    }
    let id = "speech-model:setup".to_owned();
    let cancel = register(&app, &id).ok_or("The speech model is already downloading")?;
    let (worker_app, job_id) = (app.clone(), id.clone());
    let speech_size = integrity.size;
    let spawn = std::thread::Builder::new().name("speech-model-setup".into()).spawn(move || {
        let mut rep = Reporter::new(&worker_app, &job_id, "speech-model", "Speech model".into());
        let align = nuzky_analysis::align_model(&language);
        let speech_bytes = speech_size + VAD_INTEGRITY.size;
        let total = (speech_bytes + align.map_or(0, |model| model.size)) as f32;
        let result = download_speech(&model, &cancel, |value, phase| {
            let (offset, size) =
                if phase == "Downloading speech model" { (0, speech_size) } else { (speech_size, VAD_INTEGRITY.size) };
            rep.progress((offset as f32 + value * size as f32) / total, Some(phase));
        })
        .and_then(|_| {
            if let Some(model) = align {
                let url = huggingface(model.url);
                let integrity = Integrity { size: model.size, sha256: model.sha256 };
                model_download::download(&url, &models_dir().join(model.file), integrity, &cancel, |value| {
                    rep.progress(
                        (speech_bytes as f32 + value * model.size as f32) / total,
                        Some("Downloading word timing model"),
                    );
                })
                .map_err(|error| download_failed(error, "word timing model"))?;
            }
            Ok(None)
        });
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker_app, &job_id);
    });
    if let Err(error) = spawn {
        unregister(&app, &id);
        return Err(format!("Starting the speech model download: {error}"));
    }
    Ok(id)
}

/// The sets of models that finding the person behind the project's clip backgrounds and measuring the eyes of its
/// clips with eye contact still need, with what they are called: each set whose work is not done and that is not
/// installed.
fn models_to_get(project: &Project, cache: &Path) -> Vec<(&'static [Model], &'static str)> {
    let dir = models_dir();
    let mattes = !nuzky_engine::matte::missing(cache, project).is_empty();
    let eyes = !nuzky_engine::eyes::missing(cache, project).is_empty();
    [(mattes, vision::BACKGROUND, "person model"), (eyes, vision::EYES, "face models")]
        .into_iter()
        .filter(|&(needed, set, _)| needed && !vision::missing(set, &dir).is_empty())
        .map(|(_, set, what)| (set, what))
        .collect()
}

/// Finds the person behind whom the project's clip backgrounds go and measures the eyes of its clips with eye
/// contact, downloading the person and face models first when they need them, so an export or a cover has them as
/// the preview shows them.
pub(crate) fn prepare_mattes(
    project: &Project,
    cache: &Path,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<()> {
    if nuzky_engine::matte::prepared(cache, project) {
        return Ok(());
    }
    let sets = models_to_get(project, cache);
    // Models that could not run are not worth downloading.
    if !sets.is_empty() {
        nuzky_vision::runtime::require()?;
    }
    for (set, what) in sets {
        let phase = format!("Downloading the {what}");
        nuzky_mcp::vision_models::download_models(set, false, &phase, cancel, |value, phase| {
            rep.progress(value, Some(phase))
        })
        .map_err(|error| download_failed(error, what))?;
    }
    nuzky_vision::matte::prepare(project, cache, &models_dir(), cancel, &mut |p| {
        rep.progress(p, Some("Finding the person"))
    })
}

/// After an export or a recap got models or found the person, also when it stopped partway: the open project's
/// preview finds the person with them, and a paused one shows what was found.
pub(crate) fn refresh_mattes(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(open) = state.project() {
        ensure_mattes(&state, &open);
    }
    state.engine.send(crate::engine::Msg::Redraw);
}

/// The models exporting the open project downloads before it renders: the person model of its clip backgrounds, the
/// face models of its eye contact and their size. Neither when ONNX Runtime cannot load, as the export then downloads
/// nothing and fails saying why.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportModels {
    pub background: bool,
    pub eyes: bool,
    pub size_mb: u64,
}

/// What an export of the open project would download first, for the export dialog to say so. Async, so loading ONNX
/// Runtime the first time never holds up the window.
#[tauri::command]
pub async fn export_models(app: AppHandle, expected_epoch: Option<String>) -> Result<ExportModels, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = crate::lock_session(&state.session, expected_epoch.as_deref())?.host.clone();
        let project = host.session.state().map_err(crate::err)?.project;
        let sets = models_to_get(&project, &state.cache_dir);
        if sets.is_empty() || nuzky_vision::runtime::require().is_err() {
            return Ok(ExportModels::default());
        }
        let dir = models_dir();
        let bytes: u64 = sets.iter().flat_map(|(set, _)| vision::missing(set, &dir)).map(|m| m.size).sum();
        Ok(ExportModels {
            background: sets.iter().any(|(set, _)| *set == vision::BACKGROUND),
            eyes: sets.iter().any(|(set, _)| *set == vision::EYES),
            size_mb: bytes.div_ceil(1_000_000),
        })
    })
    .await
    .map_err(crate::err)?
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VisionModels {
    /// Download size of what is missing.
    pub size_mb: u64,
    pub downloaded: bool,
    /// Why covers cannot run on this computer at all, so nothing should be downloaded.
    pub unavailable: Option<String>,
}

/// The models of a set: "background" for a clip's background, "eyes" for its eye contact, "reframe" for following the
/// face, otherwise every model, which covers need.
fn vision_set(set: Option<&str>) -> &'static [nuzky_vision::models::Model] {
    match set {
        Some("background") => nuzky_vision::models::BACKGROUND,
        Some("eyes") => nuzky_vision::models::EYES,
        Some("reframe") => nuzky_vision::models::REFRAME,
        _ => nuzky_vision::models::ALL,
    }
}

/// The face and subject models covers need, or the person model of a clip's background: whether they can run,
/// are installed and what is left to get. Async, so loading ONNX Runtime the first time never holds up the window.
#[tauri::command]
pub async fn vision_models(set: Option<String>) -> VisionModels {
    let missing = nuzky_vision::models::missing(vision_set(set.as_deref()), &models_dir());
    VisionModels {
        size_mb: missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000),
        downloaded: missing.is_empty(),
        unavailable: nuzky_vision::runtime::require().err().map(|e| format!("{e:#}")),
    }
}

/// Downloads the missing models of the set as one job, each checked against its pinned SHA-256; `repair` also
/// downloads again the installed ones whose contents are damaged. Then finds the person for backgrounds that
/// waited for the model.
#[tauri::command]
pub fn start_vision_models(app: AppHandle, repair: Option<bool>, set: Option<String>) -> Result<String, String> {
    nuzky_vision::runtime::require().map_err(|e| format!("{e:#}"))?;
    let id = format!("vision-models:{}", new_id());
    let cancel = register(&app, &id).ok_or("The cover models are already downloading")?;
    let (worker_app, job_id) = (app.clone(), id.clone());
    let spawn = std::thread::Builder::new().name("vision-models".into()).spawn(move || {
        let (label, phase) = match set.as_deref() {
            Some("background") => ("Person model", "Downloading the person model"),
            Some("eyes") => ("Face models", "Downloading the face models"),
            Some("reframe") => ("Face model", "Downloading the face model"),
            _ => ("Cover models", "Downloading cover models"),
        };
        let mut rep = Reporter::new(&worker_app, &job_id, "vision-models", label.into());
        let list = vision_set(set.as_deref());
        let result =
            nuzky_mcp::vision_models::download_models(list, repair == Some(true), phase, &cancel, |value, phase| {
                rep.progress(value, Some(phase))
            })
            .map_err(|error| download_failed(error, &label.to_lowercase()));
        let done = result.is_ok();
        rep.finish(result.map(|()| None), cancel.load(Ordering::Relaxed));
        unregister(&worker_app, &job_id);
        let state = worker_app.state::<AppState>();
        if done && let Ok(open) = state.project() {
            ensure_mattes(&state, &open);
        }
    });
    if let Err(error) = spawn {
        unregister(&app, &id);
        return Err(format!("Starting the cover model download: {error}"));
    }
    Ok(id)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionRequest {
    pub model: String,
    /// ISO code such as "cs", or "auto".
    pub language: String,
    pub style: TextStyle,
    /// Entry and exit animations of every caption, from the caption style.
    #[serde(default)]
    pub anim_in: Option<Animation>,
    #[serde(default)]
    pub anim_out: Option<Animation>,
    /// Most words on screen at once (reels use 1–3); `None` uses phrase grouping,
    /// capped by PHRASE_MAX_WORDS and PHRASE_MAX_CHARS unless a limit is supplied.
    #[serde(default)]
    pub max_words: Option<u8>,
    /// Most characters per caption; `None` uses the phrase limit of 42.
    #[serde(default)]
    pub max_chars: Option<u8>,
    /// Makes captions only over these clips, keeping the other captions; `None` captions the whole video.
    #[serde(default)]
    pub clip_ids: Option<Vec<String>>,
}

const PHRASE_MAX_WORDS: usize = 12;
const GONE: &str = "A selected clip was removed. Select the clips again.";
const PHRASE_MAX_CHARS: usize = 42;

impl CaptionRequest {
    fn grouping(&self) -> CaptionGrouping {
        grouping(self.max_words, self.max_chars)
    }
}

/// What Generate captions: the timeline ranges of the clips `clip_ids`, or the whole video, and the heard files there,
/// which it transcribes first when they have no transcript. Caption style tiles show what it would make from the same.
pub(crate) struct CaptionScope {
    pub ranges: Option<Vec<TimeRange>>,
    pub heard: HashSet<String>,
}

pub(crate) fn caption_scope(project: &Project, clip_ids: Option<&[String]>) -> anyhow::Result<CaptionScope> {
    Ok(match clip_ids {
        Some(ids) => {
            let ranges = transcript::clip_ranges(project, ids).context(GONE)?;
            CaptionScope { heard: transcript::heard_assets_in(project, &ranges), ranges: Some(ranges) }
        }
        None => CaptionScope { ranges: None, heard: transcript::heard_assets(project) },
    })
}

impl CaptionScope {
    /// Every heard file it captions has a transcript.
    pub(crate) fn ready(&self, derived: &transcript::Derived) -> bool {
        derived.untranscribed.iter().all(|id| !self.heard.contains(id))
    }
}

/// How Generate groups words into captions: at most `max_words` and `max_chars`, whole phrases without them.
pub(crate) fn grouping(max_words: Option<u8>, max_chars: Option<u8>) -> CaptionGrouping {
    CaptionGrouping {
        max_words: max_words.map(usize::from).unwrap_or(PHRASE_MAX_WORDS),
        max_chars: max_chars.map(usize::from).unwrap_or(PHRASE_MAX_CHARS),
        ..CaptionGrouping::default()
    }
}

/// What a recognition job does; captions are built from the words once they are all there.
struct SpeechRequest {
    model: String,
    language: String,
    /// Recognise every heard file again, not only those without a transcript.
    refresh: bool,
    captions: Option<CaptionRequest>,
}

#[tauri::command]
pub fn start_reframe(
    app: AppHandle,
    width: u32,
    height: u32,
    clip_ids: Option<Vec<String>>,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let (host, view) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        (Arc::downgrade(&current.host), current.host.session.state().map_err(crate::err)?)
    };
    let project = view.project;
    nuzky_vision::runtime::require().map_err(crate::err)?;
    let id = format!("reframe:{}", new_id());
    let cancel = register(&app, &id).ok_or("Reframe is already running")?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("reframe".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "reframe", "Following the face".into());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            nuzky_mcp::vision_models::download_models(
                nuzky_vision::models::REFRAME,
                false,
                "Downloading the face model",
                &cancel,
                |value, phase| rep.progress(value, Some(phase)),
            )?;
            let result = nuzky_vision::reframe::reframe(
                &project,
                &models_dir(),
                (width, height),
                clip_ids.as_deref(),
                &cancel,
                &mut |p| rep.progress(p, Some("Following the face")),
            )?;
            check_cancelled(&cancel)?;
            let state = worker.state::<AppState>();
            let current = state.session.lock().unwrap();
            const SWITCHED: &str = "Another project was opened, so the reframe result was not applied.";
            anyhow::ensure!(host.ptr_eq(&Arc::downgrade(&current.host)), SWITCHED);
            let edited = current
                .host
                .session
                .edit(
                    result.commands,
                    None,
                    nuzky_session::Expect { revision: Some(view.stamp.revision), speech_layout_key: None },
                )
                .map_err(|error| {
                    if error.to_string().starts_with("STALE_REVISION") {
                        anyhow::anyhow!("The project changed while following the face. Reframe again.")
                    } else {
                        error
                    }
                })?;
            if let Ok(snap) = current.snapshot(Vec::new()) {
                worker.emit("project-changed", snap).ok();
            }
            // The step to undo, or none when the clips were already placed so.
            let step = (edited.stamp.revision != view.stamp.revision).then_some(&edited.stamp);
            Ok(Some(
                serde_json::json!({"width":width, "height":height,
                "followed":result.followed.len(), "centred":result.centred.len(),
                "revision":step.map(|s| s.revision), "sessionEpoch":step.map(|s| &s.session_epoch)})
                .to_string(),
            ))
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Starting reframe: {error}"));
    }
    Ok(id)
}

/// Follows what the user boxed in a video clip's picture at `at_us` (`region` in fractions of the upright picture)
/// and places the clip to keep it in the frame, as one undo step.
#[tauri::command]
pub fn start_follow(
    app: AppHandle,
    clip_id: String,
    at_us: i64,
    region: [f32; 4],
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let (host, view) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        (Arc::downgrade(&current.host), current.host.session.state().map_err(crate::err)?)
    };
    let project = view.project;
    let id = format!("follow:{}", new_id());
    let cancel = register(&app, &id).ok_or("Following is already running")?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("follow".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "follow", "Following".into());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let followed = nuzky_vision::follow::follow(&project, &clip_id, at_us, region, &cancel, &mut |p| {
                rep.progress(p, Some("Following"))
            })?;
            check_cancelled(&cancel)?;
            let state = worker.state::<AppState>();
            let current = state.session.lock().unwrap();
            const SWITCHED: &str = "Another project was opened, so the clip was not moved.";
            anyhow::ensure!(host.ptr_eq(&Arc::downgrade(&current.host)), SWITCHED);
            let edited = current
                .host
                .session
                .edit(
                    followed.commands,
                    None,
                    nuzky_session::Expect { revision: Some(view.stamp.revision), speech_layout_key: None },
                )
                .map_err(|error| {
                    if error.to_string().starts_with("STALE_REVISION") {
                        anyhow::anyhow!("The project changed while following. Follow it again.")
                    } else {
                        error
                    }
                })?;
            if let Ok(snap) = current.snapshot(Vec::new()) {
                worker.emit("project-changed", snap).ok();
            }
            let step = (edited.stamp.revision != view.stamp.revision).then_some(&edited.stamp);
            Ok(Some(
                serde_json::json!({"clipId":clip_id, "keyframes":followed.keyframes,
                "foundUs":followed.found_us, "lostUs":followed.lost_us,
                "revision":step.map(|s| s.revision), "sessionEpoch":step.map(|s| &s.session_epoch)})
                .to_string(),
            ))
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Starting to follow: {error}"));
    }
    Ok(id)
}

#[tauri::command]
pub fn start_face_check(app: AppHandle, expected_epoch: Option<String>) -> Result<String, String> {
    let state = app.state::<AppState>();
    let view = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        current.host.session.state().map_err(crate::err)?
    };
    let project = view.project;
    nuzky_vision::runtime::require().map_err(crate::err)?;
    let id = format!("faces:{}", new_id());
    let cancel = register(&app, &id).ok_or("Face check is already running")?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("faces".into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, "faces", "Looking for faces".into());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            nuzky_mcp::vision_models::download_models(
                nuzky_vision::models::REFRAME,
                false,
                "Downloading the face model",
                &cancel,
                |value, phase| rep.progress(value, Some(phase)),
            )?;
            let covered = nuzky_vision::covered::covered_faces(&project, &models_dir(), &cancel, &mut |p| {
                rep.progress(p, Some("Looking for faces"))
            })?;
            check_cancelled(&cancel)?;
            Ok(Some(
                serde_json::json!({"covered":covered, "revision":view.stamp.revision,
                    "sessionEpoch":view.stamp.session_epoch})
                .to_string(),
            ))
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(format!("Starting face check: {error}"));
    }
    Ok(id)
}

#[tauri::command]
pub fn start_captions(
    app: AppHandle,
    request: CaptionRequest,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let (model, language) = (request.model.clone(), request.language.clone());
    start_speech(
        app,
        SpeechRequest { model, language, refresh: false, captions: Some(request) },
        expected_epoch.as_deref(),
    )
}

#[tauri::command]
pub fn start_transcript(
    app: AppHandle,
    model: String,
    language: String,
    refresh: bool,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    start_speech(app, SpeechRequest { model, language, refresh, captions: None }, expected_epoch.as_deref())
}

fn start_speech(app: AppHandle, request: SpeechRequest, expected_epoch: Option<&str>) -> Result<String, String> {
    if !MODELS.iter().any(|(id, ..)| *id == request.model) {
        return Err("Unknown speech model".into());
    }
    let language = &request.language;
    nuzky_analysis::check_language(language).map_err(crate::err)?;
    let state = app.state::<AppState>();
    let (host, project) = {
        let current = crate::lock_session(&state.session, expected_epoch)?;
        (Arc::downgrade(&current.host), current.host.session.state().map_err(crate::err)?.project)
    };
    let clip_ids = request.captions.as_ref().and_then(|c| c.clip_ids.as_deref());
    let heard = caption_scope(&project, clip_ids).map_err(|_| GONE.to_owned())?.heard;
    if heard.is_empty() {
        return Err(if request.captions.as_ref().is_some_and(|c| c.clip_ids.is_some()) {
            "None of the selected clips has sound to caption.".into()
        } else {
            "No video clip with sound on the timeline to transcribe.".into()
        });
    }
    let assets: Vec<Asset> = project.assets.into_iter().filter(|a| heard.contains(&a.id)).collect();
    let kind = if request.captions.is_some() { "captions" } else { "transcript" };
    let id = format!("{kind}:{}", new_id());
    let cancel = register(&app, &id).ok_or("Speech recognition is already running")?;
    let (worker_app, job_id) = (app.clone(), id.clone());
    let spawn = std::thread::Builder::new().name(kind.into()).spawn(move || {
        let label = match request.captions.as_ref().map(|c| c.clip_ids.as_deref()) {
            Some(Some(ids)) => format!("Captions for {}", count_label(ids.len(), "clip", "clips")),
            Some(None) => "Auto captions".into(),
            None => "Transcript".into(),
        };
        let mut rep = Reporter::new(&worker_app, &job_id, kind, label);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_speech_job(&host, assets, &request, &cancel, &mut rep)
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker_app, &job_id);
    });
    if let Err(error) = spawn {
        unregister(&app, &id);
        return Err(format!("Starting speech recognition: {error}"));
    }
    Ok(id)
}

fn run_speech_job(
    host: &Weak<Host>,
    assets: Vec<Asset>,
    request: &SpeechRequest,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<Option<String>> {
    const SWITCHED: &str = "Another project was opened, so the speech recognition result was not applied.";
    let (store, cache) = {
        let host = host.upgrade().context(SWITCHED)?;
        (host.transcripts.clone(), host.cache_dir.clone())
    };
    let mut missing = Vec::new();
    for asset in assets {
        if store.get(&asset).is_ok_and(|stored| request.refresh || stored.is_none()) {
            missing.push(asset);
        }
    }
    let estimated = recognise(&store, &cache, missing, request, cancel, rep)?;
    check_cancelled(cancel)?;
    // Recognition goes on without the word timing model, for example offline; say so.
    let note = if estimated { ". Word times are estimated: the word timing model could not be loaded" } else { "" };
    let app = rep.app.clone();
    let state = app.state::<AppState>();
    let (view, derived) = {
        let current = state.session.lock().unwrap();
        anyhow::ensure!(host.ptr_eq(&Arc::downgrade(&current.host)), SWITCHED);
        let view = current.host.session.state()?;
        let derived = transcript::derive(&view.project, &current.host.transcripts)?;
        (view, derived)
    };
    if derived.words.is_empty() {
        anyhow::bail!(
            derived.unavailable.first().map_or("No speech was recognised.", |u| u.reason.as_str()).to_owned()
        );
    }
    let Some(captions) = &request.captions else {
        let reasons: Vec<&str> = derived.unavailable.iter().map(|u| u.reason.as_str()).collect();
        let unavailable = if reasons.is_empty() { String::new() } else { format!(". {}", reasons.join(" ")) };
        return Ok(Some(count_label(derived.words.len(), "word", "words") + note + &unavailable));
    };
    let scope = caption_scope(&view.project, captions.clip_ids.as_deref())?;
    if let Some(unavailable) = derived.unavailable.iter().find(|u| scope.heard.contains(&u.asset_id)) {
        anyhow::bail!(unavailable.reason.clone());
    }
    anyhow::ensure!(scope.ready(&derived), "A clip was added during recognition. Generate the captions again.");
    rep.progress(1.0, Some("Grouping captions"));
    let look = CaptionPreset {
        name: String::new(),
        style: captions.style.clone(),
        anim_in: captions.anim_in,
        anim_out: captions.anim_out,
    };
    let (cmd, count) =
        transcript::prepare_captions(&view, &derived, look, captions.grouping(), scope.ranges.as_deref(), &cache)?;
    check_cancelled(cancel)?;
    // Edits made meanwhile that move the speech refuse the captions through the speech layout key.
    let current = state.session.lock().unwrap();
    anyhow::ensure!(host.ptr_eq(&Arc::downgrade(&current.host)), SWITCHED);
    transcript::apply_captions(&current.host.session, cmd, view.speech_layout_key)?;
    // Not the frontend's own edit: send it the new timeline, as for an agent's edits.
    if let Ok(snap) = current.snapshot(Vec::new()) {
        app.emit("project-changed", snap).ok();
    }
    let clips = captions.clip_ids.as_ref().map(|ids| format!(" to {}", count_label(ids.len(), "clip", "clips")));
    Ok(Some(count_label(count, "caption", "captions") + &clips.unwrap_or_default() + note))
}

/// Recognises each file once, in its own time, storing every transcript as soon as it is ready.
/// True when a file's words could have been measured but kept Whisper's estimates.
fn recognise(
    store: &TranscriptStore,
    cache: &Path,
    assets: Vec<Asset>,
    request: &SpeechRequest,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<bool> {
    if assets.is_empty() {
        rep.progress(1.0, Some("Using stored transcripts"));
        return Ok(false);
    }
    let mut estimated = false;
    let models = download_speech(&request.model, cancel, |value, phase| rep.progress(value, Some(phase)))?;
    let mut recognised = HashSet::new();
    let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
    let mut done = 0.0;
    for asset in &assets {
        check_cancelled(cancel)?;
        // The same file imported twice is recognised once.
        if !recognised.insert(store.fingerprint(asset)?) {
            done += asset.duration_us.max(1) as f64;
            continue;
        }
        let weight = asset.duration_us.max(1) as f64;
        let fraction = |part: f32| ((done + weight * f64::from(part)) / total) as f32;
        rep.progress(fraction(0.0), Some("Recognising speech"));
        let stage = |stage| match stage {
            transcript::Stage::Waiting => rep.progress(fraction(0.0), Some("Waiting for another transcription")),
            transcript::Stage::Recognising(part) => rep.progress(fraction(part * 0.5), Some("Recognising speech")),
            transcript::Stage::DownloadingAligner(_) => {
                rep.progress(fraction(0.5), Some("Downloading word timing model"))
            }
            transcript::Stage::Aligning(part) => rep.progress(fraction(0.5 + part * 0.5), Some("Measuring word times")),
        };
        let record =
            transcript::recognise(store, asset, cache, &request.model, &models, &request.language, cancel, stage)
                .with_context(|| format!("Transcribing {}", asset.name))?;
        done += weight;
        estimated |= record.alignment.is_none() && nuzky_analysis::align_model(&record.language).is_some();
    }
    Ok(estimated)
}

use nuzky_analysis::VAD_MODEL;

/// A raw recording and the finished video the creator cut from it.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
pub struct StylePair {
    pub recording: String,
    pub cut: String,
}

/// How one pair of a style learning job ended, sent as `style-pair`.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StylePairResult {
    pub job_id: String,
    pub index: usize,
    /// The share of the finished video's speech found in the recording.
    pub matched: Option<f32>,
    /// Why nothing was learned from the pair.
    pub error: Option<String>,
}

/// Learns the creator's style from 1 to 3 pairs the way `nuzky style learn` does, so the same
/// files teach the same. A pair that does not match is skipped and says why; the style changes
/// only when the creator accepts what was learned.
pub fn start_style_learning(app: &AppHandle, pairs: Vec<StylePair>) -> Result<String, String> {
    if !(1..=3).contains(&pairs.len()) {
        return Err("Choose 1 to 3 recordings, each with the video you cut from it.".into());
    }
    let id = format!("style:{}", new_id());
    let cancel = register(app, &id).ok_or("Speech is already being recognised. Try again when it is done.")?;
    let (app, cache, job_id) = (app.clone(), app.state::<AppState>().cache_dir.clone(), id.clone());
    std::thread::Builder::new()
        .name("style".into())
        .spawn(move || {
            let mut rep = Reporter::new(&app, &job_id, "style", "Learning your style".into());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                learn_pairs(&app, &job_id, &pairs, &cache, &cancel, &mut rep)
            }))
            .unwrap_or_else(|p| Err(crashed(&p)));
            let cancelled = cancel.load(Ordering::Relaxed);
            rep.finish(result.map(|()| None), cancelled);
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

fn learn_pairs(
    app: &AppHandle,
    job_id: &str,
    pairs: &[StylePair],
    cache: &Path,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<()> {
    use nuzky_mcp::style;
    download_speech(transcript::best_model(), cancel, |value, phase| rep.progress(value, Some(phase)))?;
    let transcripts = TranscriptStore::open()?;
    let store = style::Store::default();
    let mut learned = 0;
    for (index, pair) in pairs.iter().enumerate() {
        check_cancelled(cancel)?;
        let at = |part: f32| (index as f32 + part) / pairs.len() as f32;
        let result = (|| {
            let mut video = |path: &str, from: f32, to: f32| {
                let half = (to - from) / 2.0;
                rep.progress(at(from), Some("Recognising speech"));
                style::video(Path::new(path), "auto", &transcripts, cache, cancel, |stage| match stage {
                    transcript::Stage::Waiting => rep.progress(at(from), Some("Waiting for another transcription")),
                    transcript::Stage::Recognising(part) => {
                        rep.progress(at(from + part * half), Some("Recognising speech"))
                    }
                    transcript::Stage::DownloadingAligner(_) => {
                        rep.progress(at(from + half), Some("Downloading word timing model"))
                    }
                    transcript::Stage::Aligning(part) => {
                        rep.progress(at(from + (1.0 + part) * half), Some("Recognising speech"))
                    }
                })
            };
            let recording = video(&pair.recording, 0.0, 0.4)?;
            let cut = video(&pair.cut, 0.4, 0.7)?;
            rep.progress(at(0.7), Some("Comparing sound and picture"));
            style::compare(&recording, &cut, &transcripts, cache, &|| cancel.load(Ordering::Relaxed))
        })();
        let mut event = StylePairResult { job_id: job_id.into(), index, matched: None, error: None };
        match result {
            Ok(evidence) => {
                event.matched = evidence.matched;
                store.keep_evidence(evidence)?;
                learned += 1;
            }
            Err(_) if cancel.load(Ordering::Relaxed) => anyhow::bail!("CANCELLED: job cancelled"),
            Err(error) => event.error = Some(format!("{error:#}")),
        }
        app.emit("style-pair", &event).ok();
    }
    anyhow::ensure!(learned > 0, "None of the finished videos was cut from its recording, so nothing was learned.");
    Ok(())
}

/// How one timeline of a style learning job ended, sent as `style-timeline`.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StyleTimelineResult {
    pub job_id: String,
    pub index: usize,
    /// The recordings learned from.
    pub learned: Vec<String>,
    /// Recordings not learned from, each with why.
    pub skipped: Vec<(String, String)>,
    /// Why nothing was read from the file.
    pub error: Option<String>,
}

/// Learns the creator's style from timelines they cut in another editor, the way
/// `nuzky style learn --from` does, and ends with EDIT.md as it would be. Nothing of the style
/// changes, not even what was learned before, until the creator uses it (`style_use_learned`).
pub fn start_timeline_learning(app: &AppHandle, paths: Vec<String>) -> Result<String, String> {
    if paths.is_empty() {
        return Err("Choose a project to learn from.".into());
    }
    let id = format!("style:{}", new_id());
    let cancel = register(app, &id).ok_or("Speech is already being recognised. Try again when it is done.")?;
    let (app, cache, job_id) = (app.clone(), app.state::<AppState>().cache_dir.clone(), id.clone());
    std::thread::Builder::new()
        .name("style".into())
        .spawn(move || {
            let mut rep = Reporter::new(&app, &job_id, "style", "Learning your style".into());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                learn_timelines(&app, &job_id, &paths, &cache, &cancel, &mut rep)
            }))
            .unwrap_or_else(|p| Err(crashed(&p)));
            let cancelled = cancel.load(Ordering::Relaxed);
            rep.finish(result.map(Some), cancelled);
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Returns EDIT.md as what was learned would make it.
fn learn_timelines(
    app: &AppHandle,
    job_id: &str,
    paths: &[String],
    cache: &Path,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<String> {
    use nuzky_mcp::style;
    download_speech(transcript::best_model(), cancel, |value, phase| rep.progress(value, Some(phase)))?;
    let transcripts = TranscriptStore::open()?;
    let store = style::Store::default();
    let mut kept = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        check_cancelled(cancel)?;
        let plan = style::plan(Path::new(path));
        let mut event = StyleTimelineResult {
            job_id: job_id.into(),
            index,
            learned: Vec::new(),
            skipped: Vec::new(),
            error: plan.error,
        };
        if event.error.is_none() {
            let count = plan.recordings.len().max(1) as f32;
            let mut read = 0;
            let taught =
                style::timeline_lessons(Path::new(path), &transcripts, &|| cancel.load(Ordering::Relaxed), |media| {
                    let at = (index as f32 + read as f32 / count) / paths.len() as f32;
                    let half = 0.5 / count / paths.len() as f32;
                    read += 1;
                    rep.progress(at, Some("Recognising speech"));
                    style::video(media, "auto", &transcripts, cache, cancel, |stage| match stage {
                        transcript::Stage::Waiting => rep.progress(at, Some("Waiting for another transcription")),
                        transcript::Stage::Recognising(part) => {
                            rep.progress(at + part * half, Some("Recognising speech"))
                        }
                        transcript::Stage::DownloadingAligner(_) => {
                            rep.progress(at + half, Some("Downloading word timing model"))
                        }
                        transcript::Stage::Aligning(part) => {
                            rep.progress(at + (1.0 + part) * half, Some("Recognising speech"))
                        }
                    })
                });
            match taught {
                Ok(taught) => {
                    for (recording, evidence) in taught {
                        match evidence {
                            Ok(evidence) => {
                                kept.push(evidence);
                                event.learned.push(recording);
                            }
                            Err(why) => event.skipped.push((recording, why)),
                        }
                    }
                }
                Err(_) if cancel.load(Ordering::Relaxed) => anyhow::bail!("CANCELLED: job cancelled"),
                Err(error) => event.error = Some(format!("{error:#}")),
            }
        }
        app.emit("style-timeline", &event).ok();
    }
    anyhow::ensure!(!kept.is_empty(), "No recording with speech is cut in these projects, so nothing was learned.");
    let sources: Vec<_> = kept.iter().map(style::Evidence::source).collect();
    let (preview, version) = store.replacing(&nuzky_analysis::style::learned(&sources))?;
    *app.state::<AppState>().timeline_lessons.lock().unwrap() = Some((job_id.to_owned(), kept, version));
    Ok(preview)
}

/// Measures a finished video as a template, the way `nuzky style template` does: a file on this computer, or a YouTube
/// link downloaded into the cache and deleted once measured. Nothing of the style or the project changes until the
/// creator uses what it measured.
pub fn start_template_learning(app: &AppHandle, path: Option<String>, link: Option<String>) -> Result<String, String> {
    if path.is_some() == link.is_some() {
        return Err("Choose a finished video or paste a link.".into());
    }
    let id = format!("style:{}", new_id());
    let cancel = register(app, &id).ok_or("Speech is already being recognised. Try again when it is done.")?;
    let (app, cache, job_id) = (app.clone(), app.state::<AppState>().cache_dir.clone(), id.clone());
    let label = match &path {
        Some(path) => format!("Measuring {}", Path::new(path).file_name().unwrap_or_default().to_string_lossy()),
        None => "Measuring the linked video".to_owned(),
    };
    std::thread::Builder::new()
        .name("template".into())
        .spawn(move || {
            let mut rep = Reporter::new(&app, &job_id, "style", label);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                measure_template(&app, &job_id, path, link, &cache, &cancel, &mut rep)
            }))
            .unwrap_or_else(|p| Err(crashed(&p)));
            let cancelled = cancel.load(Ordering::Relaxed);
            rep.finish(result.map(|()| None), cancelled);
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

fn measure_template(
    app: &AppHandle,
    job_id: &str,
    path: Option<String>,
    link: Option<String>,
    cache: &Path,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<()> {
    use nuzky_mcp::style;
    download_speech(transcript::best_model(), cancel, |value, phase| rep.progress(value * 0.05, Some(phase)))?;
    let (path, name, fetched) = match (path, link) {
        (Some(path), _) => (PathBuf::from(path), None, false),
        (None, Some(link)) => {
            rep.progress(0.05, Some("Downloading from YouTube"));
            let (path, title) = style::fetch_link(&link, cache, cancel, |part| {
                rep.progress(0.05 + part * 0.25, Some("Downloading from YouTube"))
            })?;
            (path, Some(title), true)
        }
        (None, None) => anyhow::bail!("Choose a finished video or paste a link."),
    };
    let start = if fetched { 0.3 } else { 0.05 };
    let measured = {
        let (rep_cell, at) = (std::cell::RefCell::new(&mut *rep), start);
        style::measure(
            &path,
            name.as_deref(),
            cache,
            cancel,
            |stage| {
                let mut rep = rep_cell.borrow_mut();
                match stage {
                    transcript::Stage::Waiting => rep.progress(at, Some("Waiting for another transcription")),
                    transcript::Stage::Recognising(part) | transcript::Stage::Aligning(part) => {
                        rep.progress(at + part * (0.4 - at), Some("Recognising speech"))
                    }
                    transcript::Stage::DownloadingAligner(_) => rep.progress(at, Some("Downloading word timing model")),
                }
            },
            &mut |part| rep_cell.borrow_mut().progress(0.4 + part * 0.55, Some("Reading the picture")),
        )
    };
    if fetched {
        std::fs::remove_file(&path).ok();
    }
    let template = measured?;
    check_cancelled(cancel)?;
    rep.progress(1.0, Some("Done"));
    *app.state::<AppState>().template.lock().unwrap() = Some((job_id.to_owned(), template));
    Ok(())
}

fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

pub(crate) fn check_cancelled(cancel: &AtomicBool) -> anyhow::Result<()> {
    anyhow::ensure!(!cancel.load(Ordering::Relaxed), "CANCELLED: job cancelled");
    Ok(())
}

/// A job that panicked. What the panic said and where is in the log (`diagnostics`); people read that Nuzky hit a bug.
pub(crate) fn crashed(p: &Box<dyn std::any::Any + Send>) -> anyhow::Error {
    let text = p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str));
    anyhow::anyhow!("CRASHED: {}", text.unwrap_or("unknown error"))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn free_space_matches_what_windows_reports() {
        let dir = std::env::current_dir().unwrap();
        let drive = dir.components().next().unwrap().as_os_str().to_string_lossy().trim_end_matches(':').to_owned();
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!("(Get-PSDrive {drive}).Free")])
            .output()
            .unwrap();
        let reported: u64 = String::from_utf8(output.stdout).unwrap().trim().parse().unwrap();
        let measured = free_bytes(&dir.join("missing-model-directory").join("models")).unwrap();
        assert!(measured.abs_diff(reported) <= 64 * 1_048_576, "measured {measured} bytes, Windows reports {reported}");
    }

    #[cfg(unix)]
    #[test]
    fn free_space_matches_df_available() {
        let dir = std::env::current_dir().unwrap();
        let spawning = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let output = std::process::Command::new("df").arg("-Pk").arg(&dir).output().unwrap();
        drop(spawning);
        assert!(output.status.success());
        let output = String::from_utf8(output.stdout).unwrap();
        let available_kb: u64 = output.lines().last().unwrap().split_whitespace().nth(3).unwrap().parse().unwrap();
        let measured = free_bytes(&dir.join("missing-model-directory").join("models")).unwrap();
        assert!(
            measured.abs_diff(available_kb * 1024) <= 64 * 1_048_576,
            "statvfs available: {measured} bytes, df available: {} bytes",
            available_kb * 1024
        );
    }

    #[test]
    fn removing_a_speech_model_frees_it_and_the_helpers_only_with_the_last_one() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp-test").join(format!("speech-remove-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Sparse files of the models' real sizes, so they count as downloaded without taking the space.
        let file = |name: &str, size: u64| std::fs::File::create(dir.join(name)).unwrap().set_len(size).unwrap();
        for (id, _, integrity) in &MODELS[..2] {
            file(&format!("ggml-{id}.bin"), integrity.size);
        }
        file("ggml-base.bin.part", 10);
        file(VAD_MODEL, VAD_INTEGRITY.size);
        let align = nuzky_analysis::ALIGN_MODELS[0].file;
        file(align, 10);
        file("person.onnx", 10);
        file(".recognition.lock", 0);
        let downloaded =
            || speech_models_in(&dir).into_iter().filter(|m| m.downloaded).map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(downloaded(), ["base", "small"]);

        remove_speech_files(&dir, "base").unwrap();
        assert_eq!(downloaded(), ["small"]);
        assert!(!dir.join("ggml-base.bin.part").exists(), "its partial download stays behind");
        assert!(dir.join(VAD_MODEL).exists() && dir.join(align).exists(), "the other model still needs the helpers");

        remove_speech_files(&dir, "small").unwrap();
        assert!(downloaded().is_empty());
        assert!(!dir.join(VAD_MODEL).exists() && !dir.join(align).exists(), "nothing needs the helpers any more");
        assert!(dir.join("person.onnx").exists() && dir.join(".recognition.lock").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unconfirmed_existing_destination_fails_before_export() {
        let dir = std::env::temp_dir().join(format!("nuzky-destination-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("clip.mp4");
        check_destination(&out, false).unwrap();
        std::fs::write(&out, b"earlier export").unwrap();
        assert_eq!(check_destination(&out, false).unwrap_err(), "DESTINATION_EXISTS: clip.mp4 already exists");
        check_destination(&out, true).unwrap();
        #[cfg(unix)]
        {
            let link = dir.join("dangling.mp4");
            std::os::unix::fs::symlink(dir.join("missing.mp4"), &link).unwrap();
            assert!(check_destination(&link, false).unwrap_err().starts_with("DESTINATION_EXISTS"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The project opened next starts its own work at once, while the last one's is still stopping.
    #[test]
    fn project_work_being_stopped_leaves_its_slot() {
        let jobs: HashMap<_, _> = ["transcript:a", "reframe:a", "export:a", "vision-models:a"]
            .map(|id| (id.to_string(), Arc::new(AtomicBool::new(false))))
            .into();
        let next = ["captions:b", "style:b", "reframe:b", "export:b", "vision-models:b"];
        let started = || next.into_iter().filter(|id| !busy(&jobs, id)).collect::<Vec<_>>();
        assert_eq!(started(), Vec::<&str>::new());
        jobs.values().for_each(|cancel| cancel.store(true, Ordering::Relaxed));
        assert_eq!(
            started(),
            ["captions:b", "style:b", "reframe:b"],
            "an export or a download keeps its slot until it ends"
        );
        assert!(busy(&jobs, "transcript:a"), "the stopping job keeps its own id until it ends");
    }
}

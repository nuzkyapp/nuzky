//! Long-running work off the UI path: audio preparation, export, transcripts, auto captions and
//! learning the creator's style from their videos.
//! Every job reports through `job` events.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use nuzky_analysis::models_dir;
use nuzky_engine::audio::{Chain, chains, ensure_pcm, has_audio};
use nuzky_engine::edit::new_id;
use nuzky_engine::export::ExportOptions;
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project};
use nuzky_engine::proxy;
use nuzky_session::host::Host;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) use nuzky_core::jobs::{catching, check_cancelled, crashed};

use crate::{AppState, CmdResult, err};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct JobEvent {
    pub id: String,
    #[cfg_attr(
        test,
        ts(
            type = r#""audio" | "proxy" | "matte" | "eyes" | "export" | "captions" | "transcript" | "style" | "vision-models" | "scene-model" | "cover" | "reframe" | "follow" | "faces" | "reels" | "speech-model" | "agent" | "beats""#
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
        self.app.emit("job", &self.event).ok();
    }
}

pub(crate) fn register(app: &AppHandle, id: &str) -> Option<Arc<AtomicBool>> {
    app.state::<AppState>().jobs.register(id)
}

pub(crate) fn unregister(app: &AppHandle, id: &str) {
    app.state::<AppState>().jobs.unregister(id);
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

pub use nuzky_core::export::{ExportRequest, caption_files, check_destination};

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
    let options =
        ExportOptions { replace_credits, replace_captions, replace_chapters, ..request.options(replace_existing) };
    let export = nuzky_core::export::prepare(&host, out.clone(), options, request.srt, request.chapters)?;
    drop(host);
    let id = format!("export:{}", new_id());
    let cancel = register(app, &id).ok_or("An export is already running")?;
    let (app, cache, job_id) = (app.clone(), state.cache_dir.clone(), id.clone());
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut rep = Reporter::new(&app, &job_id, "export", format!("Exporting {name}"));
            let result = catching(|| {
                export.run(&cache, &cancel, &mut |p, phase| rep.progress(p, phase), || refresh_mattes(&app))
            });
            if let Ok(exported) = &result {
                rep.note(exported.note.clone());
            }
            rep.finish(result.map(|_| Some(out.to_string_lossy().into_owned())), cancel.load(Ordering::Relaxed));
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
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
    nuzky_core::export::save_captions(&project, &host.transcripts, &base, replace_existing)
}

pub use nuzky_core::speech::{SpeechModel, SpeechSetup};

#[tauri::command]
pub fn speech_models() -> Vec<SpeechModel> {
    nuzky_core::speech::speech_models()
}

/// Deletes a downloaded speech model, and what was downloaded of it, to free its space; the next transcript with it
/// downloads it again. Refused while speech is recognised, here or in another Nuzky process, or a model downloads.
#[tauri::command]
pub async fn remove_speech_model(app: AppHandle, id: String) -> CmdResult<Vec<SpeechModel>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = state.session.lock().unwrap().host.clone();
        nuzky_core::speech::remove_speech_model(&state.jobs, host.jobs.running(), &id)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn speech_setup(language: String) -> SpeechSetup {
    nuzky_core::speech::speech_setup(&language)
}

#[tauri::command]
pub fn start_speech_setup(app: AppHandle, model: String, language: String) -> Result<String, String> {
    let speech_size = nuzky_core::speech::check_setup(&model, &language)?;
    let id = "speech-model:setup".to_owned();
    let cancel = register(&app, &id).ok_or("The speech model is already downloading")?;
    let (worker_app, job_id) = (app.clone(), id.clone());
    let spawn = std::thread::Builder::new().name("speech-model-setup".into()).spawn(move || {
        let mut rep = Reporter::new(&worker_app, &job_id, "speech-model", "Speech model".into());
        let result = nuzky_core::speech::download_setup(&model, speech_size, &language, &cancel, &mut |p, phase| {
            rep.progress(p, phase)
        });
        rep.finish(result.map(|()| None), cancel.load(Ordering::Relaxed));
        unregister(&worker_app, &job_id);
    });
    if let Err(error) = spawn {
        unregister(&app, &id);
        return Err(format!("Starting the speech model download: {error}"));
    }
    Ok(id)
}

pub use nuzky_core::vision::{ExportModels, VisionModels};

/// Finds the person behind whom the project's clip backgrounds go and measures the eyes of its clips with eye
/// contact, downloading the person and face models first when they need them (`nuzky_core::vision::prepare_mattes`).
pub(crate) fn prepare_mattes(
    project: &Project,
    cache: &Path,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<()> {
    nuzky_core::vision::prepare_mattes(project, cache, cancel, &mut |p, phase| rep.progress(p, phase))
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

/// What an export of the open project would download first, for the export dialog to say so. Async, so loading ONNX
/// Runtime the first time never holds up the window.
#[tauri::command]
pub async fn export_models(app: AppHandle, expected_epoch: Option<String>) -> Result<ExportModels, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = crate::lock_session(&state.session, expected_epoch.as_deref())?.host.clone();
        let project = host.session.state().map_err(crate::err)?.project;
        Ok(nuzky_core::vision::export_models(&project, &state.cache_dir))
    })
    .await
    .map_err(crate::err)?
}

/// The face and subject models covers need, or the person model of a clip's background: whether they can run,
/// are installed and what is left to get. Async, so loading ONNX Runtime the first time never holds up the window.
#[tauri::command]
pub async fn vision_models(set: Option<String>) -> VisionModels {
    nuzky_core::vision::vision_models(set.as_deref())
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
        let (label, _) = nuzky_core::vision::set_label(set.as_deref());
        let mut rep = Reporter::new(&worker_app, &job_id, "vision-models", label.into());
        let result = nuzky_core::vision::download(set.as_deref(), repair == Some(true), &cancel, &mut |p, phase| {
            rep.progress(p, phase)
        });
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

pub(crate) use nuzky_core::speech::{CaptionRequest, SpeechRequest, caption_scope, grouping};

/// The project a job was started for, as the job reaches it on the desktop: while it is still the open one.
pub(crate) struct Opened {
    app: AppHandle,
    host: Weak<Host>,
}

impl Opened {
    /// The open project, for a job started now.
    fn of(app: &AppHandle, host: &Arc<Host>) -> Self {
        Self { app: app.clone(), host: Arc::downgrade(host) }
    }
}

impl nuzky_core::jobs::Open for Opened {
    fn read<T>(&self, switched: &str, read: &mut dyn FnMut(&Host) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let state = self.app.state::<AppState>();
        let current = state.session.lock().unwrap();
        anyhow::ensure!(self.host.ptr_eq(&Arc::downgrade(&current.host)), "{switched}");
        read(&current.host)
    }

    fn edit<T>(&self, switched: &str, edit: &mut dyn FnMut(&Host) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let state = self.app.state::<AppState>();
        let current = state.session.lock().unwrap();
        anyhow::ensure!(self.host.ptr_eq(&Arc::downgrade(&current.host)), "{switched}");
        let edited = edit(&current.host)?;
        // Not the frontend's own edit: send it the new timeline, as for an agent's edits.
        if let Ok(snap) = current.snapshot(Vec::new()) {
            self.app.emit("project-changed", snap).ok();
        }
        Ok(edited)
    }
}

/// Starts the job `kind:<new id>` labelled `label` on its own thread: `work` gets its stop flag and its progress, and
/// its answer is the job's output. `busy` is why it did not start, `starting` names it when no thread could start.
fn start_job(
    app: &AppHandle,
    kind: &'static str,
    label: String,
    (busy, starting): (&str, &str),
    work: impl FnOnce(&AtomicBool, nuzky_core::jobs::Report) -> anyhow::Result<Option<String>> + Send + 'static,
) -> Result<String, String> {
    let id = format!("{kind}:{}", new_id());
    let cancel = register(app, &id).ok_or(busy)?;
    let (worker, job) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name(kind.into()).spawn(move || {
        let mut rep = Reporter::new(&worker, &job, kind, label);
        let result = catching(|| work(&cancel, &mut |p, phase| rep.progress(p, phase)));
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job);
    });
    if let Err(error) = spawned {
        unregister(app, &id);
        return Err(format!("{starting}: {error}"));
    }
    Ok(id)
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
    let (open, view) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        (Opened::of(&app, &current.host), current.host.session.state().map_err(crate::err)?)
    };
    nuzky_vision::runtime::require().map_err(crate::err)?;
    let busy = ("Reframe is already running", "Starting reframe");
    start_job(&app, "reframe", "Following the face".into(), busy, move |cancel, report| {
        nuzky_core::vision::download_face_model(cancel, &mut *report)?;
        let size = (width, height);
        let placed = nuzky_core::vision::reframe(&open, &view, size, clip_ids.as_deref(), cancel, report)?;
        let step = placed.step.as_ref();
        Ok(Some(
            serde_json::json!({"width":width, "height":height,
            "followed":placed.found.followed.len(), "centred":placed.found.centred.len(),
            "revision":step.map(|s| s.revision), "sessionEpoch":step.map(|s| &s.session_epoch)})
            .to_string(),
        ))
    })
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
    let (open, view) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        (Opened::of(&app, &current.host), current.host.session.state().map_err(crate::err)?)
    };
    let busy = ("Following is already running", "Starting to follow");
    start_job(&app, "follow", "Following".into(), busy, move |cancel, report| {
        let placed = nuzky_core::vision::follow(&open, &view, &clip_id, at_us, region, cancel, report)?;
        let (followed, step) = (placed.found, placed.step.as_ref());
        Ok(Some(
            serde_json::json!({"clipId":clip_id, "keyframes":followed.keyframes,
            "foundUs":followed.found_us, "lostUs":followed.lost_us,
            "revision":step.map(|s| s.revision), "sessionEpoch":step.map(|s| &s.session_epoch)})
            .to_string(),
        ))
    })
}

#[tauri::command]
pub fn start_face_check(app: AppHandle, expected_epoch: Option<String>) -> Result<String, String> {
    let state = app.state::<AppState>();
    let view = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        current.host.session.state().map_err(crate::err)?
    };
    nuzky_vision::runtime::require().map_err(crate::err)?;
    let busy = ("Face check is already running", "Starting face check");
    start_job(&app, "faces", "Looking for faces".into(), busy, move |cancel, report| {
        nuzky_core::vision::download_face_model(cancel, &mut *report)?;
        let covered = nuzky_core::vision::face_check(&view.project, cancel, report)?;
        Ok(Some(
            serde_json::json!({"covered":covered, "revision":view.stamp.revision,
                "sessionEpoch":view.stamp.session_epoch})
            .to_string(),
        ))
    })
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
    nuzky_core::speech::check_request(&request)?;
    let state = app.state::<AppState>();
    let (open, store, cache, project) = {
        let current = crate::lock_session(&state.session, expected_epoch)?;
        let host = &current.host;
        let project = host.session.state().map_err(crate::err)?.project;
        (Opened::of(&app, host), host.transcripts.clone(), host.cache_dir.clone(), project)
    };
    let assets = request.assets(project)?;
    let busy = ("Speech recognition is already running", "Starting speech recognition");
    start_job(&app, request.kind(), request.label(), busy, move |cancel, report| {
        nuzky_core::speech::run_speech(&open, (&store, &cache), assets, &request, cancel, report)
    })
}

pub use nuzky_core::style::StylePair;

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
            let result = catching(|| {
                nuzky_core::style::learn_pairs(
                    &job_id,
                    &pairs,
                    &cache,
                    &cancel,
                    &mut |p, phase| rep.progress(p, phase),
                    &mut |event| {
                        app.emit("style-pair", event).ok();
                    },
                )
            });
            let cancelled = cancel.load(Ordering::Relaxed);
            rep.finish(result.map(|()| None), cancelled);
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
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
            let result = catching(|| {
                let lessons = nuzky_core::style::learn_timelines(
                    &job_id,
                    &paths,
                    &cache,
                    &cancel,
                    &mut |p, phase| rep.progress(p, phase),
                    &mut |event| {
                        app.emit("style-timeline", event).ok();
                    },
                )?;
                *app.state::<AppState>().timeline_lessons.lock().unwrap() =
                    Some((job_id.clone(), lessons.kept, lessons.version));
                Ok(lessons.preview)
            });
            let cancelled = cancel.load(Ordering::Relaxed);
            rep.finish(result.map(Some), cancelled);
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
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
            let result = catching(|| measure_template(&app, &job_id, path, link, &cache, &cancel, &mut rep));
            let cancelled = cancel.load(Ordering::Relaxed);
            rep.finish(result.map(|()| None), cancelled);
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Measures the template from a file, or from a link downloaded with yt-dlp, which only the computer has.
fn measure_template(
    app: &AppHandle,
    job_id: &str,
    path: Option<String>,
    link: Option<String>,
    cache: &Path,
    cancel: &AtomicBool,
    rep: &mut Reporter,
) -> anyhow::Result<()> {
    nuzky_core::style::template_model(cancel, &mut |p, phase| rep.progress(p, phase))?;
    let (path, name, fetched) = match (path, link) {
        (Some(path), _) => (PathBuf::from(path), None, false),
        (None, Some(link)) => {
            rep.progress(0.05, Some("Downloading from YouTube"));
            let (path, title) = nuzky_mcp::style::fetch_link(&link, cache, cancel, |part| {
                rep.progress(0.05 + part * 0.25, Some("Downloading from YouTube"))
            })?;
            (path, Some(title), true)
        }
        (None, None) => anyhow::bail!("Choose a finished video or paste a link."),
    };
    let start = if fetched { 0.3 } else { 0.05 };
    let measured =
        nuzky_core::style::measure_template(&path, name.as_deref(), start, cache, cancel, &mut |p, phase| {
            rep.progress(p, phase)
        });
    if fetched {
        std::fs::remove_file(&path).ok();
    }
    let template = measured?;
    check_cancelled(cancel)?;
    rep.progress(1.0, Some("Done"));
    *app.state::<AppState>().template.lock().unwrap() = Some((job_id.to_owned(), template));
    Ok(())
}

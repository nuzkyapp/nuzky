//! Long-running work off the UI path: audio preparation, export, transcripts, auto captions and
//! learning the creator's style from their videos.
//! Every job reports through `job` events.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use nuzky_engine::audio::{Chain, ensure_pcm};
use nuzky_engine::edit::new_id;
use nuzky_engine::export::ExportOptions;
use nuzky_engine::model::Project;
use nuzky_engine::proxy;
use nuzky_session::host::Host;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) use nuzky_core::jobs::{catching, check_cancelled, crashed};
use nuzky_core::prepare::{People, Sound};

use crate::{AppState, CmdResult, err};

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct JobEvent {
    pub id: String,
    #[cfg_attr(
        test,
        ts(
            type = r#""audio" | "proxy" | "matte" | "eyes" | "stabilize" | "enhance" | "object" | "export" | "captions" | "transcript" | "style" | "vision-models" | "scene-model" | "separation-model" | "enhance-model" | "object-model" | "voice-model" | "own-voice" | "split-sound" | "speech" | "dub" | "cover" | "reframe" | "follow" | "faces" | "reels" | "reels-find" | "speech-model" | "agent" | "beats" | "zooms" | "pauses""#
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
    /// Every file a finished export wrote: the videos, then the captions, chapters and credits beside them.
    pub files: Vec<String>,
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
const KEEPS_AWAKE: [&str; 9] =
    ["export", "captions", "transcript", "split-sound", "enhance", "object", "speech", "dub", "own-voice"];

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
            files: Vec::new(),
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

    pub(crate) fn wrote(&mut self, files: Vec<PathBuf>) {
        self.event.files = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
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
    app.state::<AppState>().jobs.register(id)
}

pub(crate) fn unregister(app: &AppHandle, id: &str) {
    app.state::<AppState>().jobs.unregister(id);
}

/// Decodes the audio of every asset once into the PCM cache used for playback, waveforms, export and
/// captions, cleans the voice of files whose clips ask for it and makes the preview proxies of heavy video.
pub fn prepare_media(state: &AppState, project: &Project) {
    let app = state.app.clone();
    let failed = state.audio_failed.lock().unwrap().clone();
    for (asset, path) in nuzky_core::prepare::sound_to_decode(project, &state.cache_dir, &failed) {
        let id = format!("audio:{}", asset.id);
        let Some(flag) = register(&app, &id) else { continue };
        let (app, cache) = (app.clone(), state.cache_dir.clone());
        std::thread::spawn(move || {
            let mut rep = Reporter::new(&app, &id, "audio", format!("Preparing audio for {}", asset.name));
            let result = catching(|| {
                ensure_pcm(&cache, &asset, |p| {
                    check_cancelled(&flag)?;
                    rep.progress(p, None);
                    Ok(())
                })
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
            // The next file was waiting for this one, or its project opened again while this one was being stopped.
            let state = app.state::<AppState>();
            let quitting = state.session.lock().unwrap().stopped.load(Ordering::Acquire);
            if !quitting && let Ok(open) = state.project() {
                prepare_media(&state, &open);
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
    for what in People::ALL {
        ensure_people(state, project, what);
    }
}

/// Finds the person, measures the eyes or the camera's motion or makes the enhanced copies (`People`) of what clips show,
/// as `ensure_mattes` says.
fn ensure_people(state: &AppState, project: &Project, what: People) {
    let app = state.app.clone();
    let failed = match what {
        People::Mattes => &state.matte_failed,
        People::Eyes => &state.eyes_failed,
        People::Motion => &state.motion_failed,
        People::Copies => &state.copies_failed,
        People::Objects => &state.objects_skipped,
    };
    // Turned off, a clip whose copy or measuring failed is tried again once it is on.
    let wanted = match what {
        People::Copies => Some(nuzky_engine::enhance::needed(project)),
        People::Motion => Some(nuzky_engine::stabilize::needed(project)),
        People::Mattes | People::Eyes | People::Objects => None,
    };
    if let Some(wanted) = wanted {
        failed.lock().unwrap().retain(|path| wanted.iter().any(|(asset, _)| asset.path == *path));
    }
    let failed = failed.lock().unwrap().clone();
    for (asset, chunks) in what.to_prepare(project, &state.cache_dir, &state.jobs, &failed) {
        let id = format!("{}:{}", what.kind(), asset.path);
        let Some(flag) = register(&app, &id) else { continue };
        let (worker, job, cache) = (app.clone(), id.clone(), state.cache_dir.clone());
        let thread = match what {
            People::Mattes => "person-matte",
            People::Eyes => "eye-measure",
            People::Motion => "camera-motion",
            People::Copies => "enhance",
            People::Objects => "object-follow",
        };
        let spawned = std::thread::Builder::new().name(thread.into()).spawn(move || {
            let (app, id) = (worker, job);
            let mut rep = Reporter::new(&app, &id, what.kind(), what.label(&asset.name));
            let mut drawn = Instant::now();
            let result = catching(|| {
                what.prepare(&asset, &chunks, &cache, &flag, &mut |p| {
                    rep.progress(p, None);
                    if what.outdated(&asset, &chunks, &cache) {
                        flag.store(true, Ordering::Relaxed);
                    }
                    // A paused preview shows each part as it gets done.
                    if drawn.elapsed() > Duration::from_secs(1) {
                        drawn = Instant::now();
                        app.state::<AppState>().engine.send(crate::engine::Msg::Redraw);
                    }
                })
            });
            let cancelled = flag.load(Ordering::Relaxed);
            if result.is_err() && !cancelled {
                let state = app.state::<AppState>();
                let failed = match what {
                    People::Mattes => &state.matte_failed,
                    People::Eyes => &state.eyes_failed,
                    People::Motion => &state.motion_failed,
                    People::Copies => &state.copies_failed,
                    People::Objects => &state.objects_skipped,
                };
                failed.lock().unwrap().insert(asset.path.clone());
            }
            rep.finish(result.map(|found| (!found).then(|| "nobody".into())), cancelled);
            unregister(&app, &id);
            let state = app.state::<AppState>();
            state.engine.send(crate::engine::Msg::Redraw);
            // The next file was waiting for this one, or the background came back meanwhile.
            let quitting = state.session.lock().unwrap().stopped.load(Ordering::Acquire);
            if !quitting && let Ok(open) = state.project() {
                match what {
                    People::Mattes => ensure_mattes(&state, &open),
                    People::Eyes | People::Motion | People::Copies | People::Objects => {
                        ensure_people(&state, &open, what)
                    }
                }
            }
        });
        if spawned.is_err() {
            unregister(&app, &id);
        }
    }
}

/// Prepares the sound clips play with their Voice settings, once per file, as a job per file and kind
/// (`nuzky_core::prepare::Sound`). Playback switches to each as it is ready; after each job the open project is
/// looked at again, so measuring follows the sound it measures. Work no clip needs any more (a setting turned off,
/// the clip deleted, another project opened) stops.
fn ensure_sound(state: &AppState, project: &Project) {
    let app = state.app.clone();
    for sound in Sound::ALL {
        let failed = state.audio_failed.lock().unwrap().clone();
        for (asset, work) in sound.to_prepare(project, &state.cache_dir, &state.jobs, &failed) {
            let mut path = work[0].1.clone();
            let id = format!("{}:{}", sound.kind(), asset.id);
            let Some(flag) = register(&app, &id) else { continue };
            let (worker, job, cache) = (app.clone(), id.clone(), state.cache_dir.clone());
            let spawned = std::thread::Builder::new().name(sound.kind().into()).spawn(move || {
                let (app, id) = (worker, job);
                let mut rep = Reporter::new(&app, &id, "audio", format!("{} in {}", sound.label(), asset.name));
                let needed = |chain: &Chain| {
                    app.state::<AppState>().project().is_ok_and(|open| {
                        sound.wanted(&open).get(&asset.id).is_some_and(|chains| chains.contains(chain))
                    })
                };
                let mut report = |p| rep.progress(p, None);
                let result = catching(|| sound.make(&work, &cache, &asset, &flag, needed, &mut path, &mut report));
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

/// Makes the preview proxy (`nuzky_engine::proxy`) of each video this computer does not play smoothly from the original
/// (`nuzky_engine::plays`), one file at a time; the preview switches to it once it is there. Jobs are per file. A file
/// that leaves the project stops its proxy, and starts it again when it comes back. One that failed, or that the user
/// stopped (`cancel_job`), is not tried again until the app restarts.
fn ensure_proxies(state: &AppState, project: &Project) {
    let app = state.app.clone();
    let skipped = state.proxy_skipped.lock().unwrap().clone();
    for heavy in nuzky_core::prepare::proxies_to_make(project, &state.cache_dir, &state.jobs, &skipped) {
        let nuzky_core::prepare::Heavy { asset, path, at_once } = heavy;
        let id = format!("proxy:{}", asset.path);
        let Some(flag) = register(&app, &id) else { continue };
        let (worker, job, cache) = (app.clone(), id.clone(), state.cache_dir.clone());
        let spawned = std::thread::Builder::new().name("preview-proxy".into()).spawn(move || {
            let (app, id) = (worker, job);
            let source = PathBuf::from(&asset.path);
            let skip = |path| app.state::<AppState>().proxy_skipped.lock().unwrap().insert(path);
            // Video that decodes fast enough needs none; a file that cannot be read shows its error in the preview.
            if !proxy::wanted(&source).unwrap_or(false) {
                skip(path);
            } else if !nuzky_engine::plays::smoothly(&cache, &source, at_once, &flag) {
                let mut rep = Reporter::new(&app, &id, "proxy", format!("Preparing preview of {}", asset.name));
                let result = catching(|| {
                    proxy::ensure_proxy(&cache, &source, |p| {
                        check_cancelled(&flag)?;
                        rep.progress(p, None);
                        Ok(())
                    })
                });
                let cancelled = flag.load(Ordering::Relaxed);
                if result.is_err() && !cancelled {
                    skip(path);
                }
                rep.finish(result.map(|_| None), cancelled);
                crate::storage::trim_copies(&app);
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
    let skipped = state.proxy_skipped.lock().unwrap().clone();
    let remaining = nuzky_core::prepare::proxies_to_make(project, &state.cache_dir, &state.jobs, &skipped);
    let active = state.jobs.lock().unwrap();
    let queued: Vec<ProxyQueueItem> = remaining
        .into_iter()
        .filter_map(|item| {
            let id = format!("proxy:{}", item.asset.path);
            (!active.contains_key(&id)).then_some(ProxyQueueItem { id, name: item.asset.name })
        })
        .collect();
    drop(active);
    app.emit("proxy-queue", queued).ok();
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct ProxyQueueItem {
    id: String,
    name: String,
}

pub use nuzky_core::export::{ExportRequest, caption_files, check_destination};

/// One file of an export: the timeline that goes into it, the open one when `timeline_id` is left out.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportFile {
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    timeline_id: Option<String>,
    path: String,
    options: ExportRequest,
}

/// `request`, chosen for other timelines than the open one, as the one it is for can have it: HDR needs its footage and a
/// chapters file its chapters.
fn suited(host: &Host, timeline_id: Option<&str>, request: ExportRequest) -> Result<ExportRequest, String> {
    let open = host.session.timeline().0;
    let project = host.session.state_on(timeline_id.unwrap_or(&open)).map_err(crate::err)?.project;
    Ok(ExportRequest {
        hdr: request.hdr && nuzky_engine::export::hdr_unavailable(&project).is_none(),
        chapters: request.chapters && !project.chapters.is_empty(),
        ..request
    })
}

/// Exports the files one after another as one job, from the project as it is now. Everything that would fail one of
/// them is checked before the first starts; one that fails later ends the job, and the files before it stay.
pub fn start_export(
    app: &AppHandle,
    files: Vec<ExportFile>,
    replace_existing: bool,
    replace_credits: bool,
    (replace_captions, replace_chapters): (bool, bool),
    expected_epoch: Option<&str>,
) -> Result<String, String> {
    let taken: Vec<String> =
        files.iter().filter_map(|file| check_destination(Path::new(&file.path), replace_existing).err()).collect();
    let exists =
        |why: &String| why.strip_prefix("DESTINATION_EXISTS: ")?.strip_suffix(" already exists").map(str::to_owned);
    match taken.iter().map(exists).collect::<Option<Vec<_>>>() {
        Some(names) if names.len() > 1 => {
            return Err(format!("DESTINATION_EXISTS: {} already exist", names.join(", ")));
        }
        _ => taken.into_iter().next().map_or(Ok(()), Err)?,
    }
    let state = app.state::<AppState>();
    let host = crate::lock_session(&state.session, expected_epoch)?.host.clone();
    let several = files.len() > 1;
    if several {
        nuzky_core::export::takes_several(Path::new(&files[0].path))?;
    }
    let (mut exports, mut refused) = (Vec::new(), Vec::new());
    for ExportFile { timeline_id, path, options: mut request } in files {
        if timeline_id.is_some() {
            request = suited(&host, timeline_id.as_deref(), request)?;
        }
        let options =
            ExportOptions { replace_credits, replace_captions, replace_chapters, ..request.options(replace_existing) };
        let of = timeline_id.as_deref();
        // Questions about files that exist name them and are asked together; anything else says which timeline it is about.
        let about = |why: String| match (several, of.map(|id| host.session.state_on(id))) {
            (true, Some(Ok(there))) => format!("“{}”: {why}", there.project.open_timeline().1),
            _ => why,
        };
        match nuzky_core::export::prepare(&host, of, PathBuf::from(path), options, request.srt, request.chapters) {
            Ok(export) => exports.push(export),
            Err(why) if why.starts_with("CREDITS_EXIST: ") || why.starts_with("CAPTIONS_EXIST: ") => {
                refused.push(why);
            }
            Err(why) => return Err(about(why)),
        }
    }
    if let Some(question) = nuzky_core::export::ask_together(&refused) {
        return Err(question);
    }
    let out = exports.first().ok_or("Choose a timeline to export")?.out.clone();
    drop(host);
    let id = format!("export:{}", new_id());
    let cancel = register(app, &id).ok_or("An export is already running")?;
    let (app, cache, job_id) = (app.clone(), state.cache_dir.clone(), id.clone());
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let name = |out: &Path| out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let count = exports.len();
            let label = match count {
                1 => format!("Exporting {}", name(&out)),
                _ => format!("Exporting {count} timelines"),
            };
            let mut rep = Reporter::new(&app, &job_id, "export", label);
            let mut notes = Vec::new();
            let (mut wrote, mut wrote_beside) = (Vec::new(), Vec::new());
            let result = catching(|| {
                for (done, export) in exports.into_iter().enumerate() {
                    check_cancelled(&cancel)?;
                    let file = name(&export.out);
                    let (video, beside) = (export.out.clone(), export.files_beside());
                    let mut report = |p: f32, phase: Option<&str>| match count {
                        1 => rep.progress(p, phase),
                        _ => {
                            let phase = phase.map(|phase| format!("{} of {count} · {file} · {phase}", done + 1));
                            rep.progress((done as f32 + p) / count as f32, phase.as_deref());
                        }
                    };
                    let exported = export
                        .run(&cache, &cancel, &mut report, || refresh_mattes(&app))
                        .map_err(|error| if count == 1 { error } else { error.context(file.clone()) })?;
                    let said = |note| if count == 1 { note } else { format!("{file}: {note}") };
                    notes.extend(exported.note.map(said).filter(|note| !notes.contains(note)));
                    wrote.push(video);
                    wrote_beside.extend(beside);
                }
                Ok(())
            });
            if result.is_ok() {
                rep.note((!notes.is_empty()).then(|| notes.join(" ")));
                wrote.append(&mut wrote_beside);
                rep.wrote(wrote);
            }
            rep.finish(result.map(|()| Some(out.to_string_lossy().into_owned())), cancel.load(Ordering::Relaxed));
            unregister(&app, &job_id);
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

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

/// Keeps the model the user picked for captions and transcripts, which agents use too; the one Nuzky would use for
/// `language` lets Nuzky choose again.
#[tauri::command]
pub async fn pick_speech_model(model: String, language: String) -> CmdResult<()> {
    nuzky_mcp::speech_models::pick(&model, &language).map_err(crate::err)
}

/// Keeps the spoken language the user picked, in which agents recognise speech too.
#[tauri::command]
pub async fn pick_speech_language(language: String) -> CmdResult<()> {
    nuzky_mcp::speech_models::pick_language(&language).map_err(crate::err)
}

/// Whether ElevenLabs recognises speech, what it would charge for the speech `clip_ids` play, or all of it, and whether
/// this computer falls short in the language with `model`.
#[tauri::command]
pub async fn online_speech(
    app: AppHandle,
    model: String,
    language: String,
    clip_ids: Option<Vec<String>>,
) -> CmdResult<OnlineSpeech> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        let project = host.session.state()?.project;
        nuzky_core::online_speech::look(Some(&project), &host.transcripts, (&model, &language), clip_ids.as_deref())
    })
    .await
    .map_err(err)?
    .map_err(crate::err)
}

/// Keeps whether ElevenLabs recognises speech from now on. On means that the user was told what it gets and that it
/// charges them, and agreed.
#[tauri::command]
pub async fn set_online_speech(on: bool) -> CmdResult<()> {
    let keep = if on { nuzky_mcp::online_speech::agree } else { nuzky_mcp::online_speech::turn_off };
    tauri::async_runtime::spawn_blocking(keep).await.map_err(err)?.map_err(crate::err)
}

/// Whether to say now that a crash moved recognition from the graphics card to the processor; true once a crash.
#[tauri::command]
pub async fn speech_card_notice() -> bool {
    nuzky_analysis::tell_card_failed()
}

/// Whether to say now that the model Fast is gone; true once, to somebody who had it.
#[tauri::command]
pub async fn retired_model_notice() -> bool {
    nuzky_mcp::speech_models::tell_retired()
}

/// Recognises speech on the graphics card again after it crashed Nuzky.
#[tauri::command]
pub async fn use_speech_card() -> CmdResult<()> {
    nuzky_analysis::use_card_again().map_err(err)
}

#[tauri::command]
pub fn start_speech_setup(app: AppHandle, model: String, language: String) -> Result<String, String> {
    let language = nuzky_mcp::speech_models::likely(&language).to_owned();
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
            ensure_sound(&state, &open);
        }
    });
    if let Err(error) = spawn {
        unregister(&app, &id);
        return Err(format!("Starting the cover model download: {error}"));
    }
    Ok(id)
}

use nuzky_core::online_speech::OnlineSpeech;
pub(crate) use nuzky_core::speech::{CaptionRequest, SpeechRequest};
use nuzky_mcp::style::Hearing;
use nuzky_mcp::transcript::Timing;

/// The project a job was started for, as the job reaches it on the desktop: while it is still the open one.
pub(crate) struct Opened {
    app: AppHandle,
    host: Weak<Host>,
    timeline: String,
}

impl Opened {
    /// The open project, for a job started now.
    pub(crate) fn of(app: &AppHandle, host: &Arc<Host>) -> Self {
        let timeline = host.session.timeline().0;
        Self { app: app.clone(), host: Arc::downgrade(host), timeline }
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

    fn timeline(&self) -> &str {
        &self.timeline
    }
}

/// Starts the job `kind:<new id>` labelled `label` on its own thread: `work` gets its stop flag and its progress, and
/// its answer is the job's output. `busy` is why it did not start, `starting` names it when no thread could start.
pub(crate) fn start_job(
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

/// Splits the sound of the clips into voice and background, as one undo step once their files are split; the model is
/// downloaded first when it is missing, which the app asked the user about.
#[tauri::command]
pub fn start_split_sound(
    app: AppHandle,
    clip_ids: Vec<String>,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let (open, view) = {
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        (Opened::of(&app, &current.host), current.host.session.state().map_err(crate::err)?)
    };
    nuzky_vision::runtime::require().map_err(crate::err)?;
    let cache = state.cache_dir.clone();
    let busy = ("Another sound is being split", "Starting to split the sound");
    start_job(&app, "split-sound", "Splitting voice and background".into(), busy, move |cancel, report| {
        let (step, made) = nuzky_core::split::split_sound(&open, &view, &clip_ids, &cache, cancel, report)?;
        Ok(Some(
            serde_json::json!({"revision": step.revision, "sessionEpoch": step.session_epoch, "clips": made})
                .to_string(),
        ))
    })
}

/// Files of the open project whose clips play the voice or the background alone and that are not split here yet.
#[tauri::command]
pub async fn stems_missing(app: AppHandle) -> Result<Vec<String>, String> {
    let state = app.state::<AppState>();
    let project = state.project()?;
    Ok(nuzky_engine::stems::missing(&state.cache_dir, &project).into_iter().map(|asset| asset.id.clone()).collect())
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
    refresh: bool,
    any_model: bool,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let (model, language) = (request.model.clone(), request.language.clone());
    start_speech(
        app,
        SpeechRequest { model, language, refresh, any_model, timing: Timing::Download, captions: Some(request) },
        expected_epoch.as_deref(),
    )
}

#[tauri::command]
pub fn start_transcript(
    app: AppHandle,
    model: String,
    language: String,
    refresh: bool,
    any_model: bool,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    let timing = Timing::Download;
    let request = SpeechRequest { model, language, refresh, any_model, timing, captions: None };
    start_speech(app, request, expected_epoch.as_deref())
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
    let window = app.clone();
    start_job(&app, request.kind(), request.label(), busy, move |cancel, report| {
        nuzky_core::speech::run_speech(&open, (&store, &cache), assets, &request, cancel, report, &mut |words| {
            window.emit("speech-heard", words).ok();
        })
    })
}

pub use nuzky_core::style::StylePair;

/// Learns the creator's style from 1 to 3 pairs the way `nuzky style learn` does, so the same
/// files teach the same. A pair that does not match is skipped and says why; the style changes
/// only when the creator accepts what was learned.
#[tauri::command]
pub fn start_style_learning(app: AppHandle, pairs: Vec<StylePair>) -> Result<String, String> {
    if !(1..=3).contains(&pairs.len()) {
        return Err("Choose 1 to 3 recordings, each with the video you cut from it.".into());
    }
    let id = format!("style:{}", new_id());
    let cancel = register(&app, &id).ok_or("Speech is already being recognised. Try again when it is done.")?;
    let (app, cache, job_id) = (app.clone(), app.state::<AppState>().cache_dir.clone(), id.clone());
    std::thread::Builder::new()
        .name("style".into())
        .spawn(move || {
            let mut rep = Reporter::new(&app, &job_id, "style", "Learning your style".into());
            let result = catching(|| {
                nuzky_core::style::learn_pairs(
                    &job_id,
                    &pairs,
                    &Hearing::default(),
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
#[tauri::command]
pub fn start_timeline_learning(app: AppHandle, paths: Vec<String>) -> Result<String, String> {
    if paths.is_empty() {
        return Err("Choose a project to learn from.".into());
    }
    let id = format!("style:{}", new_id());
    let cancel = register(&app, &id).ok_or("Speech is already being recognised. Try again when it is done.")?;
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
#[tauri::command]
pub fn start_template_learning(app: AppHandle, path: Option<String>, link: Option<String>) -> Result<String, String> {
    if path.is_some() == link.is_some() {
        return Err("Choose a finished video or paste a link.".into());
    }
    let id = format!("style:{}", new_id());
    let cancel = register(&app, &id).ok_or("Speech is already being recognised. Try again when it is done.")?;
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
    let hearing = Hearing::default();
    nuzky_core::style::template_model(&hearing, cancel, &mut |p, phase| rep.progress(p, phase))?;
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
        nuzky_core::style::measure_template(&path, name.as_deref(), start, &hearing, cache, cancel, &mut |p, phase| {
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

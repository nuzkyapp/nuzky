//! Prototype of the engine for the phone app. The native shell calls three C functions: `nz_call` runs a method
//! with JSON arguments and answers `{"ok": …}` or `{"error": "…"}`, `nz_listen` names the function that receives
//! preview frames, playback, job progress and project changes, and `nz_free` frees an answer.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use nuzky_analysis::{CaptionGrouping, VAD_MODEL, align_model, models_dir};
use nuzky_engine::audio::{ensure_pcm, has_audio};
use nuzky_engine::edit::{EditCmd, caption_preset, new_id};
use nuzky_engine::export::{ExportOptions, export};
use nuzky_engine::model::{Asset, AssetKind, Project};
use nuzky_engine::render::{Renderer, Wait};
use nuzky_mcp::model_download::{self, Integrity, huggingface};
use nuzky_mcp::transcript;
use nuzky_session::host::Host;
use nuzky_session::{Expect, Mode, ProjectSession};
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "../../../src-tauri/src/audio_out.rs"]
mod audio_out;
mod bench;
mod player;

use player::{Msg, Player};

pub type Listener = extern "C" fn(kind: *const c_char, json: *const c_char, data: *const u8, len: usize);

static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
static APP: Mutex<Option<App>> = Mutex::new(None);
static JOBS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

struct App {
    cache: PathBuf,
    host: Option<Arc<Host>>,
    player: Option<Player>,
}

const SPEECH_MODELS: &[(&str, &str, Integrity<'static>)] = &[
    (
        "base",
        "Fast",
        Integrity { size: 147_951_465, sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe" },
    ),
    (
        "small",
        "Balanced",
        Integrity { size: 487_601_967, sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b" },
    ),
    (
        "large-v3-turbo-q5_0",
        "Most accurate",
        Integrity { size: 574_041_195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2" },
    ),
];
const VAD_INTEGRITY: Integrity<'static> =
    Integrity { size: 885_098, sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf" };
pub(crate) const LANGUAGE: &str = "cs";

pub(crate) fn emit(kind: &str, value: &Value, data: &[u8]) {
    let Some(listener) = *LISTENER.lock().unwrap() else { return };
    let (Ok(kind), Ok(text)) = (CString::new(kind), CString::new(value.to_string())) else { return };
    listener(kind.as_ptr(), text.as_ptr(), data.as_ptr(), data.len());
}

/// # Safety
/// `listener` stays callable from any thread for the life of the process.
#[unsafe(no_mangle)]
pub extern "C" fn nz_listen(listener: Listener) {
    *LISTENER.lock().unwrap() = Some(listener);
}

/// # Safety
/// `method` and `args` are NUL-terminated UTF-8; the answer is freed with `nz_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nz_call(method: *const c_char, args: *const c_char) -> *mut c_char {
    let text = |ptr: *const c_char| unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    let (method, args) = (text(method), text(args));
    let answer = std::panic::catch_unwind(|| {
        let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
        call(&method, &args)
    })
    .unwrap_or_else(|_| Err(anyhow!("{method} crashed")));
    let answer = match answer {
        Ok(value) => json!({ "ok": value }),
        Err(error) => json!({ "error": format!("{error:#}") }),
    };
    CString::new(answer.to_string()).unwrap_or_default().into_raw()
}

/// # Safety
/// `answer` came from `nz_call` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nz_free(answer: *mut c_char) {
    if !answer.is_null() {
        drop(unsafe { CString::from_raw(answer) });
    }
}

fn call(method: &str, args: &Value) -> Result<Value> {
    let str_arg = |name: &str| args[name].as_str().map(str::to_owned).with_context(|| format!("{name} is missing"));
    let int_arg = |name: &str| args[name].as_i64().with_context(|| format!("{name} is missing"));
    if method == "setup" {
        return setup(PathBuf::from(str_arg("dataDir")?), PathBuf::from(str_arg("cacheDir")?));
    }
    let mut guard = APP.lock().unwrap();
    let app = guard.as_mut().context("Call setup first")?;
    match method {
        "speechModels" => Ok(speech_models()),
        "downloadModels" => {
            let ids: Vec<String> = serde_json::from_value(args["models"].clone())?;
            download_models(ids)
        }
        "newProject" => {
            let paths: Vec<String> = serde_json::from_value(args["paths"].clone())?;
            new_project(app, &paths, args["name"].as_str())
        }
        "snapshot" => snapshot(host(app)?),
        "view" => player(app)?.send(Msg::View(int_arg("width")? as u32, int_arg("height")? as u32)),
        "play" => player(app)?.send(Msg::Play),
        "pause" => player(app)?.send(Msg::Pause),
        "seek" => player(app)?.send(Msg::Seek(int_arg("tUs")?)),
        "stats" => player(app)?.stats(args["reset"].as_bool().unwrap_or(false)),
        "undo" | "redo" => {
            let host = host(app)?.clone();
            if method == "undo" {
                host.session.undo()?
            } else {
                host.session.redo()?
            };
            changed(app)
        }
        "export" => {
            let project = host(app)?.session.state()?.project;
            let fps = args["fps"].as_u64().map(|fps| fps as u32);
            let resolution = args["resolution"].as_u64().map(|side| side as u32);
            start_export(project, app.cache.clone(), PathBuf::from(str_arg("path")?), resolution, fps)
        }
        "captions" => {
            let model = str_arg("model")?;
            let preset = args["preset"].as_str().unwrap_or("Karaoke").to_owned();
            let language = args["language"].as_str().unwrap_or(LANGUAGE).to_owned();
            let measure = args["measureWords"].as_bool().unwrap_or(true);
            start_captions(host(app)?.clone(), model, language, measure, preset)
        }
        "thumbs" => {
            let project = host(app)?.session.state()?.project;
            let size = (int_arg("width")? as u32, int_arg("height")? as u32);
            let kind = if args["still"].as_bool() == Some(true) { "still" } else { "thumbs" };
            start_thumbs(kind, project, app.cache.clone(), int_arg("count")? as usize, size)
        }
        "bench" => {
            let plan = bench::plan_from(args, &app.cache)?;
            spawn_job("bench", move |cancel, report| bench::run(&plan, cancel, report))
        }
        "memory" => Ok(json!({ "peakMb": bench::peak_memory_mb() })),
        "benchExport" => {
            let project = bench::first_seconds(project_from(&[PathBuf::from(str_arg("video")?)])?, 30);
            let side = int_arg("side")? as u32;
            start_export(project, app.cache.clone(), PathBuf::from(str_arg("out")?), Some(side), Some(30))
        }
        "benchCaptions" => {
            let (speech, model, cache) = (PathBuf::from(str_arg("speech")?), str_arg("model")?, app.cache.clone());
            let measured = args["measured"].as_bool().unwrap_or(true);
            spawn_job("captions", move |cancel, report| {
                bench::captions_once(&speech, &model, measured, &cache, cancel, &mut |part| report(part, "Recognising speech"))
            })
        }
        "cancel" => {
            let id = str_arg("id")?;
            let jobs = JOBS.lock().unwrap();
            let cancel = jobs.as_ref().and_then(|jobs| jobs.get(&id)).context("No such job")?;
            cancel.store(true, Ordering::Relaxed);
            Ok(Value::Null)
        }
        _ => bail!("Unknown method {method}"),
    }
}

fn host(app: &App) -> Result<&Arc<Host>> {
    app.host.as_ref().context("No project is open")
}

fn player(app: &App) -> Result<&Player> {
    app.player.as_ref().context("No project is open")
}

fn setup(data: PathBuf, cache: PathBuf) -> Result<Value> {
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&cache)?;
    // SAFETY: the shell calls setup once, before anything in the engine reads the environment.
    unsafe { std::env::set_var("NUZKY_DATA_DIR", &data) };
    let log = std::fs::OpenOptions::new().create(true).append(true).open(cache.join("nuzky.log"))?;
    log::set_boxed_logger(Box::new(FileLog(Mutex::new(log)))).ok();
    log::set_max_level(log::LevelFilter::Info);
    *APP.lock().unwrap() = Some(App { cache, host: None, player: None });
    Ok(json!({ "dataDir": data, "modelsDir": models_dir() }))
}

struct FileLog(Mutex<std::fs::File>);

impl log::Log for FileLog {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        use std::io::Write;
        let line =
            format!("{:?} {} {}: {}\n", std::time::SystemTime::now(), record.level(), record.target(), record.args());
        self.0.lock().unwrap().write_all(line.as_bytes()).ok();
    }

    fn flush(&self) {}
}

fn installed(path: &Path, size: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|file| file.len() == size)
}

fn speech_models() -> Value {
    let dir = models_dir();
    let aligner = align_model(LANGUAGE).expect("Czech has a word timing model");
    json!({
        "models": SPEECH_MODELS.iter().map(|(id, label, integrity)| json!({
            "id": id, "label": label, "bytes": integrity.size,
            "installed": installed(&dir.join(format!("ggml-{id}.bin")), integrity.size),
        })).collect::<Vec<_>>(),
        "voiceDetector": { "bytes": VAD_INTEGRITY.size, "installed": installed(&dir.join(VAD_MODEL), VAD_INTEGRITY.size) },
        "wordTiming": { "bytes": aligner.size, "installed": installed(&dir.join(aligner.file), aligner.size) },
    })
}

fn download_models(ids: Vec<String>) -> Result<Value> {
    let dir = models_dir();
    let aligner = align_model(LANGUAGE).expect("Czech has a word timing model");
    let mut files = vec![(
        huggingface(&format!("https://huggingface.co/ggml-org/whisper-vad/resolve/main/{VAD_MODEL}")),
        dir.join(VAD_MODEL),
        VAD_INTEGRITY,
    )];
    files.push((
        huggingface(aligner.url),
        dir.join(aligner.file),
        Integrity { size: aligner.size, sha256: aligner.sha256 },
    ));
    for id in &ids {
        let (_, _, integrity) = SPEECH_MODELS.iter().find(|(model, ..)| model == id).context("Unknown speech model")?;
        let url = huggingface(&format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{id}.bin"));
        files.push((url, dir.join(format!("ggml-{id}.bin")), *integrity));
    }
    spawn_job("models", move |cancel, report| {
        let total: u64 = files.iter().map(|(_, _, integrity)| integrity.size).sum();
        let mut done = 0;
        for (url, path, integrity) in &files {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let share = integrity.size as f32 / total as f32;
            let before = done as f32 / total as f32;
            model_download::download(url, path, *integrity, cancel, |part| report(before + part * share, &name))?;
            done += integrity.size;
        }
        Ok(speech_models())
    })
}

fn canvas_for(width: u32, height: u32) -> (u32, u32) {
    const FORMATS: [(u32, u32); 4] = [(1080, 1920), (1920, 1080), (1080, 1080), (1080, 1350)];
    let ratio = f64::from(width) / f64::from(height.max(1));
    if let Some(&format) = FORMATS.iter().find(|(w, h)| (f64::from(*w) / f64::from(*h) / ratio - 1.0).abs() < 0.02) {
        return format;
    }
    let scale = 1080.0 / f64::from(width.min(height).max(1));
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).clamp(16, 7680) & !1;
    (side(width), side(height))
}

/// A project with the media on its timeline, in the format of the first picture, as the desktop's new project.
pub(crate) fn project_from(paths: &[PathBuf]) -> Result<Project> {
    let assets = paths.iter().map(|path| nuzky_engine::media::probe(path, new_id())).collect::<Result<Vec<Asset>>>()?;
    let first = assets.first().context("Choose a video")?;
    let name = Path::new(&first.path).file_stem().map(|stem| stem.to_string_lossy().into_owned());
    let mut project = Project::new(name.as_deref().unwrap_or("Untitled"));
    if let Some(first) = assets.iter().find(|a| a.kind != AssetKind::Audio && a.width > 0) {
        let (width, height) = canvas_for(first.width, first.height);
        project.apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None })?;
    }
    let ids: Vec<String> = assets.iter().map(|asset| asset.id.clone()).collect();
    project.apply(EditCmd::AddAssets { assets: assets.clone() })?;
    for id in ids {
        project.apply(EditCmd::AddClip { asset_id: id, start_us: None, track_id: None })?;
    }
    nuzky_session::validate(&project)?;
    Ok(project)
}

fn new_project(app: &mut App, paths: &[String], name: Option<&str>) -> Result<Value> {
    let mut project = project_from(&paths.iter().map(PathBuf::from).collect::<Vec<_>>())?;
    if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
        project.name = name.trim().to_owned();
    }
    let path = nuzky_engine::data_dir().context("No data folder")?.join("projects").join(format!("{}.nuzky", new_id()));
    std::fs::create_dir_all(path.parent().unwrap())?;
    {
        let _lock = nuzky_session::lock_project(&path, true)?;
        nuzky_session::write_json_atomic(&path, &project)?;
    }
    app.player.take();
    let session = ProjectSession::open(&path, Mode::Write, None)?;
    let host = Arc::new(Host::new(session, app.cache.clone())?);
    let project = Arc::new(host.session.state()?.project);
    app.player = Some(Player::start(project.clone(), app.cache.clone()));
    app.host = Some(host.clone());
    let cache = app.cache.clone();
    spawn_job("audio", move |cancel, report| {
        let heard: Vec<&Asset> = project.assets.iter().filter(|asset| has_audio(asset)).collect();
        for (index, asset) in heard.iter().enumerate() {
            ensure_pcm(&cache, asset, |part| {
                report((index as f32 + part) / heard.len() as f32, "Preparing sound");
                if cancel.load(Ordering::Relaxed) { Err(anyhow!("CANCELLED")) } else { Ok(()) }
            })?;
        }
        Ok(Value::Null)
    })?;
    snapshot(&host)
}

fn snapshot(host: &Host) -> Result<Value> {
    let state = host.session.state()?;
    Ok(json!({ "project": state.project, "revision": state.stamp.revision, "path": host.session.path() }))
}

/// Sends the project as it is now to the preview and the shell.
fn changed(app: &App) -> Result<Value> {
    let snap = snapshot(host(app)?)?;
    let project: Project = serde_json::from_value(snap["project"].clone())?;
    player(app)?.send(Msg::Project(Arc::new(project)))?;
    emit("project", &snap, &[]);
    Ok(snap)
}

type Report<'a> = &'a mut dyn FnMut(f32, &str);

fn spawn_job(
    kind: &'static str,
    work: impl FnOnce(&AtomicBool, Report) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    let id = format!("{kind}:{}", new_id());
    let cancel = Arc::new(AtomicBool::new(false));
    JOBS.lock().unwrap().get_or_insert_default().insert(id.clone(), cancel.clone());
    let job = id.clone();
    std::thread::Builder::new().name(kind.into()).spawn(move || {
        let started = Instant::now();
        let (mut last, mut last_phase) = (-1.0f32, String::new());
        let mut report = |progress: f32, phase: &str| {
            if progress - last >= 0.005 || phase != last_phase {
                (last, last_phase) = (progress, phase.to_owned());
                log::info!("{job} {progress:.3} {phase}");
                emit("job", &json!({ "id": job, "kind": kind, "progress": progress, "phase": phase }), &[]);
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&cancel, &mut report)))
            .unwrap_or_else(|_| Err(anyhow!("{kind} crashed")));
        let seconds = started.elapsed().as_secs_f64();
        let end = match result {
            Ok(result) => json!({ "id": job, "kind": kind, "done": true, "result": result, "seconds": seconds }),
            Err(error) => {
                let cancelled = cancel.load(Ordering::Relaxed);
                json!({ "id": job, "kind": kind, "done": true, "cancelled": cancelled, "error": format!("{error:#}"), "seconds": seconds })
            }
        };
        log::info!("{job} ended: {end}");
        JOBS.lock().unwrap().get_or_insert_default().remove(&job);
        emit("job", &end, &[]);
    })?;
    Ok(json!(id))
}

fn start_export(
    project: Project,
    cache: PathBuf,
    out: PathBuf,
    resolution: Option<u32>,
    fps: Option<u32>,
) -> Result<Value> {
    spawn_job("export", move |cancel, report| {
        let options = ExportOptions { resolution, fps, ..ExportOptions::default() };
        export(&project, &cache, &out, &options, cancel, |p| report(p.fraction, p.phase.label()))?;
        Ok(json!({ "path": out, "bytes": std::fs::metadata(&out)?.len() }))
    })
}

fn start_captions(
    host: Arc<Host>,
    model: String,
    language: String,
    measure_words: bool,
    preset: String,
) -> Result<Value> {
    let dir = models_dir();
    let models = (dir.join(format!("ggml-{model}.bin")), dir.join(VAD_MODEL));
    if !models.0.is_file() || !models.1.is_file() {
        bail!("MODEL_MISSING: Download the {model} speech model first.");
    }
    let look = caption_preset(&preset).context("Unknown caption style")?.clone();
    spawn_job("captions", move |cancel, report| {
        let view = host.session.state()?;
        let heard = transcript::heard_assets(&view.project);
        let assets: Vec<&Asset> = view.project.assets.iter().filter(|a| heard.contains(&a.id)).collect();
        anyhow::ensure!(!assets.is_empty(), "No video clip with sound to caption.");
        let started = Instant::now();
        let mut aligning_at = None;
        let mut detected = None;
        for asset in assets {
            let mut stage = |stage| match stage {
                transcript::Stage::Recognising(part) => report(part * 0.5, "Recognising speech"),
                transcript::Stage::Aligning(part) => {
                    aligning_at.get_or_insert_with(Instant::now);
                    report(0.5 + part * 0.5, "Measuring word times")
                }
                transcript::Stage::DownloadingAligner(_) | transcript::Stage::Waiting => {}
            };
            let store = &host.transcripts;
            let record = if measure_words {
                transcript::recognise(store, asset, &host.cache_dir, &model, &models, &language, cancel, &mut stage)?
            } else {
                transcript::recognise_estimated(
                    store,
                    asset,
                    &host.cache_dir,
                    &model,
                    &models,
                    &language,
                    cancel,
                    &mut stage,
                )?
            };
            detected.get_or_insert(record.language);
        }
        let recognised = started.elapsed();
        let derived = transcript::derive(&view.project, &host.transcripts)?;
        anyhow::ensure!(!derived.words.is_empty(), "No speech was recognised.");
        report(1.0, "Grouping captions");
        let energy =
            nuzky_analysis::prepared_word_energy(&view.project, &derived.words, &derived.sources, &host.cache_dir)?;
        let keys = nuzky_analysis::key_words(&derived.words, &energy);
        let (cmd, count) =
            transcript::caption_edit_in(&derived.words, &keys, &view.project, look, CaptionGrouping::default(), None)?;
        host.session.edit(
            vec![cmd],
            None,
            Expect { revision: None, speech_layout_key: Some(view.speech_layout_key) },
        )?;
        let guard = APP.lock().unwrap();
        if let Some(app) = guard.as_ref().filter(|app| app.host.as_ref().is_some_and(|h| Arc::ptr_eq(h, &host))) {
            changed(app)?;
        }
        let whisper = aligning_at.map_or(recognised, |at| at - started);
        Ok(json!({
            "captions": count, "words": derived.words.len(), "measured": measure_words, "language": detected,
            "whisperSeconds": whisper.as_secs_f64(), "alignSeconds": (recognised - whisper).as_secs_f64(),
        }))
    })
}

fn start_thumbs(
    kind: &'static str,
    project: Project,
    cache: PathBuf,
    count: usize,
    (width, height): (u32, u32),
) -> Result<Value> {
    spawn_job(kind, move |cancel, report| {
        let mut renderer = Renderer::new()?;
        let dir = cache.join("mobile-thumbs");
        std::fs::create_dir_all(&dir)?;
        let duration = project.duration_us();
        let mut paths = Vec::new();
        for index in 0..count {
            if cancel.load(Ordering::Relaxed) {
                bail!("CANCELLED");
            }
            let t = (duration * index as i64 / count.max(1) as i64).max(if count == 1 { duration / 3 } else { 0 });
            let rgba = renderer.render(&project, t, width, height, Wait::Exact, false)?;
            let path = dir.join(format!("{}-{index}.png", new_id()));
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(&path)?), width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.write_header()?.write_image_data(&rgba)?;
            paths.push(path);
            report((index + 1) as f32 / count as f32, "Drawing thumbnails");
        }
        Ok(json!(paths))
    })
}

//! The engine of the phone app. The native shell calls three C functions: `nz_call` runs a method with JSON
//! arguments and answers `{"ok": …}` or `{"error": "…"}`, `nz_listen` names the function that receives preview
//! frames, playback, job progress and project changes, and `nz_free` frees an answer.

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow};
use args::{Area, Args};
use nuzky_core::transcript::Target;
use nuzky_engine::export::Quality;
use serde_json::{Value, json};

mod ai;
mod args;
mod jobs;
mod look;
mod media;
mod open;
mod reels;
mod timeline;
mod transcript;
mod vision;
mod work;

pub type Listener = extern "C" fn(kind: *const c_char, json: *const c_char, data: *const u8, len: usize);

static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
static APP: Mutex<Option<App>> = Mutex::new(None);

/// The parts of the app that answer calls of their own.
const AREAS: &[Area] = &[look::AREA, timeline::AREA];

pub(crate) struct App {
    cache: PathBuf,
    open: Option<open::Open>,
    library: std::sync::Arc<nuzky_core::library::Library>,
}

/// Whether `host` is still the open project's, so work that finished late does not change a project closed meanwhile.
pub(crate) fn is_open(host: &std::sync::Arc<nuzky_session::host::Host>) -> bool {
    APP.lock()
        .unwrap()
        .as_ref()
        .and_then(|app| app.open.as_ref())
        .is_some_and(|open| std::sync::Arc::ptr_eq(&open.host, host))
}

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

/// Android calls this when the app loads the engine. FFmpeg's MediaCodec encoder reaches the codec through Java, so
/// it needs the app's virtual machine.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn JNI_OnLoad(vm: *mut std::ffi::c_void, _: *mut std::ffi::c_void) -> i32 {
    unsafe extern "C" {
        fn av_jni_set_java_vm(vm: *mut std::ffi::c_void, log: *mut std::ffi::c_void) -> i32;
    }
    unsafe { av_jni_set_java_vm(vm, std::ptr::null_mut()) };
    0x0001_0006
}

/// The shell names the app's virtual machine and a global reference to its context once, before playback; the sound
/// output reaches Android's audio through them.
///
/// # Safety
/// `vm` is the app's virtual machine and `context` a global reference that lives as long as the process.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nz_android_context(vm: *mut std::ffi::c_void, context: *mut std::ffi::c_void) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe { ndk_context::initialize_android_context(vm, context) });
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
        Err(error) => {
            log::warn!("{method}: {error:#}");
            json!({ "error": format!("{error:#}") })
        }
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

fn said(explain: fn(anyhow::Error) -> String) -> impl Fn(anyhow::Error) -> anyhow::Error {
    move |error| anyhow!(explain(error))
}

fn call(method: &str, args: &Value) -> Result<Value> {
    let given = Args(args);
    let text = |name: &str| given.text(name);
    let int = |name: &str| given.int(name);
    let level = || u8::try_from(int("level")?).context("level is 1 to 5");
    if method == "setup" {
        return setup(PathBuf::from(text("dataDir")?), PathBuf::from(text("cacheDir")?));
    }
    match method {
        "cancel" => return jobs::cancel(&text("id")?),
        "background" => {
            let on = given.flag("on");
            log::info!("background {on}");
            nuzky_analysis::hold_recognition(on);
            return Ok(Value::Null);
        }
        "chatgptStatus" => return ai::status(given.flag("renew")),
        "chatgptSignIn" => return ai::sign_in(given.flag("anotherAccount")),
        "chatgptSignOut" => return ai::sign_out(),
        "claudeStatus" => return ai::claude_status(),
        "claudeSetKey" => return ai::claude_set_key(&text("key")?),
        "claudeForget" => return ai::claude_forget(),
        "probe" => return Ok(media::probe(given.read("paths")?)),
        "stopSound" => {
            media::stop_preview();
            return Ok(Value::Null);
        }
        "aiModels" => return ai::models(),
        "cutLevel" => return Ok(serde_json::to_value(nuzky_mcp::cut_level::current()?)?),
        "setCutLevel" => return Ok(serde_json::to_value(nuzky_mcp::cut_level::set(level()?)?)?),
        "styleView" => return Ok(serde_json::to_value(nuzky_mcp::style::Store::default().view()?)?),
        "styleAct" => {
            let action = given.read("action")?;
            return Ok(serde_json::to_value(nuzky_mcp::style::Store::default().act(action)?)?);
        }
        _ => {}
    }
    if let Some(answer) = AREAS.iter().find_map(|area| (area.free)(method, &given)) {
        return answer;
    }
    if method == "open" {
        if let Some(app) = APP.lock().unwrap().as_mut() {
            open::close(app);
        }
        open::wait_released(&PathBuf::from(text("path")?));
    }
    let mut guard = APP.lock().unwrap();
    let app = guard.as_mut().context("Call setup first")?;
    let cache = app.cache.clone();
    if let Some(answer) = AREAS.iter().find_map(|area| (area.app)(method, &given, app)) {
        return answer;
    }
    match method {
        "projects" => work::projects(&app.library, app.open.as_ref().map(|open| open.path.as_path())),
        "create" => {
            let media: Vec<PathBuf> = given.read("media")?;
            let path = work::create(&media, args["format"].as_str().unwrap_or("original"))?;
            open::open(app, &path)
        }
        "sampleProject" => Ok(json!(work::sample_project()?)),
        "projectFrame" => {
            let project = nuzky_session::store::load(&PathBuf::from(text("path")?))?;
            work::frame(project, int("tUs")?, (int("width")? as u32, int("height")? as u32), &cache)
        }
        "open" => open::open(app, &PathBuf::from(text("path")?)),
        "close" => {
            open::close(app);
            Ok(Value::Null)
        }
        "flush" => {
            if let Some(open) = &app.open {
                open.host.session.flush()?;
            }
            Ok(Value::Null)
        }
        "speechModels" => Ok(work::speech_models()),
        "removeSpeechModel" => {
            let others = app.open.as_ref().map(|open| open.host.jobs.running()).unwrap_or_default();
            nuzky_core::speech::remove_speech_model(&jobs::JOBS, others, &text("id")?).map_err(anyhow::Error::msg)?;
            Ok(work::speech_models())
        }
        "downloadModels" => {
            let ids: Vec<String> = given.read("models")?;
            work::download_models(ids, args["wordTiming"].as_bool().unwrap_or(true))
        }
        "visionModels" => Ok(vision::models()),
        "downloadVisionModels" => vision::download(args["set"].as_str().unwrap_or("all")),
        "sounds" => Ok(media::built_in()),
        "searchSounds" => media::search(text("query")?, given.read("kind")?, args["page"].as_u64().unwrap_or(1) as u32),
        "playSound" => {
            let source = match args["path"].as_str() {
                Some(path) => media::Source::File(path.to_owned()),
                None => media::Source::Library(text("id")?),
            };
            media::preview(source, cache)
        }
        "assetThumb" => media::thumb(given.read("asset")?, &cache),
        "cacheSize" => Ok(json!(nuzky_core::storage::size(&cache))),
        "clearCache" => {
            anyhow::ensure!(app.open.is_none(), "Close the project first.");
            work::clear_cache(&cache)?;
            Ok(Value::Null)
        }
        _ => {
            let open = app.open.as_ref().context("No project is open")?;
            if let Some(answer) = AREAS.iter().find_map(|area| (area.project)(method, &given, open, &cache)) {
                return answer;
            }
            match method {
                "snapshot" => open.snapshot(),
                "edit" => open.edit(given.read("cmds")?, args["key"].as_str(), given.epoch()),
                "resolveRecovery" => open.resolve_recovery(given.flag("restore"), given.epoch()),
                "undo" => open.undo(false, given.epoch()),
                "redo" => open.undo(true, given.epoch()),
                "transcript" => transcript::view(&open.host, level()?).map_err(said(nuzky_core::transcript::explain)),
                "suggestZooms" => transcript::suggest_zooms(&open.host).map_err(said(nuzky_core::zooms::explain)),
                "cutWords" | "removePauses" | "removeRetakes" | "correctWords" | "applyZooms" => {
                    open.check_epoch(given.epoch())?;
                    let key = text("key")?;
                    let done = match method {
                        "cutWords" => transcript::cut(
                            &open.host,
                            &key,
                            level()?,
                            Target::Words { delete: given.read("delete")?, hesitations: Vec::new() },
                        ),
                        "removePauses" => transcript::cut(
                            &open.host,
                            &key,
                            level()?,
                            Target::Pauses { only: given.read("only")?, hesitations: Vec::new(), sped: Vec::new() },
                        ),
                        "removeRetakes" => transcript::cut(&open.host, &key, level()?, Target::Retakes),
                        "correctWords" => {
                            transcript::correct(&open.host, &key, int("i")? as usize, text("text")?, text("expected")?)
                        }
                        _ => transcript::apply_zooms(
                            &open.host,
                            &key,
                            &given.read::<Vec<nuzky_mcp::zooms::WordZoom>>("zooms")?,
                        ),
                    };
                    let explain = match method {
                        "applyZooms" => nuzky_core::zooms::explain,
                        _ => nuzky_core::transcript::explain,
                    };
                    let mut done = done.map_err(said(explain))?;
                    done["snapshot"] = open.snapshot()?;
                    Ok(done)
                }
                "tool" => open.tool(&text("name")?, args["args"].clone()),
                "aiSend" => ai::send(
                    &open.host,
                    &open.path,
                    &cache,
                    ai::Send {
                        turn: text("turn")?,
                        text: text("text")?,
                        model: text("model")?,
                        effort: args["effort"].as_str().map(str::to_owned),
                        playhead_us: args["playheadUs"].as_i64(),
                        selection: given.read("selection").unwrap_or_default(),
                        style: given.flag("style"),
                    },
                ),
                "aiStop" => ai::stop(&open.host, args["turn"].as_str()),
                "peek" => open.preview(nuzky_preview::Msg::Project(std::sync::Arc::new(peeked(open, args)?))),
                "addSound" => media::add_sound(
                    open.host.clone(),
                    given.epoch().map(str::to_owned),
                    text("id")?,
                    int("startUs")?,
                    cache,
                ),
                "peaks" => media::peaks(&open.project()?, &text("assetId")?, &cache),
                "beats" => media::beats(&open.project()?, &text("clipId")?, cache),
                "reframe" => {
                    open.check_epoch(given.epoch())?;
                    let size = (int("width")? as u32, int("height")? as u32);
                    vision::reframe(open.host.clone(), size, given.read("clipIds")?)
                }
                "coverMask" => {
                    open.check_epoch(given.epoch())?;
                    let image = args["image"].as_str().map(str::to_owned);
                    vision::cover_mask(open.project()?, int("timeUs")?, image, cache)
                }
                "coverPick" => {
                    open.check_epoch(given.epoch())?;
                    vision::cover_pick(open.project()?, given.read("format")?, cache)
                }
                "view" => open.preview(nuzky_preview::Msg::Resize(int("width")? as u32, int("height")? as u32)),
                "play" => open.preview(nuzky_preview::Msg::Play),
                "pause" => open.preview(nuzky_preview::Msg::Pause),
                "seek" => open.preview(nuzky_preview::Msg::Seek(int("tUs")?)),
                "export" => work::export(
                    &open.host,
                    cache,
                    PathBuf::from(text("path")?),
                    args["resolution"].as_u64().map(|v| v as u32),
                    args["fps"].as_u64().map(|v| v as u32),
                    given.read::<Option<_>>("quality")?.unwrap_or(Quality::Recommended),
                ),
                "exportEstimate" => work::export_estimate(
                    &open.host,
                    args["resolution"].as_u64().map(|v| v as u32),
                    args["fps"].as_u64().map(|v| v as u32),
                ),
                "exportCover" => {
                    work::export_cover(open.project()?, given.read("format")?, PathBuf::from(text("path")?), cache)
                }
                "exportExtras" => work::export_extras(&open.host),
                "exportRecap" => work::export_recap(open.host.clone(), cache, PathBuf::from(text("path")?)),
                "captions" => work::captions(
                    open.host.clone(),
                    text("model")?,
                    args["language"].as_str().unwrap_or("auto").to_owned(),
                    args["measureWords"].as_bool().unwrap_or(true),
                    text("preset")?,
                    given.read("look")?,
                    args["maxWords"].as_u64().unwrap_or(2) as usize,
                ),
                "transcribe" => {
                    open.check_epoch(given.epoch())?;
                    work::transcribe(
                        open.host.clone(),
                        text("model")?,
                        args["language"].as_str().unwrap_or("auto").to_owned(),
                        args["measureWords"].as_bool().unwrap_or(true),
                    )
                }
                "makeReels" => {
                    open.check_epoch(given.epoch())?;
                    reels::make(&open.host, given.read("ids")?, given.read("finish")?)
                }
                "frame" => {
                    let project = match args.get("project") {
                        Some(project) if !project.is_null() => serde_json::from_value(project.clone())?,
                        _ => open.project()?,
                    };
                    let size = (int("width")? as u32, int("height")? as u32);
                    work::frame(project, int("tUs")?, size, &cache)
                }
                "thumbs" => {
                    let size = (int("width")? as u32, int("height")? as u32);
                    let still = given.flag("still");
                    work::thumbs(
                        if still { "still" } else { "thumbs" },
                        open.project()?,
                        cache,
                        int("count")? as usize,
                        size,
                    )
                }
                _ => Err(anyhow!("Unknown method {method}")),
            }
        }
    }
}

/// The project to show while a control is dragged, before its edit: the one given, or the session's again.
fn peeked(open: &open::Open, args: &Value) -> Result<nuzky_engine::model::Project> {
    match args.get("project") {
        Some(project) if !project.is_null() => {
            let project = serde_json::from_value(project.clone())?;
            nuzky_session::validate(&project)?;
            Ok(project)
        }
        _ => open.project(),
    }
}

fn setup(data: PathBuf, cache: PathBuf) -> Result<Value> {
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&cache)?;
    // SAFETY: the shell calls setup once, before anything in the engine reads the environment.
    unsafe { std::env::set_var("NUZKY_DATA_DIR", &data) };
    nuzky_engine::text::set_added_fonts(data.join("fonts"));
    nuzky_core::diagnostics::init(&cache, None);
    let mut app = APP.lock().unwrap();
    if app.is_none() {
        let library = std::sync::Arc::new(work::library(cache.clone()));
        *app = Some(App { cache, open: None, library });
    }
    Ok(json!({ "dataDir": data, "version": env!("CARGO_PKG_VERSION") }))
}

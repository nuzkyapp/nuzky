//! The engine of the phone app. The native shell calls three C functions: `nz_call` runs a method with JSON
//! arguments and answers `{"ok": …}` or `{"error": "…"}`, `nz_listen` names the function that receives preview
//! frames, playback, job progress and project changes, and `nz_free` frees an answer.

use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow};
use args::{Area, Args};
use nuzky_vision::separate;
use serde_json::{Value, json};

mod account;
mod ai;
mod args;
mod assistant;
mod colour;
mod cover;
mod elevenlabs;
mod export;
mod home;
mod jobs;
mod look;
mod media;
mod nearby;
mod open;
mod pauses;
mod picture;
mod platform;
mod prepare;
mod read_aloud;
mod reels;
mod sound;
mod style;
mod teams;
mod templates;
mod text;
mod timeline;
mod trash;
mod vision;
mod words;
mod work;

pub type Listener = extern "C" fn(kind: *const c_char, json: *const c_char, data: *const u8, len: usize);

static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
static APP: Mutex<Option<App>> = Mutex::new(None);

/// The parts of the app that answer calls of their own.
const AREAS: &[Area] = &[
    look::AREA,
    platform::AREA,
    home::AREA,
    sound::AREA,
    elevenlabs::AREA,
    read_aloud::AREA,
    words::AREA,
    timeline::AREA,
    pauses::AREA,
    picture::AREA,
    colour::AREA,
    text::AREA,
    assistant::AREA,
    account::AREA,
    teams::AREA,
    templates::AREA,
    nearby::AREA,
    style::AREA,
    reels::AREA,
    cover::AREA,
    export::AREA,
];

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

/// Reads the open project, for work on another thread.
pub(crate) fn with_open<T>(read: impl FnOnce(&open::Open, &Path) -> T) -> Option<T> {
    let app = APP.lock().unwrap();
    let app = app.as_ref()?;
    Some(read(app.open.as_ref()?, &app.cache))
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
        let phone = given.maybe_text("phone").unwrap_or("A phone");
        return setup(PathBuf::from(text("dataDir")?), PathBuf::from(text("cacheDir")?), phone);
    }
    match method {
        "cancel" => return jobs::cancel(&text("id")?),
        "chatgptStatus" => {
            let renew = given.flag("renew");
            return account::job(move || ai::status(renew));
        }
        "chatgptSignIn" => return ai::sign_in(given.flag("anotherAccount")),
        "chatgptSignOut" => return account::job(ai::sign_out),
        "aiKeys" => return ai::keys(),
        "aiSetKey" => {
            let (service, key) = (ai::service(given.read("provider")?)?, text("key")?);
            return account::job(move || ai::set_key(service, &key));
        }
        "checkKey" => {
            let whose = text("whose")?;
            return account::job(move || Ok(json!(ai::check_kept(&whose)?)));
        }
        "aiForgetKey" => return ai::forget_key(ai::service(given.read("provider")?)?),
        "probe" => return Ok(media::probe(given.read("paths")?)),
        "stopSound" => {
            media::stop_preview();
            return Ok(Value::Null);
        }
        "aiModels" => return account::job(ai::models),
        _ => {}
    }
    if let Some(answer) = AREAS.iter().find_map(|area| (area.free)(method, &given)) {
        return answer;
    }
    if method == "open" {
        let path = PathBuf::from(text("path")?);
        if let Some(app) = APP.lock().unwrap().as_mut()
            && open::at(app, &path).is_none()
        {
            open::close_for(app, &path)?;
        }
        open::wait_released(&path);
        let opened = {
            let _still = nuzky_core::nearby::still();
            let mut app = APP.lock().unwrap();
            open::open(app.as_mut().context("Call setup first")?, &path)?
        };
        nearby::opened();
        return Ok(opened);
    }
    let mut guard = APP.lock().unwrap();
    let app = guard.as_mut().context("Call setup first")?;
    let cache = app.cache.clone();
    if let Some(answer) = AREAS.iter().find_map(|area| (area.app)(method, &given, app)) {
        return answer;
    }
    match method {
        // In a project of a team the step is of that project alone.
        "cutLevel" => {
            let level = match &app.open {
                Some(open) => nuzky_mcp::cut_level::of(&open.host.session.state()?.project, &open.path)?,
                None => nuzky_mcp::cut_level::personal()?,
            };
            Ok(serde_json::to_value(level)?)
        }
        "setCutLevel" => {
            let set = match &app.open {
                Some(open) => {
                    let state = open.host.session.state()?;
                    let same = args["epoch"].as_str().is_none_or(|epoch| epoch == state.stamp.session_epoch);
                    anyhow::ensure!(same, "EPOCH_CHANGED: another project is open");
                    nuzky_mcp::cut_level::set(&state.project, &open.path, level()?)?
                }
                None => nuzky_mcp::cut_level::set_personal(level()?)?,
            };
            Ok(serde_json::to_value(set)?)
        }
        "projects" => work::projects(&app.library, app.open.as_ref().map(|open| open.path.as_path())),
        "create" => {
            let media: Vec<PathBuf> = given.read("media")?;
            let team = nuzky_core::teams::mark(given.maybe_text("account"), given.maybe_text("team"))?;
            let path = work::create(&media, args["format"].as_str().unwrap_or("original"), team)?;
            open::open(app, &path)
        }
        "projectFrame" => {
            let project = nuzky_session::store::load(&PathBuf::from(text("path")?))?;
            work::frame(project, int("tUs")?, (int("width")? as u32, int("height")? as u32), &cache)
        }
        "projectCover" => work::project_cover(&app.library, PathBuf::from(text("path")?), int("width")? as u32, cache),
        "projectMoment" => work::best_moment(PathBuf::from(text("path")?), cache),
        "close" => {
            let path = app.open.as_ref().map(|open| open.path.clone());
            open::close(app);
            // An empty project goes from the next list, once nothing holds it.
            if let Some(path) = path.filter(|_| given.flag("wait")) {
                drop(guard);
                open::wait_released(&path);
            }
            Ok(Value::Null)
        }
        "flush" => {
            if let Some(open) = &app.open {
                open.host.session.flush()?;
            }
            Ok(Value::Null)
        }
        "visionModels" => Ok(vision::models()),
        "downloadVisionModels" => vision::download(args["set"].as_str().unwrap_or("all")),
        "sounds" => {
            let mut sounds = nuzky_mcp::sounds::downloaded();
            sounds.extend(nuzky_mcp::sounds::built_in(""));
            Ok(json!(sounds))
        }
        "importSounds" => media::import_sounds(given.read("paths")?, given.read("kind")?),
        "listOwnSound" => {
            nuzky_mcp::sounds::list_own(&text("id")?, given.flag("listed"))?;
            Ok(Value::Null)
        }
        "searchSounds" => media::search(text("query")?, given.read("kind")?, args["page"].as_u64().unwrap_or(1) as u32),
        "playSound" => {
            let source = match args["path"].as_str() {
                Some(path) => media::Source::File(path.to_owned()),
                None => media::Source::Library(text("id")?),
            };
            media::preview(source, cache)
        }
        "assetThumb" => media::thumb(given.read("asset")?, &cache),
        "clearCache" => work::clear_cache(cache, app.open.as_ref().map(|open| open.host.clone())),
        _ => {
            let open = app.open.as_ref().context("No project is open")?;
            if let Some(answer) = AREAS.iter().find_map(|area| (area.project)(method, &given, open, &cache)) {
                return answer;
            }
            match method {
                "snapshot" => open.snapshot(),
                "edit" => open.edit(given.read("cmds")?, args["key"].as_str(), given.epoch()),
                "resolveRecovery" => open.resolve_recovery(given.flag("restore"), given.epoch()),
                "openTimeline" => {
                    open.check_epoch(given.epoch())?;
                    open.show_timeline(&text("timelineId")?)
                }
                "undo" => open.undo(false, given.epoch()),
                "redo" => open.undo(true, given.epoch()),
                "suggestZooms" => {
                    Ok(json!(nuzky_core::zooms::suggest(&open.host).map_err(said(nuzky_core::zooms::explain))?))
                }
                "applyZooms" => {
                    open.check_epoch(given.epoch())?;
                    let picked = given.read::<Vec<nuzky_mcp::zooms::WordZoom>>("zooms")?;
                    let (changed, skipped) = nuzky_core::zooms::apply(&open.host, &text("key")?, &picked)
                        .map_err(said(nuzky_core::zooms::explain))?;
                    Ok(json!({ "changed": changed, "skipped": skipped, "snapshot": open.snapshot()? }))
                }
                "aiSend" => {
                    assistant::keep_speech(&given)?;
                    ai::keep_agreed(&given);
                    let send = ai::Send {
                        turn: text("turn")?,
                        chat: text("chat")?,
                        text: text("text")?,
                        model: text("model")?,
                        effort: args["effort"].as_str().map(str::to_owned),
                        context: given.read("context")?,
                        team: given.read("team")?,
                    };
                    ai::send(&open.host, &open.path, &cache, send)
                }
                "aiStop" => ai::stop(&open.host, args["turn"].as_str()),
                "peaks" => media::peaks(&open.project()?, &text("assetId")?, given.read("stem")?, &cache),
                "reframe" => {
                    open.check_epoch(given.epoch())?;
                    let size = (int("width")? as u32, int("height")? as u32);
                    vision::reframe(open.host.clone(), size, given.read("clipIds")?)
                }
                "view" => open.preview(nuzky_preview::Msg::Resize(int("width")? as u32, int("height")? as u32)),
                "play" => {
                    let rate = args["rate"].as_f64();
                    open.preview(rate.map_or(nuzky_preview::Msg::Play, nuzky_preview::Msg::PlayAt))
                }
                "pause" => open.preview(nuzky_preview::Msg::Pause),
                "seek" => open.preview(nuzky_preview::Msg::Seek(int("tUs")?)),
                "exportExtras" => work::export_extras(&open.host),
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
                    work::thumbs(open.project()?, cache, int("count")? as usize, size)
                }
                _ => Err(anyhow!("Unknown method {method}")),
            }
        }
    }
}

/// `phone` is what the account's history calls this phone.
fn setup(data: PathBuf, cache: PathBuf, phone: &str) -> Result<Value> {
    std::fs::create_dir_all(&cache)?;
    home::starting(&cache);
    std::fs::create_dir_all(&data)?;
    // SAFETY: the shell calls setup once, before anything in the engine reads the environment.
    unsafe { std::env::set_var("NUZKY_DATA_DIR", &data) };
    nuzky_session::show_set_aside();
    nuzky_session::on_set_aside(|| emit("setAside", &Value::Null, &[]));
    account::init(phone);
    nuzky_core::diagnostics::init(&cache, None);
    platform::hear_sound();
    platform::limit_looking();
    nuzky_mcp::transcript::watch_recognition_with(|model| {
        Box::new(platform::MemoryWatch::start(format!("Recognising speech with {model}")))
    });
    nuzky_vision::speak::limit_memory(platform::lacks_memory_to_read);
    nuzky_mcp::speech_models::recommend_for_phone(|bytes| platform::lacks_memory(bytes).is_none());
    if platform::lacks_memory(separate::PHONE_MEMORY).is_none() {
        separate::install(nuzky_analysis::models_dir, separate::PHONE);
    }
    assistant::start();
    std::thread::spawn(nuzky_core::team::copies::sweep);
    let mut app = APP.lock().unwrap();
    if app.is_none() {
        let library = std::sync::Arc::new(work::library(cache.clone()));
        home::start(&library, &cache);
        *app = Some(App { cache, open: None, library: library.clone() });
        account::start();
        nearby::start(library);
    }
    home::started();
    Ok(json!({ "dataDir": data, "version": env!("CARGO_PKG_VERSION"), "limits": *nuzky_engine::edit::LIMITS }))
}

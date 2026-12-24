//! What the AI sheet needs beside sending a message (`ai`): the project's chats, pictures and videos attached to a
//! message, a message sent while the AI works, the questions about models its tools wait for, what its runs changed, and
//! the files it exported.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Error, Result};
use nuzky_core::agent_panel::{self as panel, PromptContext, chats_dir};
use nuzky_core::attachments::{AttachmentKind, attach_file, model_image};
use nuzky_core::model_question::{self, Download, ModelKind, ModelQuestion, Ui};
use nuzky_engine::media;
use nuzky_engine::model::AssetKind;
use nuzky_mcp::phone::{Phone, Speech};
use nuzky_mcp::transcript::{Timing, best_model};
use nuzky_preview::Msg;
use nuzky_session::Target;
use nuzky_session::host::Host;
use nuzky_session::store;
use nuzky_session::summary::RunChange;
use serde_json::{Value, json};

use crate::ai::PANEL;
use crate::args::{Area, Args};
use crate::open::Open;
use crate::work::{ENCODER, check_room};
use crate::{App, emit, jobs, prepare};

pub const AREA: Area = Area { free, app, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "answerModelQuestion" => answer(args),
        // A chat is saved as its project closes too.
        "aiChatSave" => save(args),
        _ => return None,
    })
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "aiAttach" => args.text("path").and_then(|path| attach(PathBuf::from(path), app.cache.clone())),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "aiChats" => {
            let path = open.path.clone();
            jobs::spawn("library", move |_, _| Ok(json!(panel::list_chats(&path).map_err(Error::msg)?)))
        }
        "aiChatOpen" => args.text("chat").and_then(|chat| open_chat(open.path.clone(), chat)),
        "aiNewChat" => {
            PANEL.stop_jobs();
            Ok(Value::Null)
        }
        "aiSteer" => steer(args, open, cache),
        "undoRun" => undo(args, open),
        "aiStopMember" => args.int("member").map(|member| {
            PANEL.stop_member(member.max(0) as usize);
            Value::Null
        }),
        "aiUseLook" => use_look(args, open),
        "aiShowLook" => show_look(args, open, cache),
        "aiLookStill" => look_still(args, open),
        _ => return None,
    })
}

/// Opens a chat of the project, once the pictures and videos attached in it are named where iOS keeps them now.
/// `remembered` says whether the AI can go on with it.
fn open_chat(project: PathBuf, chat: String) -> Result<Value> {
    panel::validate_chat_id(&chat).map_err(Error::msg)?;
    jobs::spawn("library", move |_, _| {
        if let Err(error) = follow_media(&chats_dir(&project).join(format!("{chat}.json"))) {
            log::warn!("moving what is attached in a chat: {error:#}");
        }
        Ok(json!(PANEL.open_chat(project, chat).map_err(Error::msg)?))
    })
}

fn follow_media(chat: &Path) -> Result<()> {
    let text = std::fs::read_to_string(chat)?;
    let saved: Value = serde_json::from_str(&text)?;
    let items = saved["items"].as_array().into_iter().flatten();
    let mut paths = items
        .flat_map(|item| item["attachments"].as_array().into_iter().flatten())
        .filter_map(|attached| attached["path"].as_str());
    let data = store::data_dir();
    if let Some((before, here)) = paths.find_map(|path| store::moved_from(path, &data)) {
        nuzky_session::write_json_atomic(chat, &serde_json::from_str::<Value>(&text.replace(&before, &here))?)?;
    }
    Ok(())
}

fn save(args: &Args) -> Result<Value> {
    let (chat, title, items) = (args.text("chat")?, args.text("title")?, args.0["items"].clone());
    panel::validate_chat_id(&chat).map_err(Error::msg)?;
    jobs::spawn("library", move |_, _| {
        PANEL.save_chat(&chat, title, items).map_err(Error::msg)?;
        Ok(Value::Null)
    })
}

/// Reads a picture or video for a message, and makes the picture the AI gets, so sending waits for neither.
fn attach(path: PathBuf, cache: PathBuf) -> Result<Value> {
    nuzky_session::local_media_path(&path.to_string_lossy())?;
    jobs::spawn("attach", move |_, _| {
        let attached = attach_file(&cache, &path).map_err(Error::msg)?;
        if attached.kind == AttachmentKind::Image {
            model_image(&cache, &path)?;
        }
        Ok(json!(attached))
    })
}

/// A message to the working AI: `taken` in this answer, or `next` once it ended.
fn steer(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    keep_speech(args)?;
    let context: PromptContext = args.read("context")?;
    let prompt = panel::message(cache, &args.text("text")?, &context, &open.project()?, &Default::default())
        .map_err(Error::msg)?;
    Ok(json!(PANEL.steer(&open.host, &args.text("turn")?, &prompt).map_err(Error::msg)?))
}

/// Takes back all of a card, the runs for one message, while nothing came after it.
fn undo(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    open.host.session.undo_answer(&args.text("runId")?)?;
    open.snapshot()
}

fn use_look(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let version = u64::try_from(args.int("version")?).context("version is not a version")?;
    crate::ai::use_look(&open.host, &args.text("chat")?, version, args.maybe_text("session"))?;
    open.snapshot()
}

/// Shows a version an agent made in the preview in place of the project, or without one the project again; answers how
/// long it is.
fn show_look(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let project = match args.0["version"].as_u64() {
        Some(version) => open.host.session.kept(&Target::Index(version))?,
        None => open.project()?,
    };
    let duration = project.duration_us();
    // Its music and effects are not in the project, so their sound may not be prepared yet.
    prepare::start(&open.shared.skipped, &open.engine, &project, cache);
    open.preview(Msg::Project(Arc::new(project)))?;
    Ok(json!(duration))
}

fn look_still(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let version = u64::try_from(args.int("version")?).context("version is not a version")?;
    let host = open.host.clone();
    jobs::spawn("lookStill", move |_, _| Ok(json!(nuzky_core::team::look_still(&host, version, None)?)))
}

/// How the settings recognise speech, as the shell last said with a message or an answer.
static SPEECH: Mutex<Option<Speech>> = Mutex::new(None);

pub fn keep_speech(args: &Args) -> Result<()> {
    if let Some(speech) = args.read::<Option<Speech>>("speech")? {
        *SPEECH.lock().unwrap() = Some(speech);
    }
    Ok(())
}

fn speech() -> Speech {
    let said = SPEECH.lock().unwrap().clone();
    said.unwrap_or_else(|| Speech { model: best_model().into(), language: "auto".into(), timing: Timing::Installed })
}

/// What the phone does otherwise for the AI's tools.
pub fn phone(cache: &Path) -> Phone {
    Phone { exports: exports(cache), encoder: ENCODER.clone(), speech }
}

/// The shell, which shows a question in the AI sheet or over the screen.
struct Shell;

impl Ui for Shell {
    fn show(&self, kind: ModelKind, question: Option<&ModelQuestion>) {
        emit("modelQuestion", &json!({ "kind": kind, "question": question }), &[]);
    }
}

/// Has the AI's tools ask the user for the models they lack, as the app starts.
pub fn start() {
    nuzky_mcp::transcript::ask_for_model_with(|cancel, progress| model_question::ask_speech(&Shell, cancel, progress));
    nuzky_mcp::vision_models::ask_for_models_with(|needed, cancel, progress| {
        model_question::ask_vision(&Shell, needed, cancel, progress)
    });
}

/// The user's answer to a question: Download runs as a job, whose id this answers, and the AI goes on once it ended.
fn answer(args: &Args) -> Result<Value> {
    keep_speech(args)?;
    let model = args.maybe_text("model").map(str::to_owned);
    let answered = model_question::answer(&Shell, &jobs::JOBS, &args.text("id")?, args.flag("download"), model.clone());
    let Some(download) = answered.map_err(Error::msg)? else { return Ok(Value::Null) };
    let (id, kind) = (download.job_id.clone(), download.kind);
    let work = move |_: &_, report: jobs::Report| {
        let got = has_room(&download, model.as_deref())
            .and_then(|()| download.run(&mut |part, phase| report(part, phase.unwrap_or_default())));
        download.finish(got.as_ref().err().map(|error| format!("{error:#}")));
        got.map(|()| Value::Null)
    };
    let cancel = jobs::JOBS.lock().unwrap().get(&id).cloned().context("The download did not start")?;
    // Clips that show the person waited for these models too.
    jobs::run(cancel, id.clone(), id, kind_of(kind), work, prepare::go_on)
        .inspect_err(|error| kind.not_started(&format!("{error:#}")))
}

fn kind_of(kind: ModelKind) -> &'static str {
    match kind {
        ModelKind::Speech => "speech-model",
        ModelKind::Vision => "vision-models",
        ModelKind::Scene => "scene-model",
        ModelKind::Separation => "separation-model",
        ModelKind::Enhance => "enhance-model",
        ModelKind::Voice => "voice-model",
        ModelKind::Object => "object-model",
    }
}

fn has_room(download: &Download, speech: Option<&str>) -> Result<()> {
    if let Some(model) = speech.filter(|_| download.kind == ModelKind::Speech) {
        return nuzky_core::speech::check_setup(model, "auto").map(drop).map_err(Error::msg);
    }
    let dir = nuzky_analysis::models_dir();
    check_room(download.models().iter().map(|model| (model.path(&dir), model.size)))
}

/// Tells the shell what the run that ends now changed, and again with what its cut removed once that is counted, which
/// reads the history and the transcripts. `changed` says whether Undo has something to take back.
pub fn run_ended(host: &Arc<Host>, id: String, label: Option<String>, changes: Vec<RunChange>, changed: bool) {
    let count = nuzky_core::recap::Count::start(&id);
    let stamp = host.session.stamp();
    let run = id.clone();
    let tell = move |changes: &[RunChange], cut: bool| {
        let summary = json!({
            "epoch": stamp.session_epoch, "runId": run, "label": label, "changes": changes, "changed": changed,
            "cut": cut,
        });
        emit("runSummary", &summary, &[]);
    };
    tell(&changes, false);
    let host = host.clone();
    std::thread::spawn(move || {
        let counted = nuzky_core::recap::run_changes(&host, &id, changes);
        if !crate::is_open(&host) {
            return;
        }
        match counted {
            Ok((counted, cut)) => count.tell(|| tell(&counted, cut)),
            Err(error) => log::info!("nothing to count in run {id}: {error:#}"),
        }
    });
}

/// The folder of `exports` in the cache.
pub const EXPORTS: &str = "exports";

/// The folder of what the user and the AI exported, in the cache: the user saves or shares what they want to keep.
fn exports(cache: &Path) -> PathBuf {
    cache.join(EXPORTS)
}

/// How long an exported file waits for the user.
const EXPORT_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Deletes what was exported long ago.
pub fn forget_exports(cache: &Path) {
    let files = std::fs::read_dir(exports(cache)).into_iter().flatten().flatten();
    for file in files {
        let old = file
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok());
        let path = file.path();
        if old.is_some_and(|age| age > EXPORT_KEPT)
            && let Err(error) = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
        {
            log::warn!("an old export stays: {error}");
        }
    }
}

/// Hands the shell the file the AI's export job `id` made: the video, cover or sound with what it says of itself.
pub fn exported(host: &Host, id: &str) {
    let Ok(job) = host.jobs.get(id, false) else { return };
    let Some(path) = job["result"]["path"].as_str().map(Path::new) else { return };
    let made = media::probe(path, String::new())
        .inspect_err(|error| log::warn!("reading what the AI exported: {error:#}"))
        .ok();
    let kind = match made.as_ref().map(|made| made.kind) {
        Some(AssetKind::Image) => "cover",
        Some(AssetKind::Audio) => "sound",
        _ => "video",
    };
    let codec = job["result"]["codec"].as_str().and_then(|codec| codec.split(',').next());
    emit(
        "agentExport",
        &json!({
            "epoch": host.session.stamp().session_epoch, "name": path.file_name().map(|name| name.to_string_lossy()),
            "kind": kind, "codec": codec, "bytes": std::fs::metadata(path).map_or(0, |meta| meta.len()),
            "width": made.as_ref().map(|made| made.width), "height": made.as_ref().map(|made| made.height),
            "fps": made.as_ref().map(|made| made.fps.round()), "durationUs": made.as_ref().map(|made| made.duration_us),
        }),
        &[],
    );
}

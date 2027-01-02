use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[cfg(not(any(target_os = "ios", target_os = "android")))]
use crate::plugins;
use anyhow::{Context, Result, anyhow, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use nuzky_analysis::{SceneParams, SilenceParams};
use nuzky_engine::{
    Pending, Project, Renderer, check,
    edit::{EditCmd, TimeRange, new_id},
    export::{
        AudioFormat, BITRATES, Delivery, ExportOptions, ExportPhase, Exported, Quality, check_extension, check_options,
        export_again,
    },
    graphics,
    layout::{self, Layout},
    media::{probe, unplayable_sound},
    model::{
        AssetKind, Canvas, Clip, ClipContent, CutKind, ReelStatus, Stem, Thumbnail, ThumbnailFormat, TrackKind,
        Transform,
    },
    thumbnail::ImageKind,
};
use nuzky_session::{
    Expect, Mode, ProjectSession, SessionState, Target,
    host::Host,
    jobs::{GLANCE, MATTE, Progress, check_cancel, wait_turn},
};
use rmcp::model::{CallToolResult, ContentBlock};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    activity, chapters, compact, cuts, dub, findings, foresight, inputs, media, mix, notes, online_speech, pacing,
    params::*, phone, read_aloud, reels, team_style::Whose, team_things, transcript, translate, video_map,
    vision_models, waveform,
};

pub(crate) mod alone;
pub(crate) mod frames;
pub(crate) mod panel;

const PREVIEW_CHARS: usize = 400;
/// How long rough_cut may take with the wait for its export when nobody said how long a tool may: MCP clients commonly
/// give it 60 s.
const WHOLE_CALL: std::time::Duration = std::time::Duration::from_secs(50);
/// Things named that an edit put over others.
const MAX_LIES_OVER: usize = 8;

/// The clips `edits` put somewhere in the picture or in time, and whether they add any. What a cut, a trim or a change of
/// the look moves along is where someone wanted it.
fn places(edits: &[EditCmd]) -> (Vec<String>, bool) {
    let adds = |edit: &EditCmd| {
        matches!(
            edit,
            EditCmd::AddPictureInPicture { .. }
                | EditCmd::AddOverlay { .. }
                | EditCmd::AddSticker { .. }
                | EditCmd::AddText { .. }
                | EditCmd::AddGraphic { .. }
                | EditCmd::DuplicateClip { .. }
                | EditCmd::PasteClips { .. }
        )
    };
    let placed = edits.iter().flat_map(|edit| match edit {
        EditCmd::UpdateGraphic { clip_id, .. }
        | EditCmd::MoveClip { clip_id, .. }
        | EditCmd::SetKeyframes { clip_id, .. }
        | EditCmd::UpdateClip { clip_id, transform: Some(_), .. } => vec![clip_id.clone()],
        EditCmd::MoveClips { clip_ids, .. } => clip_ids.clone(),
        _ => Vec::new(),
    });
    (placed.collect(), edits.iter().any(adds))
}
/// Claude Code keeps a text result over 50,000 characters in a file, which an agent with only Nuzky's tools cannot
/// read, so the unfiltered state and a page of the transcript stay under it.
const MAX_STATE_CHARS: usize = 45_000;
/// The tracks of the unfiltered state keep to this, about 180 plain cuts: an agent reads it early and pays for it with
/// every later request, while of a longer video it needs one part at a time.
const MAX_TRACKS_CHARS: usize = 8_000;
const MAX_TRANSCRIPT_CHARS: usize = 45_000;
const MAX_CUTS_CHARS: usize = 45_000;
/// An error of a batch that `added` edits were put before, telling the edit by its place in what the agent sent.
fn as_sent(why: String, added: usize) -> String {
    let place = why.split_once("edits[").and_then(|(before, rest)| Some((before, rest.split_once(']')?)));
    match place.and_then(|(before, (k, rest))| Some((before, k.parse::<usize>().ok()?.checked_sub(added)?, rest))) {
        Some((before, k, rest)) => format!("{before}edits[{k}]{rest}"),
        None => why,
    }
}

/// How long a tool that answers with a picture waits for a person's outline.
const MATTES_WITHIN: std::time::Duration = std::time::Duration::from_secs(45);
/// inspect_frames of a graphic shows this many frames across it unless times_us gives them.
const GRAPHIC_FRAMES: usize = 12;
/// Width of the frames the contrast of a graphic's texts is measured on.
const CONTRAST_WIDTH: u32 = 960;
/// How long activity waits for its job before handing it over to the client.
const ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

struct PreparedImport {
    paths: Vec<String>,
    assets: Vec<nuzky_engine::model::Asset>,
    expect: Expect,
}

struct PreparedTranscriptEdit {
    arguments: Value,
    edits: Vec<EditCmd>,
    expect: Expect,
    response: Value,
}

#[derive(Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    #[serde(rename = "read")]
    ReadOnly,
    Write,
}

pub struct Client {
    pub id: String,
    pub access: Access,
}

/// A person's outline a picture waits for: the job that finds it and how much of it is done, in percent; none while the
/// app asks the user for the models.
#[derive(Debug)]
pub(crate) struct Outline {
    pub job: String,
    pub done: Option<u32>,
}

impl std::error::Error for Outline {}

impl std::fmt::Display for Outline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let how_far = match self.done {
            Some(done) => format!("{done} % done"),
            None => "the app is asking the user to download the models it needs".into(),
        };
        write!(
            f,
            "MATTE_NOT_READY: finding the person behind whom the clips' backgrounds go, following the objects cut out of clips and measuring the eyes of clips \
             with eye contact and the camera's motion of stabilized ones, as job {}; {how_far}; wait with job action wait until done, then try again",
            self.job
        )
    }
}

impl Outline {
    /// Reads it back from the answer to a refused call.
    pub(crate) fn read(answer: &str) -> Option<Self> {
        let (_, after) = answer.split_once("MATTE_NOT_READY")?;
        let (job, rest) = after.split_once("as job ")?.1.split_once("; ")?;
        Some(Self { job: job.to_owned(), done: rest.split_once(" % done;").and_then(|(done, _)| done.parse().ok()) })
    }
}

pub struct Backend {
    pub host: Arc<Host>,
    client: Client,
    runs: Mutex<HashSet<String>>,
    closed: AtomicBool,
    project_dir: PathBuf,
    project_path: PathBuf,
    export_queue: Arc<Mutex<()>>,
    transcript_requests: Mutex<HashMap<(String, String), PreparedTranscriptEdit>>,
    import_requests: Mutex<HashMap<(String, String), PreparedImport>>,
    sound_requests: Mutex<HashMap<(String, String), (String, PreparedSound)>>,
    video_requests: Mutex<HashMap<(String, String), PreparedVideo>>,
    sticker_requests: Mutex<HashMap<(String, String), PreparedSticker>>,
    /// Why this agent cannot have the speech model: the user said not now, stopped the download or it failed.
    model_refused: Arc<Mutex<Option<String>>>,
    vision_refused: vision_models::Refused,
    /// The edits of the last batch that was refused, so its `fix` need not send them again.
    rejected: Mutex<Option<Value>>,
    /// The run whose wide footage could not be made to fill a tall frame, so its next batches do not wait for it again.
    unfilled: Mutex<Option<String>>,
    /// The jobs that find the person only in the frames a picture shows, by the revision and the times they are for.
    glances: Mutex<HashMap<(u64, Vec<i64>), String>>,
    /// The scene model is asked for apart from the face and person models, so declining one keeps the other.
    scene_refused: vision_models::Refused,
    /// As `vision_refused`, for the model that splits sound.
    separation_refused: vision_models::Refused,
    /// Why the enhancing model cannot be had.
    enhance_refused: vision_models::Refused,
    /// Why the object model cannot be had.
    object_refused: vision_models::Refused,
    /// As `vision_refused`, for the voices that read text aloud.
    voice_refused: vision_models::Refused,
    /// How long a job this client's tool starts, or the sound it prepares, is waited for before the tool answers: the
    /// panel's own agents, which have a Stop of their own; an MCP client gets the job at once, to cancel it if it wants,
    /// but the sound a tool needs is waited for up to 10 s for it too.
    answer_within: Option<std::time::Duration>,
    /// How long `job` waits for the panel's own agents whose tools may take that long.
    wait_within: Option<std::time::Duration>,
    /// How wide the frames that come with a finished export are; inspect_frames' own width without it.
    frame_width: Option<u32>,
    kept: Mutex<panel::Kept>,
    alone: Mutex<alone::Alone>,
    /// The fingerprint of the style this client read last, in its instructions or with get_style.
    style_read: Mutex<String>,
    phone: Option<phone::Phone>,
}

/// The asset the sound became and the edits that add it.
type PreparedSound = (String, Vec<EditCmd>, Expect);
type PreparedVideo = (Value, String, Vec<EditCmd>, Expect);
type PreparedSticker = (Value, crate::stickers::Prepared, Expect);

impl Backend {
    pub fn open(project: &Path, allow_write: bool, cache: PathBuf) -> Result<Self> {
        let session = ProjectSession::open(project, if allow_write { Mode::Write } else { Mode::ReadOnly }, None)
            .map_err(|error| match error.to_string() {
                newer if newer.starts_with("NEWER_PROJECT:") => anyhow::anyhow!(
                    "{newer} Without --allow-write it opens to read; in the Nuzky app the user can look at it or edit a copy."
                ),
                _ => error,
            })?;
        Self::shared(
            Arc::new(Host::new(session, cache)?),
            project,
            Client { id: new_id(), access: if allow_write { Access::Write } else { Access::ReadOnly } },
        )
    }

    pub fn shared(host: Arc<Host>, project: &Path, client: Client) -> Result<Self> {
        let project_path = dunce::canonicalize(project).context("PROJECT_MISSING: resolving project")?;
        let project_dir = project_path.parent().context("INVALID_PROJECT: no directory")?.to_path_buf();
        std::fs::create_dir_all(&host.cache_dir).context("CACHE_UNAVAILABLE: creating media cache")?;
        let style = Whose::of(&host.session.state()?.project).fingerprint();
        Ok(Self {
            style_read: Mutex::new(style),
            host,
            client,
            runs: Mutex::default(),
            closed: AtomicBool::new(false),
            project_dir,
            project_path,
            export_queue: Arc::default(),
            transcript_requests: Mutex::default(),
            import_requests: Mutex::default(),
            sound_requests: Mutex::default(),
            video_requests: Mutex::default(),
            sticker_requests: Mutex::default(),
            model_refused: Arc::default(),
            vision_refused: Arc::default(),
            rejected: Mutex::default(),
            unfilled: Mutex::default(),
            glances: Mutex::default(),
            scene_refused: Arc::default(),
            separation_refused: Arc::default(),
            enhance_refused: Arc::default(),
            object_refused: Arc::default(),
            voice_refused: Arc::default(),
            answer_within: None,
            wait_within: None,
            frame_width: None,
            kept: Mutex::default(),
            alone: Mutex::default(),
            phone: None,
        })
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.host.jobs.cancel_owner(&self.client.id);
    }

    pub fn disconnect(&self) -> Result<()> {
        self.close();
        let runs = self.runs.lock().unwrap();
        if let Some(run) = self.host.session.state()?.open_run
            && runs.contains(&run.run_id)
        {
            self.keep_at_the_end(&run.run_id)?;
        }
        Ok(())
    }

    /// Waits up to 20 s for a job one of this client's tools starts, so it answers with the job done when it finished by
    /// then: for the panel's own agents, which spend a request of the whole conversation on every wait.
    pub fn answering_jobs(mut self) -> Self {
        self.answer_within = Some(std::time::Duration::from_secs(20));
        self
    }

    /// For the agent in the phone's app.
    pub fn on_a_phone(mut self, phone: phone::Phone) -> Self {
        self.export_queue = phone.encoder.clone();
        self.phone = Some(phone);
        self
    }

    pub fn call(&self, name: &str, arguments: Value) -> Result<CallToolResult> {
        let started = std::time::Instant::now();
        let result = match self.call_alone(name, &arguments)? {
            Some(result) => result,
            None => self.call_inner(name, arguments)?,
        };
        let mut result = self.answered(name, result, started);
        if let Some(mut answer) = result.structured_content.take() {
            let pages = self.exported_frames(name, &answer);
            compact::spare(&mut answer);
            result = frames::beside(answer, pages, "");
        }
        Ok(crate::limits::tool_result(result))
    }

    /// A job a tool starts is waited for here up to `answer_within`, so a job that finishes by then comes back done with
    /// its result, as `job` gives it, and the agent spends no request of its own on waiting; a longer one comes back as it
    /// runs then. An export, which comes last and leaves nothing to do meanwhile, is waited for as long as `job` waits,
    /// counted from the start of the `call`, and as there a message of the user ends the wait. Not recognition, which
    /// takes minutes and shows its progress, nor a plugin, which waits 10 s itself.
    fn answered(&self, name: &str, result: CallToolResult, call: std::time::Instant) -> CallToolResult {
        let Some(within) = self.answer_within else { return result };
        let Some(mut answer) = result.structured_content.clone() else { return result };
        let started = if name == "rough_cut" { &mut answer["export"] } else { &mut answer };
        let Some(id) = started["job_id"]
            .as_str()
            .filter(|_| started["status"] == "running" && !matches!(name, "job" | "transcribe" | "run_plugin"))
        else {
            return result;
        };
        let (client, jobs) = (&self.client.id, &self.host.jobs);
        let waited = match name {
            "export_video" | "rough_cut" => {
                let usual = if name == "rough_cut" { WHOLE_CALL } else { within };
                let within = self.wait_within.unwrap_or(usual).saturating_sub(call.elapsed());
                let waited = jobs.wait_or_message(client, id, within, &self.closed);
                self.stay_open();
                waited
            }
            _ => jobs.wait_for(client, id, within, &self.closed),
        };
        let Ok(mut job) = waited else { return result };
        if let (Some(job), Some(started)) = (job.as_object_mut(), started.as_object()) {
            for (key, value) in started {
                job.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
        compact::numbers(&mut job);
        *started = job;
        CallToolResult::structured(answer)
    }

    /// A run stays open for five minutes without calls, counted from the end of a long wait.
    fn stay_open(&self) {
        let runs = self.runs.lock().unwrap().clone();
        if let Err(error) = self.host.session.touch_run(None, |run| runs.contains(run)) {
            log::warn!("Keeping the run open after a wait: {error:#}");
        }
    }

    /// The call as a client gets it: a failure, or a panic, is the tool's error result.
    pub fn answer(&self, name: &str, arguments: Value) -> CallToolResult {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.call(name, arguments)))
            .unwrap_or_else(|_| Err(anyhow!("TOOL_FAILED: worker panicked")))
            .unwrap_or_else(|e| tool_error(self, format!("{e:#}")))
    }

    fn call_inner(&self, name: &str, mut arguments: Value) -> Result<CallToolResult> {
        if name == "get_guide" {
            return guide_text(arguments, &Whose::of(&self.host.session.state()?.project));
        }
        let _turn = match self.host.jobs.turns() {
            Some(turns) => {
                ensure!(
                    !crate::rules::NOT_ON_A_COPY.contains(&name),
                    "NOT_ON_A_COPY: you work on your own copy of the project, so {name} is not for you; Nuzky puts your work together with the others' and the user exports it"
                );
                match crate::rules::HEAVY.contains(&name) {
                    true => Some(
                        turns
                            .hold(|| self.closed.load(Ordering::Acquire))
                            .context("CLIENT_CLOSED: client disconnected")?,
                    ),
                    false => None,
                }
            }
            None => None,
        };
        let rules = crate::rules::find(name);
        let read = rules.is_some_and(|rules| rules.reads(&arguments));
        let mut runs = (!read).then(|| self.runs.lock().unwrap());
        ensure!(!self.closed.load(Ordering::Acquire), "CLIENT_CLOSED: client disconnected");
        // Reads never hold this client's run lock while the session is locked.
        let owned = match &runs {
            Some(runs) => self.host.session.touch_run(Some(name), |run| runs.contains(run)),
            None => {
                let runs = self.runs.lock().unwrap().clone();
                self.host.session.touch_run(Some(name), |run| runs.contains(run))
            }
        };
        owned?;
        let mut state = self.host.session.state()?;
        if let Some(mut answer) = self.leave_run(name, &arguments, &mut state)? {
            answer["revision"] = json!(state.stamp.revision);
            return Ok(CallToolResult::structured(answer));
        }
        let run_before = state.open_run.as_ref().map(|run| run.run_id.clone());
        if let Some(runs) = &mut runs {
            self.enter_run(name, &mut arguments, &mut state, runs)?;
        }
        let opens_a_run = matches!(name, "begin_run" | "rough_cut")
            || !read && state.open_run.as_ref().is_some_and(|run| Some(&run.run_id) != run_before.as_ref());
        // Reads hold no run lock, so they look up whose run it is for the moment of this check.
        let mine = |run: &str| match &runs {
            Some(runs) => runs.contains(run),
            None => self.runs.lock().unwrap().contains(run),
        };
        if rules.is_some_and(|rules| rules.run_job) && state.open_run.as_ref().is_some_and(|run| !mine(&run.run_id)) {
            state.open_run = None;
        }
        ensure!(read || self.client.access == Access::Write, "READ_ONLY: this client cannot mutate");
        if let Some(run) = arguments.get("run_id").and_then(Value::as_str) {
            // A batch that comes after its run ended is kept too, so a new run takes it without its edits sent again.
            let late = name == "apply_edits" && arguments.get("edits").is_some_and(|edits| !edits.is_null());
            if late {
                *self.rejected.lock().unwrap() = arguments.get("edits").cloned();
            }
            let open = if !mine(run) {
                Err(anyhow!("INVALID_RUN: run belongs to another client"))
            } else if name != "undo_run" {
                self.host.session.check_run(run)
            } else {
                Ok(())
            };
            open.map_err(|error| {
                if late {
                    anyhow!(
                        "{error:#}. The batch is kept: begin_run, then apply_edits with the new run_id and fix {{}}"
                    )
                } else {
                    error
                }
            })?;
        }
        state.read_only |= self.client.access == Access::ReadOnly;
        let open = state.project.open_timeline().0.to_owned();
        look_at_timeline(name, &mut arguments, &mut state)?;
        let of_export = arguments.get("export_job_id").is_some_and(|job| !job.is_null());
        let pictures = match name {
            "inspect_frames" => Some(self.inspect(parse(arguments.clone())?, &state)?),
            "inspect_thumbnail" => Some(self.inspect_thumbnail(parse(arguments.clone())?, &state)?),
            "inspect_image" => Some(self.inspect_image(parse(arguments.clone())?, &state)?),
            "get_waveform" => Some(self.waveform(parse(arguments.clone())?, &state)?),
            "frame_sheet" => Some(self.frame_sheet(parse(arguments.clone())?, &state)?),
            _ => None,
        };
        if let Some(mut pictures) = pictures {
            // An exported file names the timeline it was made of itself.
            if !of_export
                && let Some(timeline) = timeline_meant(&state.project)
                && let Some(ContentBlock::Text(words)) = pictures.content.first_mut()
            {
                let mut info: Value = serde_json::from_str(&words.text)?;
                info["timeline"] = timeline;
                words.text = info.to_string();
            }
            return Ok(pictures);
        }
        let mut value = self.dispatch(name, arguments, &state)?;
        // rough_cut makes a run of its own, which its agent may take back.
        if let Some(field) = [("begin_run", "run_id"), ("rough_cut", "undo_run_id")].into_iter().find(|f| f.0 == name)
            && let Some(id) = value[field.1].as_str()
            && let Some(runs) = &mut runs
        {
            runs.insert(id.to_owned());
        }
        let object = value.as_object_mut().context("Tool produced a non-object result")?;
        object.entry("revision").or_insert(json!(state.stamp.revision));
        if opens_a_run && let Some(changed) = self.style_changed(&state.project) {
            object.insert("style_changed".into(), json!(changed));
        }
        // The timeline it looked at or wrote to a file, or the one open now after anything else, once there is more than
        // one to mean.
        let after = if read || EXPORTS.contains(&name) { None } else { Some(self.host.session.state()?) };
        let project = after.as_ref().map_or(&state.project, |after| &after.project);
        let started =
            object.get("job_id").and_then(Value::as_str).filter(|_| object.get("status") == Some(&json!("running")));
        let timeline = match started {
            // The job itself says which it was started on.
            _ if name == "job" => None,
            Some(id) => {
                let timeline = timeline_meant(&state.project);
                self.host.jobs.started_on(id, timeline.clone());
                timeline
            }
            None => timeline_meant(project),
        };
        if let Some(timeline) = timeline {
            object.insert("timeline".into(), timeline);
        }
        for listed in object.get_mut("timelines").and_then(Value::as_array_mut).into_iter().flatten() {
            listed["open"] = json!(listed["id"] == open.as_str());
        }
        if matches!(name, "undo_run" | "undo_to")
            && let Some(shown) = after.as_ref().and_then(|after| after.shown.as_ref())
            && *shown != Default::default()
        {
            object.insert(
                "timelines_changed".into(),
                json!({"opened": shown.opened, "also": shown.also, "removed": shown.gone}),
            );
        }
        compact::numbers(&mut value);
        Ok(CallToolResult::structured(value))
    }

    /// The arguments of apply_edits with `fix` put into the batch that was refused.
    fn fixed(&self, mut arguments: Value) -> Result<Value> {
        let Some(fix) = arguments.as_object_mut().and_then(|a| a.remove("fix")).filter(|fix| !fix.is_null()) else {
            return Ok(arguments);
        };
        let fix = match fix {
            Value::String(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
            fix => fix,
        };
        let Value::Object(fix) = fix else { anyhow::bail!("INVALID_ARGUMENTS: fix maps paths to values") };
        let edits = self.rejected.lock().unwrap().clone();
        let mut batch = json!({"edits": edits.context("INVALID_ARGUMENTS: no refused batch to fix; send edits")?});
        for (path, value) in fix {
            graphics::scene::set(&mut batch, &path, value)
                .map_err(|why| anyhow!("INVALID_ARGUMENTS: fix \"{path}\": {why}"))?;
        }
        arguments["edits"] = batch["edits"].take();
        Ok(arguments)
    }

    /// All the runs the AI panel's agent makes for one message are one undo step; another client's run is one by itself.
    fn begin_run(&self, label: String, agent: Option<String>) -> Result<nuzky_session::RunResult> {
        if agent.as_deref() == Some("claude-code") {
            self.before_a_change();
        }
        if self.host.jobs.in_conversation(&self.client.id) {
            self.host.session.begin_panel_run(label, agent, &self.client.id)
        } else {
            self.host.session.begin_run_as(label, agent)
        }
    }

    /// The creator's own style after the agent changed it, which it then knows.
    fn knows_own_style(&self, store: &crate::style::Store, view: &crate::style::StyleView) -> Result<Value> {
        let mut style = crate::style::for_agent(view, store.for_agent(), false)?;
        let fingerprint = Whose::Personal.fingerprint();
        style["fingerprint"] = json!(fingerprint);
        *self.style_read.lock().unwrap() = fingerprint;
        Ok(style)
    }

    /// What an agent that starts to edit is told when the style is not the one it read, as after another person of the
    /// team changed a rule or the user moved the video to a team.
    fn style_changed(&self, project: &Project) -> Option<&'static str> {
        let now = Whose::of(project).fingerprint();
        (*self.style_read.lock().unwrap() != now).then_some(
            "The style in force changed since you read it: call get_style now, before you cut, caption or zoom.",
        )
    }

    /// Whose style the client may change: the one it read last. What was agreed for a team never becomes the creator's own,
    /// as once they sign out, nor the other way.
    fn whose_style(&self, project: &Project) -> Result<Whose> {
        let whose = Whose::of(project);
        ensure!(
            whose.owns(&self.style_read.lock().unwrap()),
            "STYLE_CHANGED: this video goes by another style than the one you read. Call get_style and agree on the change with the user again."
        );
        Ok(whose)
    }

    /// `fingerprint` is of the style this client's instructions were made of, which may be of another project than this.
    pub(crate) fn instructed(self, fingerprint: Option<String>) -> Self {
        if let Some(fingerprint) = fingerprint {
            *self.style_read.lock().unwrap() = fingerprint;
        }
        self
    }

    fn dispatch(&self, name: &str, arguments: Value, state: &SessionState) -> Result<Value> {
        match name {
            "get_state" => {
                let args: State = parse(arguments)?;
                let unfiltered = args.range.is_none() && args.clip_ids.is_none();
                let named = args.clip_ids.is_some();
                let mut value = state_value(state, args)?;
                // Files whose sound is prepared and was recorded on one side say which, so a clip of one can play it in
                // both ears with mono.
                if let Some(assets) = value["assets"].as_array_mut() {
                    for (json, asset) in assets.iter_mut().zip(&state.project.assets) {
                        if let Some(side) = nuzky_engine::audio::sound_only_in(&self.host.cache_dir, asset) {
                            json["soundOnlyIn"] = json!(side);
                        }
                        if let Some((video, true)) = nuzky_engine::speech::youtube_song(asset) {
                            json["missingSong"] = json!(format!("youtube:{video}"));
                        }
                    }
                }
                if !unfiltered {
                    compact::keep_what_clips_need(&mut value);
                }
                compact::share_folder(&mut value);
                if !named {
                    let tracks = value["tracks"].as_array_mut().into_iter().flatten();
                    for clip in tracks.flat_map(|track| track["clips"].as_array_mut().into_iter().flatten()) {
                        outline_3d(clip);
                        name_scene(clip);
                    }
                    compact::rows(&mut value);
                    compact::numbers(&mut value);
                    let clips = if unfiltered { MAX_TRACKS_CHARS } else { MAX_STATE_CHARS };
                    compact::omit_clips_over(&mut value, clips, MAX_STATE_CHARS);
                }
                if unfiltered {
                    let project = self.media_project(&state.project);
                    value["untranscribed"] = json!(transcript::to_transcribe(&project, &self.host.transcripts));
                    let exporting = self.host.jobs.running_of(&self.client.id, "export");
                    if !exporting.is_empty() {
                        value["exporting"] = json!(exporting);
                    }
                    video_map::start(&self.host, &self.client.id, &project, state);
                }
                notes::state(&mut value);
                Ok(value)
            }
            "begin_run" => {
                let a: Begin = parse(arguments)?;
                Ok(serde_json::to_value(self.begin_run(a.label, a.agent)?)?)
            }
            "resolve_recovery" => {
                let a: Recovery = parse(arguments)?;
                let action = match a.action {
                    RecoveryAction::Keep => nuzky_session::RecoveryAction::Keep,
                    RecoveryAction::Restore => nuzky_session::RecoveryAction::Restore,
                };
                Ok(serde_json::to_value(self.host.session.resolve_recovery(action)?)?)
            }
            "apply_edits" => {
                let mut sent = self.fixed(arguments)?;
                // Kept until the batch is applied, whatever refuses it.
                *self.rejected.lock().unwrap() = Some(sent["edits"].clone());
                let short = sent["edits"].to_string().contains("scene_omitted");
                if let Some(edits) = sent.get_mut("edits") {
                    crate::caption_styles::write_out(edits, &state.project)?;
                }
                let mut a: Apply = parse(sent)?;
                ensure!(
                    !short || !has_key(&serde_json::to_value(&a.edits)?, "scene_omitted"),
                    "INVALID_ARGUMENTS: a graphic's scene here is the short form get_state gives, not the scene. Read the \
                     clip with get_state(clip_ids) and send that, or change parts of it with updateGraphic.set"
                );
                ensure!(a.fix.is_none(), "INVALID_ARGUMENTS: fix maps paths to values");
                check_new_assets(&a.edits)?;
                ensure!(
                    self.host.jobs.turns().is_none() || !a.edits.iter().any(on_timelines),
                    "NOT_ON_A_COPY: you work on your own copy of one timeline, so the project's timelines are not for you to change"
                );
                let sent = serde_json::to_value(&a.edits)?;
                let batch = a.edits.clone();
                let mut fill = Vec::new();
                if !self.host.session.applied(&a.run_id, &a.request_id) {
                    self.find_screens(&mut a.edits)?;
                    fill = self.fill_tall_frame(&a.run_id, &a.edits).unwrap_or_else(|error| {
                        log::warn!("The wide footage under the colour fields keeps its bars: {error:#}");
                        Vec::new()
                    });
                    self.find_heads(&a.run_id, &fill, &mut a.edits)?;
                }
                let warnings = crate::fonts::warnings(a.edits.iter().flat_map(crate::fonts::edit_families));
                let expect = Expect {
                    revision: a.expected_revision,
                    speech_layout_key: a.expected_speech_layout_key,
                    timeline: None,
                };
                let (mut placed, adds) = places(&a.edits);
                let asked = a.edits.clone();
                let filled = fill.len();
                let edits = fill.into_iter().chain(a.edits).collect();
                let session = &self.host.session;
                let tell = |before: &Project, after: &Project, outcome: &nuzky_engine::edit::EditOutcome| {
                    crate::told::told(before, after, outcome, &batch, filled)
                };
                let applied = session.apply_prepared(&a.run_id, &a.request_id, sent, edits, expect, Some(&tell));
                let applied = applied.map_err(|error| {
                    let why = as_sent(format!("{error:#}"), filled);
                    if why.contains("GRAPHIC_BROKEN") {
                        let others = self.broken_graphics(&asked, &why);
                        anyhow!(
                            "{why}{others}. Nothing was applied and the batch is kept: call apply_edits with the same run_id and \
                             request_id, no edits and fix {{\"edits[…].scene.three.…\": the right value}}, each path as \
                             above after edits[…].scene"
                        )
                    } else {
                        error
                    }
                })?;
                if adds {
                    placed.extend(applied.outcome.select.iter().cloned());
                }
                let lies_over = self.lies_over(&placed);
                let mut result = serde_json::to_value(applied.stamp)?;
                if let (Some(result), Value::Object(told)) = (result.as_object_mut(), applied.told) {
                    result.extend(told);
                }
                for (field, given) in
                    [("skipped", json!(applied.outcome.skipped)), ("graphics", json!(applied.graphics))]
                {
                    if !compact::says_nothing(&given) {
                        result[field] = given;
                    }
                }
                if filled > 0 {
                    result["filled"] =
                        json!("the wide footage left bars, so it now fills the frame and follows the face");
                }
                if !lies_over.is_empty() {
                    result["lies_over"] = json!(lies_over);
                }
                self.rejected.lock().unwrap().take();
                // A speaker standing in a 3D scene is found now, not when a frame of it is asked for.
                if result["graphics"].as_array().is_some_and(|graphics| !graphics.is_empty())
                    && let Ok(now) = self.host.session.state()
                    && self.require_mattes(&self.media_project(&now.project), &now).is_err()
                    && self.host.jobs.running_id(MATTE).is_some()
                {
                    result["preparing"] =
                        json!("the speaker's outline; inspect_frames waits for it, so do not wait first");
                }
                Ok(with_warnings(result, warnings))
            }
            "end_run" => {
                if self.nothing_to_end(&arguments) {
                    return Ok(json!({"ended": false, "why": "no run is open; what you changed is kept"}));
                }
                let a: End = parse(arguments)?;
                let ended = match a.action {
                    EndAction::Keep => self.keep_run(&a.run_id)?,
                    EndAction::Discard => self.host.session.end_run(&a.run_id, nuzky_session::EndAction::Discard)?,
                };
                let mut result = serde_json::to_value(ended)?;
                let mut through = Vec::new();
                if matches!(a.action, EndAction::Keep) {
                    through = self.cuts_through_words();
                    self.heard_of(&through);
                }
                if !through.is_empty() {
                    result["cuts_through_words"] = json!(through);
                }
                Ok(result)
            }
            "undo_run" => {
                let a: Undo = parse(arguments)?;
                Ok(serde_json::to_value(self.host.session.undo_run(&a.run_id)?)?)
            }
            "list_history" => {
                let a: ListHistory = parse(arguments)?;
                let limit = a.limit.unwrap_or(20);
                ensure!((1..=nuzky_session::MAX_VERSIONS).contains(&limit), "INVALID_ARGUMENTS: limit is 1 to 200");
                Ok(serde_json::to_value(self.host.session.list_history(limit)?)?)
            }
            "undo_to" => {
                let a: UndoTo = parse(arguments)?;
                let target = match (a.index, a.hash) {
                    (Some(index), None) => Target::Index(index),
                    (None, Some(hash)) => Target::Hash(hash),
                    _ => anyhow::bail!("INVALID_ARGUMENTS: give index or hash"),
                };
                Ok(serde_json::to_value(self.host.session.undo_to(target)?)?)
            }
            // The style belongs to the creator or their team, not to the project: no run, and the project is untouched.
            "get_style" => {
                let a: GetStyle = parse(arguments)?;
                let whose = Whose::of(&state.project);
                // Before it is read, so a change that comes between is told of.
                let fingerprint = whose.fingerprint();
                let store = crate::style::Store::personal();
                let own = crate::style::for_agent(&store.view()?, store.for_agent(), a.whole == Some(true))?;
                let mut style = match whose.team() {
                    Some(team) => crate::team_style::for_agent(team, own)?,
                    None => own,
                };
                style["fingerprint"] = json!(fingerprint);
                *self.style_read.lock().unwrap() = fingerprint;
                Ok(style)
            }
            "change_style" => {
                let a: ChangeStyle = parse(arguments)?;
                if let Whose::Team(team) = self.whose_style(&state.project)? {
                    let proposal = crate::team_style::change_for_agent(&team, &state.project.name, a.action)?;
                    return Ok(crate::team_style::told(&team, &proposal));
                }
                let store = crate::style::Store::personal();
                let view = store.act_for_agent(a.action)?;
                self.knows_own_style(&store, &view)
            }
            "measure_template" => self.measure_template(parse(arguments)?, state),
            "use_template" => self.use_template(parse(arguments)?, state),
            "list_templates" => {
                let _: ListTemplates = parse(arguments)?;
                let templates: Vec<Value> = crate::templates::list()
                    .iter()
                    .map(|t| {
                        json!({"id": t.id, "name": t.name, "made_by_nuzky": t.built_in, "duration_us": t.duration_us,
                            "canvas": [t.width, t.height], "music": t.music, "missing": t.missing, "error": t.error,
                            "shots": t.shots.iter().map(|s| json!({"name": s.name, "duration_us": s.duration_us})).collect::<Vec<_>>()})
                    })
                    .collect();
                let mut listed = json!({"templates": templates});
                let whose = Whose::of(&state.project);
                if let Some(team) = whose.team() {
                    listed["team"] = json!(team.name);
                    listed["team_templates"] = json!(team_things::templates(&whose));
                }
                Ok(listed)
            }
            "save_template" => {
                let a: SaveTemplate = parse(arguments)?;
                let project = self.media_project(&state.project);
                let plan = crate::templates::plan(&project)?;
                let info = crate::templates::save(&project, &a.name, a.empty.as_deref(), a.replace)?;
                Ok(json!({"template": info, "stays": plan.stays, "left_out": plan.left_out}))
            }
            "set_cut_level" => {
                let a: SetCutLevel = parse(arguments)?;
                Ok(json!({"cut_level": crate::cut_level::set(&state.project, &self.project_path, a.level)?}))
            }
            "text_styles" => crate::caption_styles::text_styles(&parse(arguments)?, &state.project),
            #[cfg(any(target_os = "ios", target_os = "android"))]
            "list_plugins" | "plugin_gallery" | "save_plugin" | "run_plugin" => {
                anyhow::bail!("PLUGINS_UNAVAILABLE: plugins do not run on this device")
            }
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            "list_plugins" => {
                let a: ListPlugins = parse(arguments)?;
                let mut result = json!({"plugins": plugins::list()?, "api": plugins::API});
                if a.guide == Some(true) {
                    result["guide"] = json!(plugins::GUIDE);
                }
                Ok(result)
            }
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            "plugin_gallery" => {
                let a: PluginGallery = parse(arguments)?;
                let (gallery, dir) = (crate::plugin_gallery::fetch()?, plugins::dir()?);
                match a.install {
                    None => Ok(json!({"plugins": crate::plugin_gallery::looks(&gallery, &dir)})),
                    Some(id) => {
                        let added = crate::plugin_gallery::install_looks(&gallery, &id, &dir, || false)?;
                        Ok(json!({"installed": crate::plugin_gallery::brief(&added), "use": added.uses()}))
                    }
                }
            }
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            "save_plugin" => {
                let a: SavePlugin = parse(arguments)?;
                let (script, readme) = (a.script.as_deref(), a.readme.as_deref());
                Ok(json!({"plugin": plugins::save_with_files(&a.manifest, script, readme, &a.files, &a.effects)?}))
            }
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            "run_plugin" => self.run_plugin(parse(arguments)?, state),
            "suggest_options" => {
                let a: SuggestOptions = parse(arguments)?;
                ensure!((2..=6).contains(&a.options.len()), "INVALID_ARGUMENTS: offer 2 to 6 options");
                let short = |text: &Option<String>| text.as_ref().is_none_or(|t| t.chars().count() <= 300);
                ensure!(short(&a.question), "INVALID_ARGUMENTS: keep the question under 300 characters");
                ensure!(
                    a.options.iter().all(|c| short(&c.detail)),
                    "INVALID_ARGUMENTS: keep each detail under 300 characters"
                );
                let mut seen = HashSet::new();
                for choice in &a.options {
                    let label = choice.label.trim();
                    ensure!(
                        !label.is_empty() && label.chars().count() <= 80,
                        "INVALID_ARGUMENTS: each label needs 1 to 80 characters"
                    );
                    ensure!(seen.insert(label.to_lowercase()), "INVALID_ARGUMENTS: labels must differ");
                }
                Ok(
                    json!({"shown": a.options.len(), "next": "End your turn with a short message in the user's language: first say what you changed this turn, if anything, then that the choices are below. The label the user picks arrives as their next message."}),
                )
            }
            "import_media" => self.import(parse(arguments)?, state),
            "relink_media" => self.relink(parse(arguments)?, state),
            "search_sounds" => search_sounds(parse(arguments)?, &Whose::of(&state.project)),
            "list_team_images" => {
                let ListTeamImages {} = parse(arguments)?;
                let whose = Whose::of(&state.project);
                let images = team_things::images(&whose)?;
                Ok(json!({"team": whose.team().map(|team| &team.name), "images": images}))
            }
            "generate_sound" => self.generate_sound(parse(arguments)?, state),
            "add_sound" => self.add_sound(parse(arguments)?, state),
            "mix_sound" => self.mix_sound(parse(arguments)?, state),
            "add_youtube_video" => self.add_youtube_video(parse(arguments)?, state),
            "import_web_image" => self.import_web_image(parse(arguments)?, state),
            "add_sticker" => self.add_sticker(parse(arguments)?, state),
            "activity" => self.activity(parse(arguments)?, state),
            "clip_metadata" => self.clip_metadata(parse(arguments)?, state),
            "quiet_point" => self.quiet_point(parse(arguments)?, state),
            "describe_clip" => self.describe_clip(parse(arguments)?, state),
            "track_object" => self.track_object(parse(arguments)?, state),
            "analyze" => self.analyze(parse(arguments)?, state),
            "segment_subject" => self.segment_subject(parse(arguments)?, state),
            "reframe" => self.reframe(parse(arguments)?, state),
            "follow_object" => self.follow_object(parse(arguments)?, state),
            "split_voice" => self.split_voice(parse(arguments)?, state),
            "enhance_clip" => self.enhance_clip(parse(arguments)?, state),
            "mark_object" => self.mark_object(parse(arguments)?, state),
            "add_speech" => self.add_speech(parse(arguments)?, state),
            "dub_video" => self.dub_video(parse(arguments)?, state),
            "list_speech_models" => {
                let a: ListSpeechModels = parse(arguments)?;
                let mut models = crate::speech_models::list(a.language.as_deref().unwrap_or("auto"))?;
                // The phone keeps the pick in its own settings.
                if let Some(phone) = &self.phone {
                    let picked = (phone.speech)().model;
                    if transcript::models(&picked).is_ok() {
                        models["used_without_model"] = json!(picked);
                    }
                    models["picked_by_user"] = json!(picked);
                }
                Ok(models)
            }
            "transcribe" => self.transcribe(parse(arguments)?, state),
            "get_transcript" => self.get_transcript(parse(arguments)?, state),
            "get_cuts" => self.get_cuts(parse(arguments)?, state),
            "find_broll" => self.find_broll(parse(arguments)?, state),
            "edit_transcript" => self.edit_transcript(parse(arguments)?, state),
            "correct_words" => self.correct_words(parse(arguments)?, state),
            "choose_take" => self.choose_take(parse(arguments)?, state),
            "job" => {
                let a: Job = parse(arguments)?;
                if matches!(a.action, JobAction::Wait) {
                    let (usual, longest) = self.job_wait();
                    let timeout = a.timeout_s.unwrap_or(usual);
                    ensure!(timeout <= longest, "INVALID_ARGUMENTS: timeout_s is at most {longest}");
                    let job = self.host.jobs.wait_or_message(
                        &self.client.id,
                        &a.job_id,
                        std::time::Duration::from_secs(timeout),
                        &self.closed,
                    )?;
                    self.stay_open();
                    Ok(job)
                } else {
                    self.host.jobs.get_for(Some(&self.client.id), &a.job_id, matches!(a.action, JobAction::Cancel))
                }
            }
            "build_captions" => self.captions(parse(arguments)?, state),
            "rough_cut" => self.rough_cut(parse(arguments)?, state),
            "translate_captions" => self.translate_captions(parse(arguments)?, state),
            "apply_zooms" => self.apply_zooms(parse(arguments)?, state),
            "cut_to_beats" => self.cut_to_beats(parse(arguments)?, state),
            "apply_motion" => self.apply_motion(parse(arguments)?, state),
            "zoom_on_clicks" => self.zoom_on_clicks(parse(arguments)?, state),
            "get_chapters" => {
                let GetChapters {} = parse(arguments)?;
                self.get_chapters(state)
            }
            "propose_chapters" => self.propose_chapters(parse(arguments)?, state),
            "propose_reels" => self.propose_reels(parse(arguments)?, state),
            "make_reels" => self.make_reels(parse(arguments)?, state),
            "export_video" => self.export(parse(arguments)?, state),
            "export_thumbnail" => self.export_thumbnail(parse(arguments)?, state),
            "export_timeline" => self.export_timeline(parse(arguments)?, state),
            _ => anyhow::bail!("UNKNOWN_TOOL: {name}"),
        }
    }

    fn inspect(&self, args: Inspect, state: &SessionState) -> Result<CallToolResult> {
        if let Some(job_id) = &args.export_job_id {
            ensure!(args.clip_id.is_none(), "INVALID_ARGUMENTS: give export_job_id or clip_id, not both");
            return self.inspect_export(job_id, &args);
        }
        if let Some(clip_id) = &args.clip_id {
            return self.inspect_graphic(clip_id, &args, state);
        }
        let project = self.media_project(&state.project);
        let mut info = json!({"revision": state.stamp.revision,
            "labels": "seconds.microseconds"});
        let times = match args.sample {
            None => {
                ensure!(
                    args.range_us.is_none()
                        && args.cursor.is_none()
                        && args.max_frames.is_none()
                        && args.min_change.is_none(),
                    "INVALID_ARGUMENTS: range_us, cursor, max_frames and min_change go with sample \"changes\""
                );
                args.times_us.context("INVALID_ARGUMENTS: give times_us, or sample \"changes\"")?
            }
            Some(Sample::Changes) => {
                ensure!(args.times_us.is_none(), "INVALID_ARGUMENTS: give times_us or sample, not both");
                let max = args.max_frames.unwrap_or(media::MAX_FRAMES);
                ensure!((1..=media::MAX_FRAMES).contains(&max), "INVALID_ARGUMENTS: max_frames must be 1..=16");
                let cursor = match args.cursor {
                    Some(cursor) => {
                        ensure!(
                            args.range_us.is_none() && args.min_change.is_none(),
                            "INVALID_ARGUMENTS: the cursor carries range_us and min_change; leave them out"
                        );
                        activity::Cursor::decode(&cursor, &state.stamp.session_epoch, state.stamp.revision)?
                    }
                    None => {
                        let min_change = args.min_change.unwrap_or(activity::DEFAULT_MIN_CHANGE);
                        ensure!(min_change < 64, "INVALID_ARGUMENTS: min_change must be 0..=63");
                        let range = activity::timeline_range(&project, args.range_us)?;
                        activity::Cursor::new(&state.stamp.session_epoch, state.stamp.revision, range, min_change)
                    }
                };
                media::check_media(&project)?;
                let (range, every) = (cursor.range(), cursor.every());
                let found = activity::changes(&project, cursor, max, &|| self.closed.load(Ordering::Acquire))?;
                info["sample"] = json!("changes");
                info["range_us"] = json!([range.0, range.1]);
                info["candidate_every_us"] = json!(every);
                info["skipped"] = json!(found.skipped);
                info["next"] = json!(found.next);
                notes::changes(&mut info);
                if found.times.is_empty() {
                    info["times_us"] = json!([]);
                    return Ok(CallToolResult::success(vec![ContentBlock::text(info.to_string())]));
                }
                found.times
            }
        };
        self.await_mattes(&project, state, &times)?;
        let sheets = media::contact_sheet(&project, &times, args.width, args.safe_area, &self.host.cache_dir)?;
        info["times_us"] = json!(times);
        let on_head = nuzky_engine::render::on_heads(&project, &self.host.cache_dir, &times);
        if !on_head.is_empty() {
            info["on_head"] = json!(on_head);
        }
        let enhancing = media::not_enhanced_yet(&project, &self.host.cache_dir);
        if !enhancing.is_empty() {
            info["not_enhanced_yet"] = json!(enhancing);
        }
        let stabilized = media::stabilized(&project, &self.host.cache_dir);
        if !stabilized.is_empty() {
            info["stabilized"] = json!(stabilized);
        }
        Ok(with_sheets(&info, sheets))
    }

    /// A graphic over its footage, with what stills do not show: its findings, the contrast of each text against what
    /// is behind it while it shows whole, and how each node moves at the frames shown.
    fn inspect_graphic(&self, clip_id: &str, args: &Inspect, state: &SessionState) -> Result<CallToolResult> {
        ensure!(
            args.sample.is_none()
                && args.range_us.is_none()
                && args.cursor.is_none()
                && args.max_frames.is_none()
                && args.min_change.is_none(),
            "INVALID_ARGUMENTS: with clip_id give only times_us, width and safe_area"
        );
        let project = self.media_project(&state.project);
        let clip = project.clip(clip_id).with_context(|| format!("UNKNOWN_CLIP: {clip_id}"))?;
        ensure!(
            matches!(clip.content, ClipContent::Graphic { .. }),
            "INVALID_ARGUMENTS: clip_id names a graphic; look at other clips with times_us"
        );
        let times = match &args.times_us {
            Some(times) => times.clone(),
            None => graphics::check::sheet_times(&project, clip, GRAPHIC_FRAMES),
        };
        let seen = graphics::check::inspect(&project, clip, &times).with_context(|| {
            let why = graphics::issues(&project).into_iter().find(|(id, _)| id == clip_id).map(|(_, why)| why);
            format!("GRAPHIC_BROKEN: {}", why.unwrap_or_else(|| "the graphic draws nothing".into()))
        })?;
        let mut at: Vec<i64> = seen.texts.iter().map(|text| text.time_us).collect();
        at.sort_unstable();
        at.dedup();
        self.await_mattes(&project, state, &[&times[..], &at].concat())?;
        let sheets = media::contact_sheet(&project, &times, args.width, args.safe_area, &self.host.cache_dir)?;
        let mut hidden = project.clone();
        if let Some(ClipContent::Graphic { scene, .. }) = hidden
            .tracks
            .iter_mut()
            .flat_map(|track| &mut track.clips)
            .find(|c| c.id == clip_id)
            .map(|c| &mut c.content)
        {
            *scene = seen.without_texts;
        }
        let behind = media::frames(&hidden, &at, CONTRAST_WIDTH, &self.host.cache_dir)?;
        let k = CONTRAST_WIDTH as f32 / project.canvas.width.max(1) as f32;
        let contrast: Vec<Value> = seen
            .texts
            .iter()
            .map(|text| {
                let frame = at.binary_search(&text.time_us).ok().map(|i| &behind[i]);
                let rect = text.rect.map(|v| v * k);
                let measured = frame.and_then(|rgba| graphics::check::contrast(rgba, CONTRAST_WIDTH, rect, text.color));
                let round = |v: f32| (v as f64 * 10.0).round() / 10.0;
                json!({"node": text.node, "at": text.at, "time_us": text.time_us,
                    "contrast": measured.map(|m| round(m.0)), "lowest": measured.map(|m| round(m.1))})
            })
            .collect();
        let info = json!({"revision": state.stamp.revision,
            "labels": "seconds.microseconds", "times_us": times, "clip_id": clip_id,
            "findings": seen.findings, "contrast": contrast, "motion": seen.motion,
            "on_head": nuzky_engine::render::on_heads(&project, &self.host.cache_dir, &times)});
        Ok(with_sheets(&info, sheets))
    }

    /// Frames of the file an export of this client wrote, decoded from the file: the path comes from the job, never
    /// from the agent.
    fn inspect_export(&self, job_id: &str, args: &Inspect) -> Result<CallToolResult> {
        ensure!(
            args.sample.is_none()
                && args.range_us.is_none()
                && args.cursor.is_none()
                && args.max_frames.is_none()
                && args.min_change.is_none()
                && !args.safe_area,
            "INVALID_ARGUMENTS: with export_job_id give only times_us and width"
        );
        let times = args.times_us.as_ref().context("INVALID_ARGUMENTS: give times_us with export_job_id")?;
        let job = self.host.jobs.get_for(Some(&self.client.id), job_id, false)?;
        ensure!(
            job["owner"] == self.client.id.as_str() && job["kind"] == "export",
            "INVALID_ARGUMENTS: export_job_id must name an export_video job you started"
        );
        ensure!(
            job["status"] == "done",
            "EXPORT_NOT_DONE: the export is {}; wait with job action wait until done",
            job["status"].as_str().unwrap_or("unknown")
        );
        ensure!(job["result"]["audio_only"] != true, "NO_PICTURE: this export is the sound alone; it has no picture");
        let path = job["result"]["path"].as_str().context("The export job names no file")?;
        let sheets = media::file_sheet(Path::new(path), times, args.width, &|| self.closed.load(Ordering::Acquire))?;
        let mut info =
            json!({"export_job_id": job_id, "path": path, "times_us": times, "labels": "seconds.microseconds"});
        if let Some(timeline) = job["result"].get("timeline") {
            info["timeline"] = timeline.clone();
        }
        Ok(with_sheets(&info, sheets))
    }

    fn waveform(&self, args: Waveform, state: &SessionState) -> Result<CallToolResult> {
        let each_cut = args.each_cut.unwrap_or(false);
        let width = args.width.unwrap_or(if each_cut { waveform::CUT_WIDTH } else { waveform::DEFAULT_WIDTH });
        ensure!((400..=2400).contains(&width), "INVALID_ARGUMENTS: width must be 400..=2400");
        ensure!(each_cut || args.range_us.is_some(), "INVALID_ARGUMENTS: give range_us, or each_cut: true");
        let project = self.media_project(&state.project);
        let range = activity::timeline_range(&project, args.range_us)?;
        ensure!(
            each_cut || range.1 - range.0 <= waveform::MAX_RANGE_US,
            "INVALID_RANGE: range_us spans at most 60 s; look at a second or two around a cut, or at each cut with each_cut"
        );
        media::check_media(&project)?;
        let derived = transcript::derive(&project, &self.host.transcripts)?;
        self.prepare_sound(&project, state, "get_waveform")?;
        let draw = |range| waveform::draw(&project, &derived.sources, &self.host.cache_dir, range, width);
        let mut info = json!({"revision": state.stamp.revision,
            "range_us": [range.0, range.1], "untranscribed": derived.untranscribed});
        let mut content = Vec::new();
        if each_cut {
            let all = waveform::cuts(&project, range);
            let mut cuts = Vec::new();
            for &t in all.iter().take(waveform::MAX_CUTS) {
                let around =
                    ((t - waveform::AROUND_CUT_US).max(0), (t + waveform::AROUND_CUT_US).min(project.duration_us()));
                let (png, near) = draw(around)?;
                let split =
                    near.into_iter().find(|cut| cut["t_us"] == t).map_or(json!([]), |cut| cut["split_words"].clone());
                cuts.push(json!({"t_us": t, "range_us": [around.0, around.1], "split_words": split}));
                content.push(ContentBlock::image(BASE64_STANDARD.encode(png), "image/png"));
            }
            info["cuts"] = json!(cuts);
            info["next_from_us"] = json!(all.get(waveform::MAX_CUTS).map(|_| all[waveform::MAX_CUTS - 1] + 1));
        } else {
            let (png, cuts) = draw(range)?;
            info["cuts"] = json!(cuts);
            content.push(ContentBlock::image(BASE64_STANDARD.encode(png), "image/png"));
        }
        content.insert(0, ContentBlock::text(info.to_string()));
        Ok(CallToolResult::success(content))
    }

    fn clip_metadata(&self, args: ClipMetadata, state: &SessionState) -> Result<Value> {
        let project = self.media_project(&state.project);
        let assets: Vec<&nuzky_engine::model::Asset> = match &args.asset_ids {
            Some(ids) => ids
                .iter()
                .map(|id| project.asset(id).with_context(|| format!("UNKNOWN_ASSET: {id}")))
                .collect::<Result<_>>()?,
            None => project.assets.iter().filter(|a| a.credit.is_none()).collect(),
        };
        Ok(inputs::metadata(&assets))
    }

    fn frame_sheet(&self, args: FrameSheet, state: &SessionState) -> Result<CallToolResult> {
        let project = self.media_project(&state.project);
        let part = self.picture_part(&project, args.clip_id.as_deref(), args.asset_id.as_deref(), args.range_us)?;
        let width = args.width.unwrap_or(240);
        ensure!((96..=1280).contains(&width), "INVALID_ARGUMENTS: width must be 96..=1280");
        let times = match (args.times_us, args.count) {
            (Some(_), Some(_)) => anyhow::bail!("INVALID_ARGUMENTS: give times_us or count, not both"),
            (Some(times), None) => {
                ensure!(
                    (1..=media::MAX_FRAMES).contains(&times.len()),
                    "INVALID_ARGUMENTS: times_us holds 1 to 16 times"
                );
                let end = if part.is_image() { 1 } else { part.asset.duration_us };
                ensure!(
                    times.iter().all(|t| (0..end).contains(t)),
                    "INVALID_RANGE: times_us must be inside the file, 0..{end} microseconds"
                );
                times
            }
            (None, count) => {
                let count = count.unwrap_or(12);
                ensure!((1..=media::MAX_FRAMES).contains(&count), "INVALID_ARGUMENTS: count must be 1..=16");
                inputs::spread(part.range, if part.is_image() { 1 } else { count })
            }
        };
        let sheets = inputs::frame_sheet(&part, &times, width)?;
        let mut info = part.describe();
        info["times_us"] = json!(times);
        info["timeline_us"] = json!(times.iter().map(|t| part.timeline(*t)).collect::<Vec<_>>());
        info["labels"] = json!("file seconds.microseconds");
        Ok(with_sheets(&info, sheets))
    }

    fn quiet_point(&self, args: QuietPoint, state: &SessionState) -> Result<Value> {
        let within = args.within_us.unwrap_or(300_000);
        ensure!((20_000..=5_000_000).contains(&within), "INVALID_ARGUMENTS: within_us must be 20000..=5000000");
        let project = self.media_project(&state.project);
        activity::timeline_range(&project, None)?;
        media::check_media(&project)?;
        self.prepare_sound(&project, state, "quiet_point")?;
        let quiet = |time| inputs::quiet_point(&project, &self.host.cache_dir, time, within);
        match (args.time_us, args.times_us) {
            (Some(time), None) => quiet(time),
            (None, Some(times)) => {
                ensure!((1..=32).contains(&times.len()), "INVALID_ARGUMENTS: times_us holds 1 to 32 times");
                Ok(json!({"points": times.into_iter().map(quiet).collect::<Result<Vec<_>>>()?}))
            }
            _ => anyhow::bail!("INVALID_ARGUMENTS: give time_us or times_us"),
        }
    }

    /// Listens to the whole video, and with a run also mixes it, as one edit of the run.
    fn mix_sound(&self, args: MixSound, state: &SessionState) -> Result<Value> {
        if let Some(run) = &args.run_id {
            owns_run(state, run)?;
        }
        let project = self.media_project(&state.project);
        let words = transcript::derive(&project, &self.host.transcripts).map(|d| d.words).unwrap_or_default();
        let touched = std::cell::Cell::new(std::time::Instant::now());
        let going = || {
            ensure!(!self.closed.load(Ordering::Acquire), mix::STOPPED);
            if let Some(run) = &args.run_id {
                self.host.session.check_run(run)?;
                // A long video is mixed for longer than a run stays open without a call.
                if touched.get().elapsed().as_secs() >= 5 {
                    touched.set(std::time::Instant::now());
                    self.host.session.touch_run(None, |open| open == run)?;
                }
            }
            Ok(())
        };
        let ready = |missing: Vec<mix::Missing>| self.prepare_mix(missing, state);
        let mixed = mix::plan(&project, &words, &self.host.cache_dir, &args, &going, &ready)?;
        let mut answer = mixed.answer;
        if let Some(run) = args.run_id.as_ref().filter(|_| !mixed.edits.is_empty()) {
            let expect = state.unchanged();
            let result = self.host.session.apply_edits(run, &new_id(), mixed.edits, expect)?;
            answer["revision"] = json!(result.stamp.revision);
        }
        Ok(answer)
    }

    /// Starts `work` as a job of this client, and of the open run when there is one.
    fn start_job(
        &self,
        state: &SessionState,
        kind: &'static str,
        work: impl FnOnce(Arc<AtomicBool>, Progress) -> Result<Value> + Send + 'static,
    ) -> Result<Value> {
        let run = state.open_run.as_ref().map(|run| run.run_id.as_str());
        self.host.start_job(&self.client.id, run, kind, state.stamp.clone(), work)
    }

    /// Makes the sounds a mix plays as a job, waited for here while a client is sure to wait too.
    fn prepare_mix(&self, missing: Vec<mix::Missing>, state: &SessionState) -> Result<()> {
        const WAIT: std::time::Duration = std::time::Duration::from_secs(20);
        if missing.is_empty() {
            return Ok(());
        }
        let cache = self.host.cache_dir.clone();
        let job = self.start_job(state, "analysis", move |cancel, progress| {
            mix::make(&missing, &cache, &|| check_cancel(&cancel), |done| {
                progress.set("preparing_audio", Some(done));
            })?;
            Ok(json!({"prepared": missing.len()}))
        })?;
        let id = job["job_id"].as_str().unwrap_or_default();
        let job = self.host.jobs.wait_for(&self.client.id, id, self.answer_within.unwrap_or(WAIT), &self.closed)?;
        match (job["status"].as_str(), job["error"].as_str()) {
            (Some("done"), _) => Ok(()),
            (_, Some(error)) => anyhow::bail!("{error}"),
            _ => anyhow::bail!(
                "AUDIO_NOT_READY: preparing the voice as job {id}; wait with job action wait until done, then call mix_sound again with the same arguments"
            ),
        }
    }

    fn describe_clip(&self, args: DescribeClip, state: &SessionState) -> Result<Value> {
        let project = self.media_project(&state.project);
        let part = self.picture_part(&project, args.clip_id.as_deref(), args.asset_id.as_deref(), args.range_us)?;
        let max = args.max_shots.unwrap_or(6);
        ensure!((1..=16).contains(&max), "INVALID_ARGUMENTS: max_shots must be 1..=16");
        vision_models::check(nuzky_vision::models::SCENE, &self.scene_refused)?;
        let refused = self.scene_refused.clone();
        let job = self.start_job(state, "describe", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::SCENE, &refused, &cancel, &progress)?;
            progress.set("looking", None);
            let times = inputs::shots(&part, max, &|| cancel.load(Ordering::Relaxed))?;
            let texts = nuzky_vision::scene::describe(
                &part.asset,
                &times,
                &nuzky_analysis::models_dir(),
                &cancel,
                &mut |done| progress.set("describing", Some(done)),
            )?;
            let shots: Vec<Value> = times
                .iter()
                .zip(&texts)
                .enumerate()
                .map(|(i, (&t, text))| {
                    let end = times.get(i + 1).copied().unwrap_or(part.range.1);
                    json!({"start_us": t, "end_us": end, "timeline_us": part.timeline(t), "description": text})
                })
                .collect();
            let mut result = part.describe();
            result["shots"] = json!(shots);
            Ok(result)
        })?;
        self.answer_job(&job)
    }

    fn track_object(&self, args: TrackObject, state: &SessionState) -> Result<Value> {
        let words = args.words.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!words.is_empty(), "INVALID_ARGUMENTS: words names what to follow");
        ensure!(
            words.chars().count() <= nuzky_vision::florence::MAX_WORDS,
            "INVALID_ARGUMENTS: name what to follow in at most {} characters",
            nuzky_vision::florence::MAX_WORDS
        );
        let project = self.media_project(&state.project);
        let part = self.picture_part(&project, args.clip_id.as_deref(), args.asset_id.as_deref(), args.range_us)?;
        let (start, end) = part.range;
        let every = match args.every_us {
            Some(every) => {
                ensure!(
                    (100_000..=10_000_000).contains(&every),
                    "INVALID_ARGUMENTS: every_us must be 100000..=10000000"
                );
                every
            }
            None => 500_000.max((end - start + 59) / 60),
        };
        let times: Vec<i64> = if part.is_image() || end - start <= 1 {
            vec![start]
        } else {
            (0..).map(|i| start + (every / 2).min((end - start) / 2) + i * every).take_while(|t| *t < end).collect()
        };
        ensure!(
            times.len() <= 120,
            "INVALID_ARGUMENTS: that is {} looks, at most 120; give a larger every_us or a shorter range_us",
            times.len()
        );
        vision_models::check(nuzky_vision::models::SCENE, &self.scene_refused)?;
        let refused = self.scene_refused.clone();
        let job = self.host.start_job(
            &self.client.id,
            state.open_run.as_ref().map(|run| run.run_id.as_str()),
            "track",
            state.stamp.clone(),
            move |cancel, progress| {
                vision_models::ensure(nuzky_vision::models::SCENE, &refused, &cancel, &progress)?;
                let seen = nuzky_vision::scene::track(
                    &part.asset,
                    &times,
                    &words,
                    &nuzky_analysis::models_dir(),
                    &cancel,
                    &mut |done| progress.set("looking", Some(done)),
                )?;
                let found = seen.iter().filter(|s| s.matches).count() as f64 / seen.len().max(1) as f64;
                let mut result = part.describe();
                result["words"] = json!(words);
                result["every_us"] = json!(every);
                result["size"] = json!([part.asset.width, part.asset.height]);
                result["found"] = json!((found * 100.0).round() / 100.0);
                let track = findings::track(&seen, |t| part.timeline(t));
                result.as_object_mut().context("The part is no object")?.extend(track);
                Ok(result)
            },
        )?;
        self.answer_job(&job)
    }

    /// A video or image clip or file whose picture the scene model can look at.
    fn picture_part(
        &self,
        project: &Project,
        clip_id: Option<&str>,
        asset_id: Option<&str>,
        range: Option<[i64; 2]>,
    ) -> Result<inputs::Part> {
        let part = inputs::part(project, clip_id, asset_id, range)?;
        ensure!(
            part.asset.kind != nuzky_engine::model::AssetKind::Audio,
            "NO_PICTURE: {} is a sound file; it has no picture",
            part.asset.name
        );
        Ok(part)
    }

    /// Renders and mixes the range as a job, so a long range reports progress and can be cancelled,
    /// and answers in this call when the job finishes within a few seconds.
    fn activity(&self, args: Activity, state: &SessionState) -> Result<Value> {
        let points = args.points.unwrap_or(60);
        ensure!((8..=200).contains(&points), "INVALID_ARGUMENTS: points must be 8..=200");
        let project = self.media_project(&state.project);
        let range = activity::timeline_range(&project, args.range_us)?;
        media::check_media(&project)?;
        let cache = self.host.cache_dir.clone();
        // Everything the mix can play, music included, also sound that a transition carries over
        // the range's edge; the mix leaves out files whose sound is not prepared.
        let heard: HashSet<&str> = project
            .tracks
            .iter()
            .filter(|track| !track.muted && track.kind != nuzky_engine::model::TrackKind::Text)
            .flat_map(|track| &track.clips)
            .filter_map(|clip| match &clip.content {
                nuzky_engine::model::ClipContent::Media { asset_id, volume, .. } if *volume > 0.0 => {
                    Some(asset_id.as_str())
                }
                _ => None,
            })
            .collect();
        let unprepared: Vec<_> = project
            .assets
            .iter()
            .filter(|a| heard.contains(a.id.as_str()) && nuzky_engine::audio::has_audio(a))
            .filter(|a| !nuzky_engine::audio::pcm_path(&cache, a).exists())
            .cloned()
            .collect();
        let job = self.start_job(state, "activity", move |cancel, progress| {
            for (i, asset) in unprepared.iter().enumerate() {
                progress.set("preparing_audio", Some(i as f32 / unprepared.len() as f32));
                nuzky_engine::audio::ensure_pcm(&cache, asset, |_| check_cancel(&cancel))?;
            }
            let cancelled = || cancel.load(Ordering::Relaxed);
            activity::activity(&project, &cache, range, points, &cancelled, &|done| progress.set("looking", Some(done)))
        })?;
        self.answer_job(&job)
    }

    /// The job's result when it finishes within a few seconds, else the job to wait for.
    fn answer_job(&self, job: &Value) -> Result<Value> {
        let id = job["job_id"].as_str().context("Job has no id")?;
        let job = self.host.jobs.wait_for(&self.client.id, id, ANSWER_WAIT, &self.closed)?;
        match job["status"].as_str() {
            Some("done") => Ok(job["result"].clone()),
            Some("failed") => anyhow::bail!("{}", job["error"].as_str().unwrap_or("JOB_FAILED")),
            _ => Ok(job),
        }
    }

    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    fn run_plugin(&self, args: RunPlugin, state: &SessionState) -> Result<Value> {
        let (run, mode) = if args.dry_run {
            (state.open_run.as_ref().map(|run| run.run_id.clone()), plugins::Mode::DryRun)
        } else {
            let run_id = args.run_id.context("INVALID_ARGUMENTS: run_id is required unless dry_run is true")?;
            owns_run(state, &run_id)?;
            (Some(run_id), plugins::Mode::Apply)
        };
        let prepared = plugins::prepare(
            &self.host,
            state,
            &args.id,
            &args.inputs,
            args.action.as_deref(),
            args.selection,
            args.playhead_us,
            if args.dry_run { plugins::Caller::Preview } else { plugins::Caller::Agent },
        )?;
        self.answer_job(&plugins::start(&self.host, &self.client.id, run, mode, prepared, state)?)
    }

    fn import(&self, args: Import, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        ensure!(!args.paths.is_empty(), "INVALID_ARGUMENTS: no paths to import");
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let mut requests = self.import_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        // A retry after a failed save reuses the probed assets, so it never adds them twice.
        let prepared = match requests.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                ensure!(entry.get().paths == args.paths, "REQUEST_CONFLICT: request_id was used with different paths");
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                let assets = args
                    .paths
                    .iter()
                    .map(|p| {
                        if team_things::names_one(p) {
                            return team_things::image(&Whose::of(&state.project), p);
                        }
                        let path = self.resolve(p);
                        ensure_file(&path)?;
                        probe(&kept(dunce::canonicalize(&path).context("Resolving media path")?)?, new_id())
                    })
                    .collect::<Result<Vec<_>>>()?;
                nuzky_session::network::allow_picked(&assets)?;
                entry.insert(PreparedImport { paths: args.paths, assets, expect: state.unchanged() })
            }
        };
        let ids: Vec<_> = prepared.assets.iter().map(|a| a.id.clone()).collect();
        let without_sound: Vec<_> = prepared
            .assets
            .iter()
            .filter(|a| a.kind == nuzky_engine::model::AssetKind::Video && !a.has_audio)
            .filter_map(|a| Some(json!({"asset_id": a.id, "reason": unplayable_sound(Path::new(&a.path)).ok()??})))
            .collect();
        let result = self.host.session.apply_edits(
            &args.run_id,
            &request_id,
            vec![EditCmd::AddAssets { assets: prepared.assets.clone() }],
            prepared.expect.clone(),
        )?;
        Ok(json!({
            "revision": result.stamp.revision,
            "asset_ids": ids,
            "without_sound": without_sound,
        }))
    }

    fn relink(&self, args: Relink, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let path = self.resolve(&args.path);
        ensure_file(&path)?;
        let assets = nuzky_session::relink(&state.project, &args.asset_id, &dunce::canonicalize(&path)?)?;
        let ids: Vec<_> = assets.iter().map(|a| a.id.clone()).collect();
        let result = self.host.session.apply_edits(
            &args.run_id,
            &new_id(),
            vec![EditCmd::RelinkAssets { assets }],
            state.unchanged(),
        )?;
        Ok(json!({
            "revision": result.stamp.revision,
            "asset_ids": ids,
        }))
    }

    fn generate_sound(&self, args: GenerateSound, state: &SessionState) -> Result<Value> {
        let agreed = args.price_agreed == Some(true);
        let makers = match &self.phone {
            Some(phone) => (phone.sounds)()?,
            None => crate::sounds::makers_here(),
        };
        let maker = crate::sounds::maker_for_agent(args.maker, makers, args.kind, args.seconds, agreed)?;
        let job = self.start_job(state, "sound", move |cancel, progress| {
            progress.set("making_sound", None);
            let sound = crate::sounds::make(&args.description, args.kind, args.seconds, &maker, &cancel)?;
            Ok(json!({"sound": sound}))
        })?;
        self.answer_job(&job)
    }

    /// Downloads the sound when needed, then adds it and its clip as one edit of the run.
    fn add_sound(&self, args: AddSound, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        ensure!(args.at_us >= 0, "INVALID_ARGUMENTS: at_us must not be negative");
        let whose = Whose::of(&state.project);
        if args.rights_confirmed == Some(true) && team_things::is_from_youtube(&whose, &args.id) {
            crate::sounds::confirm_youtube_rights()?;
        }
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let prepared = {
            let mut requests = self.sound_requests.lock().unwrap();
            requests.retain(|(run, _), _| run == &args.run_id);
            match requests.get(&key) {
                Some((id, prepared)) => {
                    ensure!(id == &args.id, "REQUEST_CONFLICT: request_id was used with another sound");
                    prepared.clone()
                }
                None => {
                    // A retry after a failed save reuses this, so the asset is never added twice.
                    let mut edits = Vec::new();
                    let asset_id = match team_things::existing_sound(&whose, &state.project.assets, &args.id) {
                        Some(asset) => asset.id.clone(),
                        None => {
                            // Stop in the app ends the run, and with it the download.
                            let stopped = || {
                                self.closed.load(Ordering::Acquire)
                                    || self.host.session.check_run(&args.run_id).is_err()
                            };
                            let asset = team_things::sound(&whose, &args.id, &self.host.cache_dir, stopped)?;
                            let id = asset.id.clone();
                            edits.push(EditCmd::AddAssets { assets: vec![asset] });
                            id
                        }
                    };
                    edits.push(EditCmd::AddClip {
                        asset_id: asset_id.clone(),
                        start_us: Some(args.at_us),
                        track_id: None,
                    });
                    let prepared = (asset_id, edits, state.unchanged());
                    requests.insert(key, (args.id.clone(), prepared.clone()));
                    prepared
                }
            }
        };
        let (asset_id, edits, expect) = prepared;
        let result = self.host.session.apply_edits(&args.run_id, &request_id, edits, expect)?;
        let snapshot = self.host.session.state()?.project;
        let asset = snapshot.asset(&asset_id).context("Added sound is missing")?;
        let clip = result.clips.iter().find(|c| matches!(&c.clip.content, nuzky_engine::model::ClipContent::Media { asset_id: a, .. } if a == &asset_id));
        let credit = asset.credit.as_ref();
        Ok(json!({
            "revision": result.stamp.revision,
            "asset_id": asset_id, "clip_id": clip.map(|c| &c.clip.id), "track_id": clip.map(|c| &c.track_id),
            "start_us": clip.map(|c| c.clip.start_us), "duration_us": clip.map(|c| c.clip.duration_us),
            "needs_credit": credit.is_some_and(|c| c.license == nuzky_engine::model::License::CcBy),
            "credit": credit,
        }))
    }

    fn add_youtube_video(&self, args: AddYoutubeVideo, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        ensure!(args.at_us.is_none_or(|t| t >= 0), "INVALID_ARGUMENTS: at_us must not be negative");
        let part = match (args.start_us, args.end_us) {
            (Some(start_us), Some(end_us)) => Some(nuzky_engine::model::Part { start_us, end_us }),
            (None, None) => None,
            _ => anyhow::bail!("INVALID_ARGUMENTS: pass both start_us and end_us, or neither"),
        };
        if args.rights_confirmed == Some(true) {
            crate::sounds::confirm_youtube_rights()?;
        }
        let request_id = args.request_id.unwrap_or_else(new_id);
        let tag = json!([args.link, args.start_us, args.end_us, args.at_us]);
        let (_, asset_id, edits, expect) = {
            let mut requests = self.video_requests.lock().unwrap();
            requests.retain(|(run, _), _| run == &args.run_id);
            let key = (args.run_id.clone(), request_id.clone());
            match requests.get(&key) {
                Some(prepared) => {
                    ensure!(prepared.0 == tag, "REQUEST_CONFLICT: request_id was used with other video arguments");
                    prepared.clone()
                }
                None => {
                    let stop = Arc::new(AtomicBool::new(false));
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (cache, worker_stop, link) = (self.host.cache_dir.clone(), stop.clone(), args.link.clone());
                    // The lookup runs here too, so a Stop while YouTube is slow to answer returns at once.
                    std::thread::Builder::new().name("youtube-video-download".into()).spawn(move || {
                        let asset = crate::videos::link(&link, &worker_stop).and_then(|video| {
                            // Stopped while looking up: nothing more to download.
                            ensure!(!worker_stop.load(Ordering::Relaxed), "CANCELLED: the download stopped");
                            crate::videos::asset(&video, part, &cache, &worker_stop, |_| {})
                        });
                        tx.send(asset).ok();
                    })?;
                    let asset = loop {
                        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                            Ok(result) => break result?,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                if self.closed.load(Ordering::Acquire)
                                    || self.host.session.check_run(&args.run_id).is_err()
                                {
                                    stop.store(true, Ordering::Relaxed);
                                    anyhow::bail!("CANCELLED: the download stopped");
                                }
                                // A long download is work of the run, not idleness that ends it.
                                self.host.session.touch_run(None, |run| run == args.run_id)?;
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                                anyhow::bail!("SOURCE_FAILED: the download stopped unexpectedly");
                            }
                        }
                    };
                    let asset_id = asset.id.clone();
                    let mut edits = vec![EditCmd::AddAssets { assets: vec![asset] }];
                    if let Some(at_us) = args.at_us {
                        edits.push(EditCmd::AddClip {
                            asset_id: asset_id.clone(),
                            start_us: Some(at_us),
                            track_id: None,
                        });
                    }
                    let prepared = (tag, asset_id, edits, state.unchanged());
                    requests.insert(key, prepared.clone());
                    prepared
                }
            }
        };
        let result = self.host.session.apply_edits(&args.run_id, &request_id, edits, expect)?;
        let snapshot = self.host.session.state()?.project;
        let asset = snapshot.asset(&asset_id).context("Added video is missing")?;
        let clip = result.clips.iter().find(|c| matches!(&c.clip.content, nuzky_engine::model::ClipContent::Media { asset_id: a, .. } if a == &asset_id));
        Ok(json!({
            "revision": result.stamp.revision,
            "asset_id": asset_id, "asset_duration_us": asset.duration_us, "part": asset.part,
            "clip_id": clip.map(|c| &c.clip.id), "track_id": clip.map(|c| &c.track_id),
            "start_us": clip.map(|c| c.clip.start_us),
            "duration_us": clip.map_or(asset.duration_us, |c| c.clip.duration_us),
        }))
    }

    /// A picture the project has already goes through the edit as well, which changes nothing but saves, so a save
    /// that failed the first time is retried.
    fn import_web_image(&self, args: ImportWebImage, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        // Stop in the app ends the run, and with it the download.
        let stopped = || self.closed.load(Ordering::Acquire) || self.host.session.check_run(&args.run_id).is_err();
        let (asset, url) = match crate::web_image::fetch(&args.url, stopped)? {
            crate::web_image::Found::Picture(asset, url) => (*asset, url),
            crate::web_image::Found::Page(pictures) => return Ok(json!({"asset_id": null, "pictures": pictures})),
        };
        let asset = match state.project.assets.iter().find(|a| Path::new(&a.path) == Path::new(&asset.path)) {
            Some(existing) => existing.clone(),
            None => asset,
        };
        let result = self.host.session.apply_edits(
            &args.run_id,
            &new_id(),
            vec![EditCmd::AddAssets { assets: vec![asset.clone()] }],
            state.unchanged(),
        )?;
        Ok(json!({
            "revision": result.stamp.revision, "asset_id": asset.id,
            "name": asset.name, "width": asset.width, "height": asset.height, "url": url,
        }))
    }

    fn add_sticker(&self, args: AddSticker, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        ensure!(args.at_us >= 0, "INVALID_ARGUMENTS: at_us must not be negative");
        ensure!(args.duration_us.is_none_or(|d| d > 0), "INVALID_ARGUMENTS: duration_us must be positive");
        let pick = crate::stickers::find(&args.sticker)?;
        let request_id = args.request_id.unwrap_or_else(new_id);
        let tag = json!([pick.key, args.at_us, args.duration_us, args.transform]);
        let (prepared, expect) = {
            let mut requests = self.sticker_requests.lock().unwrap();
            requests.retain(|(run, _), _| run == &args.run_id);
            let key = (args.run_id.clone(), request_id.clone());
            match requests.get(&key) {
                Some((previous, prepared, expect)) => {
                    ensure!(previous == &tag, "REQUEST_CONFLICT: request_id was used with other sticker arguments");
                    (prepared.clone(), expect.clone())
                }
                None => {
                    let prepared = crate::stickers::prepare(
                        pick,
                        &state.project.assets,
                        args.at_us,
                        args.duration_us,
                        args.transform,
                    )?;
                    let expect = state.unchanged();
                    requests.insert(key, (tag, prepared.clone(), expect.clone()));
                    (prepared, expect)
                }
            }
        };
        let result = self.host.session.apply_edits(&args.run_id, &request_id, prepared.edits, expect)?;
        let clip = result.clips.iter().find(|c| matches!(&c.clip.content, nuzky_engine::model::ClipContent::Media { asset_id, .. } if asset_id == &prepared.asset_id)).context("Added sticker is missing")?;
        let nuzky_engine::model::ClipContent::Media { transform, .. } = &clip.clip.content else { unreachable!() };
        let mut answer = json!({
            "revision": result.stamp.revision,
            "asset_id": prepared.asset_id, "clip_id": clip.clip.id, "track_id": clip.track_id,
            "start_us": clip.clip.start_us, "duration_us": clip.clip.duration_us, "transform": transform,
            "sticker": {"key": pick.key, "emoji": pick.emoji, "name": pick.name},
        });
        let lies_over = self.lies_over(std::slice::from_ref(&clip.clip.id));
        if !lies_over.is_empty() {
            answer["lies_over"] = json!(lies_over);
        }
        Ok(answer)
    }

    /// Which of the things an agent `placed` now lie over a title, graphic, emoji or the captions, in words.
    fn lies_over(&self, placed: &[String]) -> Vec<String> {
        let Some(state) = (!placed.is_empty()).then(|| self.host.session.state().ok()).flatten() else {
            return Vec::new();
        };
        let placed: Vec<&str> = placed.iter().map(String::as_str).collect();
        let mut text = nuzky_engine::text::TextRenderer::new();
        let over = nuzky_vision::covered::Overlays::of(&state.project, &mut text).collisions(&placed, &mut text);
        let mut said: Vec<String> = over.into_iter().take(MAX_LIES_OVER).map(|c| c.said).collect();
        said.extend(self.over_faces(&state.project, &placed));
        said
    }

    /// Which of them hide a face, with the place beside it. Only where the face model is already on this device.
    fn over_faces(&self, project: &Project, placed: &[&str]) -> Vec<String> {
        let models = nuzky_analysis::models_dir();
        let found =
            nuzky_vision::covered::placed_over_faces(&self.media_project(project), placed, &models, &self.closed);
        let said = |c: nuzky_vision::covered::Covered| {
            let (from, to) = (c.start_us as f64 / 1e6, c.end_us as f64 / 1e6);
            let free = match c.suggestion.as_ref().map(|s| s.edits.as_slice()) {
                Some([EditCmd::UpdateClip { transform: Some(t), .. }]) => {
                    format!("free beside it: x {:.3}, y {:.3}, scale {:.3}", t.x, t.y, t.scale)
                }
                Some(_) => "analyze covered_faces gives a free place".to_owned(),
                None if c.kind == "sticker" => "no place beside it is free: let it fill the whole frame".to_owned(),
                None => "no place beside it is free: make it smaller or show it at another time".to_owned(),
            };
            format!("{} \"{}\" ({}) covers the face from {from:.1} to {to:.1} s; {free}", c.kind, c.label, c.clip_id)
        };
        found.unwrap_or_default().into_iter().take(MAX_LIES_OVER).map(said).collect()
    }

    fn analyze(&self, args: Analyze, state: &SessionState) -> Result<Value> {
        if matches!(args.kind, AnalysisKind::Retakes) {
            // Pure computation over stored words, so it answers at once instead of as a job.
            ensure!(args.asset_id.is_none(), "INVALID_ARGUMENTS: retakes reads the whole timeline; omit asset_id");
            let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
            ensure!(
                derived.untranscribed.is_empty(),
                "TRANSCRIPT_MISSING: transcribe every heard asset first, untranscribed: {}",
                derived.untranscribed.join(", ")
            );
            let mut result = findings::retakes(&nuzky_analysis::retakes(&derived.words, &derived.languages));
            let takes = crate::takes::takes(&state.project, &derived);
            result["takes_key"] = json!(crate::takes::takes_key(&state.project, &derived, &takes));
            // Before any cut the takes are the groups again, in the same order.
            if !state.project.speech_cuts.is_empty() {
                result["takes"] = json!(findings::takes(&takes));
            }
            result["transcript_key"] = json!(transcript::word_key(&state.project, &derived.words));
            return Ok(result);
        }
        if matches!(args.kind, AnalysisKind::Emphasis) {
            // Reads stored words and the prepared sound of their files, so it answers at once too.
            ensure!(args.asset_id.is_none(), "INVALID_ARGUMENTS: emphasis reads the whole timeline; omit asset_id");
            let project = self.media_project(&state.project);
            let derived = transcript::derive(&project, &self.host.transcripts)?;
            if derived.untranscribed.is_empty() {
                self.prepare_sound(&project, state, "analyze")?;
            }
            let mut from = crate::style::Defaults::read(&state.project);
            let zooms = crate::zooms::suggest_paced(&project, &derived, &self.host.cache_dir, from.punch_in())?;
            return Ok(from.note(json!({"zooms": zooms, "time_basis": "timeline",
                "transcript_key": transcript::word_key(&state.project, &derived.words)})));
        }
        if matches!(args.kind, AnalysisKind::Fillers) && args.asset_id.is_none() {
            // Stored words and the prepared sound of their files, so it answers at once too.
            let project = self.media_project(&state.project);
            let derived = transcript::derive(&project, &self.host.transcripts)?;
            ensure!(
                derived.untranscribed.is_empty(),
                "TRANSCRIPT_MISSING: transcribe every heard asset first, untranscribed: {}",
                derived.untranscribed.join(", ")
            );
            self.prepare_sound(&project, state, "analyze")?;
            let hesitations: Vec<_> = transcript::hesitations(&project, &derived, &self.host.cache_dir)
                .into_iter()
                .map(|h| json!({"after_word": h.after_word, "start_us": h.start_us, "end_us": h.end_us}))
                .collect();
            let found = nuzky_analysis::retakes(&derived.words, &derived.languages);
            return Ok(
                json!({"fillers": findings::fillers(&found.fillers), "maybe_fillers": findings::fillers(&found.maybe),
                "hesitations": hesitations, "time_basis": "timeline",
                "transcript_key": transcript::word_key(&state.project, &derived.words)}),
            );
        }
        if matches!(args.kind, AnalysisKind::CoveredFaces) {
            return self.covered_faces(args, state);
        }
        if matches!(args.kind, AnalysisKind::ThumbnailFrames) {
            return self.thumbnail_frames(args, state);
        }
        if matches!(args.kind, AnalysisKind::Still) {
            return self.still_parts(args, state);
        }
        let asset_id = args.asset_id.context("INVALID_ARGUMENTS: asset_id is required for this kind")?;
        let mut asset = state.project.asset(&asset_id).with_context(|| format!("UNKNOWN_ASSET: {asset_id}"))?.clone();
        asset.path = self.resolve(&asset.path).to_string_lossy().into_owned();
        ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
        ensure!(
            args.params.range_us.is_none() || matches!(args.kind, AnalysisKind::Loudness | AnalysisKind::Beats),
            "INVALID_ARGUMENTS: range_us goes with loudness and beats"
        );
        let part = findings::part(asset.duration_us, args.params.range_us)?;
        let windows = matches!(args.kind, AnalysisKind::Loudness)
            .then(|| findings::windows(part, args.params.window_us))
            .transpose()?;
        let transcript = if matches!(args.kind, AnalysisKind::Fillers) {
            let record =
                self.host.transcripts.get(&asset)?.context("TRANSCRIPT_MISSING: transcribe this asset first")?;
            Some(nuzky_analysis::Transcript {
                language: record.language,
                words: record.words,
                segments: vec![],
                heard: None,
                unwritten: record
                    .unwritten
                    .iter()
                    .map(|said| nuzky_analysis::Range { start_us: said.start_us, end_us: said.end_us })
                    .collect(),
            })
        } else {
            None
        };
        let cache = self.host.cache_dir.clone();
        self.host.start_job(&self.client.id, state.open_run.as_ref().map(|run| run.run_id.as_str()), "analysis", state.stamp.clone(), move |cancel, progress| {
            check_cancel(&cancel)?;
            progress.set("analyzing", None);
            let p = args.params;
            let result = match args.kind {
                AnalysisKind::Silences => json!({"ranges": nuzky_analysis::silences_cancellable(&asset, &cache, SilenceParams { threshold_db: p.threshold_db, min_silence_us: p.min_silence_us.unwrap_or(400_000), pad_us: p.pad_us.unwrap_or(120_000) }, || cancel.load(Ordering::Relaxed))?}),
                AnalysisKind::Loudness => {
                    let cancelled = || cancel.load(Ordering::Relaxed);
                    let windows = windows.context("Missing loudness windows")?;
                    let levels = |window| nuzky_analysis::loudness_cancellable(&asset, &cache, window, cancelled);
                    let short = findings::needs_short(windows).then(|| levels(findings::SHORT_WINDOW_US)).transpose()?;
                    let program = nuzky_analysis::program_loudness_cancellable(&asset, &cache, cancelled)?;
                    findings::loudness(windows, &levels(windows.us)?, short.as_deref(), &program, asset.duration_us)
                }
                AnalysisKind::Scenes => json!({"cuts": nuzky_analysis::scene_cuts_cancellable(&asset, SceneParams { threshold: p.threshold.unwrap_or(0.18), min_gap_us: p.min_gap_us.unwrap_or(300_000) }, || cancel.load(Ordering::Relaxed))?}),
                AnalysisKind::Fillers => {
                    let t = transcript.context("Missing filler transcript")?;
                    nuzky_engine::audio::ensure_pcm(&cache, &asset, |_| check_cancel(&cancel))?;
                    let peaks = nuzky_engine::audio::prepared_peaks(&cache, &asset).unwrap_or_default();
                    let gaps: Vec<_> = t.words.windows(2).map(|w| nuzky_analysis::Range { start_us: w[0].end_us, end_us: w[1].start_us })
                        .filter(|g| g.end_us - g.start_us >= nuzky_analysis::HESITATION_US).collect();
                    let hesitations: Vec<_> = nuzky_analysis::hesitations(&peaks, &gaps).into_iter().flatten()
                        .filter(|h| !t.unwritten.iter().any(|said| said.start_us < h.end_us && h.start_us < said.end_us)).collect();
                    json!({"ranges": nuzky_analysis::filler_words(&t, &t.language), "hesitations": hesitations})
                }
                AnalysisKind::Beats => {
                    let found = nuzky_analysis::beats_cancellable(&asset, &cache, || cancel.load(Ordering::Relaxed))?;
                    findings::beats(&found, p.range_us.map(|_| part))
                }
                AnalysisKind::Retakes | AnalysisKind::Emphasis | AnalysisKind::ThumbnailFrames | AnalysisKind::CoveredFaces | AnalysisKind::Still => {
                    anyhow::bail!("This kind is not an asset analysis")
                }
            };
            check_cancel(&cancel)?;
            let mut answer = json!({"asset_id": asset.id, "time_basis": "source", "analysis": result});
            notes::analysis(args.kind, &mut answer);
            Ok(answer)
        })
    }

    /// Where the videos of the main track stay still, in timeline time, as a job.
    fn still_parts(&self, args: Analyze, state: &SessionState) -> Result<Value> {
        ensure!(args.asset_id.is_none(), "INVALID_ARGUMENTS: still reads the main track; omit asset_id");
        let project = self.media_project(&state.project);
        crate::still::check(&project)?;
        self.start_job(state, "analysis", move |cancel, progress| {
            let cancelled = || cancel.load(Ordering::Relaxed);
            let found = crate::still::find(&project, &cancelled, &|done| progress.set("analyzing", Some(done)))?;
            check_cancel(&cancel)?;
            Ok(json!({"time_basis": "timeline", "analysis": found}))
        })
    }

    /// Renders the timeline without text and scores frames for a cover, as a job.
    fn thumbnail_frames(&self, args: Analyze, state: &SessionState) -> Result<Value> {
        ensure!(args.asset_id.is_none(), "INVALID_ARGUMENTS: thumbnail_frames reads the whole timeline; omit asset_id");
        let format = match args.params.format.as_deref() {
            None => None,
            Some("9:16") => Some(nuzky_vision::Format::Vertical),
            Some("16:9") => Some(nuzky_vision::Format::Wide),
            Some(other) => anyhow::bail!("INVALID_ARGUMENTS: format is \"9:16\" or \"16:9\", not {other:?}"),
        };
        let project = self.media_project(&state.project);
        activity::timeline_range(&project, None)?;
        media::check_media(&project)?;
        let models = nuzky_analysis::models_dir();
        vision_models::check(nuzky_vision::models::FRAMES, &self.vision_refused)?;
        let refused = self.vision_refused.clone();
        let format = format.unwrap_or(nuzky_vision::Format::of(&project.canvas));
        // Which frame suits a cover does not depend on what is behind the person.
        let project = nuzky_engine::matte::without_backgrounds(&project);
        self.start_job(state, "analysis", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::FRAMES, &refused, &cancel, &progress)?;
            let candidates = nuzky_vision::thumbnail_frames(&project, &models, Some(format), &cancel, &mut |phase, done| {
                let phase = match phase {
                    nuzky_vision::thumbnails::Phase::Looking => "looking",
                    nuzky_vision::thumbnails::Phase::Scoring => "scoring",
                };
                progress.set(phase, Some(done))
            })?;
            Ok(json!({"kind": "thumbnail_frames", "time_basis": "timeline", "format": format, "candidates": candidates}))
        })
    }

    /// Finds texts, stickers and graphics over a face, as a job. Without the face model it answers why, as the check is optional.
    fn covered_faces(&self, args: Analyze, state: &SessionState) -> Result<Value> {
        ensure!(args.asset_id.is_none(), "INVALID_ARGUMENTS: covered_faces reads the whole timeline; omit asset_id");
        let project = self.media_project(&state.project);
        activity::timeline_range(&project, None)?;
        media::check_media(&project)?;
        let skipped = |reason: anyhow::Error| json!({"kind": "covered_faces", "skipped": format!("{reason:#}")});
        if let Err(reason) = vision_models::check(nuzky_vision::models::REFRAME, &self.vision_refused) {
            return Ok(skipped(reason));
        }
        let models = nuzky_analysis::models_dir();
        let refused = self.vision_refused.clone();
        self.start_job(state, "analysis", move |cancel, progress| {
            if let Err(reason) = vision_models::ensure(nuzky_vision::models::REFRAME, &refused, &cancel, &progress) {
                check_cancel(&cancel)?;
                return Ok(skipped(reason));
            }
            let covered = nuzky_vision::covered::covered_by_cards(&project, &models, &cancel, &mut |p| {
                progress.set("looking", Some(p))
            })?;
            Ok(json!({"kind": "covered_faces", "time_basis": "timeline", "covered": covered}))
        })
    }

    fn reframe(&self, args: Reframe, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let (width, height) = narrow(&state.project.canvas, &args.format)?;
        let layout = match args.layout {
            ReframeLayout::Fill => None,
            ReframeLayout::Fade => Some(Layout::Fade),
            ReframeLayout::Stack => Some(Layout::Stack),
        };
        if let Some(layout) = layout {
            return self.lay_out(args, (width, height), layout, state);
        }
        let project = self.media_project(&state.project);
        let models = nuzky_analysis::models_dir();
        vision_models::check(nuzky_vision::models::REFRAME, &self.vision_refused)?;
        let refused = self.vision_refused.clone();
        let host = Arc::downgrade(&self.host);
        let cache = self.host.cache_dir.clone();
        let unchanged = state.unchanged();
        let run_id = args.run_id.clone();
        self.start_job(state, "reframe", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::REFRAME, &refused, &cancel, &progress)?;
            let result = nuzky_vision::reframe::reframe(
                &project,
                &models,
                (width, height),
                args.clip_ids.as_deref(),
                &cache,
                &cancel,
                &mut |p| progress.set("following_the_face", Some(p)),
            )?;
            check_cancel(&cancel)?;
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let applied =
                host.session.apply_edits(&run_id, &new_id(), result.commands, unchanged).map_err(|error| {
                    if error.to_string().starts_with("STALE_REVISION") {
                        anyhow!("STALE_REVISION: The project changed while following the face. Call reframe again.")
                    } else {
                        error
                    }
                })?;
            Ok(json!({"format":args.format, "width":width, "height":height,
            "followed":result.followed, "centred":result.centred, "revision":applied.stamp.revision}))
        })
    }

    /// Reframe's Fade and Stack, which need no face: one edit of the run, as a job like Fill's.
    fn lay_out(
        &self,
        args: Reframe,
        (width, height): (u32, u32),
        layout: Layout,
        state: &SessionState,
    ) -> Result<Value> {
        let clips = nuzky_engine::layout::placed(&state.project, args.clip_ids.as_deref(), layout)?;
        let host = Arc::downgrade(&self.host);
        let unchanged = state.unchanged();
        let run_id = args.run_id.clone();
        self.host.start_job(&self.client.id, Some(&args.run_id), "reframe", state.stamp.clone(), move |_, _| {
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let applied = host.session.apply_edits(
                &run_id,
                &new_id(),
                vec![EditCmd::SetLayout { width, height, clip_ids: args.clip_ids, layout }],
                unchanged,
            )?;
            Ok(json!({"format":args.format, "width":width, "height":height, "layout":layout, "clips":clips,
                "revision":applied.stamp.revision}))
        })
    }

    /// Follows a boxed thing through a video clip as a job and places the clip to keep it in the frame, as one edit of
    /// the run.
    fn follow_object(&self, args: FollowObject, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let project = self.media_project(&state.project);
        let host = Arc::downgrade(&self.host);
        let cache = self.host.cache_dir.clone();
        let unchanged = state.unchanged();
        let run_id = args.run_id.clone();
        self.start_job(state, "follow", move |cancel, progress| {
            let followed = nuzky_vision::follow::follow(
                &project,
                &args.clip_id,
                args.at_us,
                args.region,
                &cache,
                &cancel,
                &mut |p| progress.set("following", Some(p)),
            )?;
            check_cancel(&cancel)?;
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let applied =
                host.session.apply_edits(&run_id, &new_id(), followed.commands, unchanged).map_err(|error| {
                    if error.to_string().starts_with("STALE_REVISION") {
                        anyhow!("STALE_REVISION: The project changed while following. Call follow_object again.")
                    } else {
                        error
                    }
                })?;
            Ok(json!({"clip_id":args.clip_id, "keyframes":followed.keyframes, "found_us":followed.found_us,
            "lost_us":followed.lost_us, "revision":applied.stamp.revision}))
        })
    }

    /// Splits the sound of clips into clips of the voice and the background, as one edit of the run.
    fn split_voice(&self, args: SplitVoice, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        nuzky_engine::stems::available()?;
        let project = self.media_project(&state.project);
        ensure!(!args.clip_ids.is_empty(), "INVALID_ARGUMENTS: name the clips to split in clip_ids");
        let commands: Vec<EditCmd> =
            args.clip_ids.iter().map(|id| EditCmd::SplitSound { clip_id: id.clone() }).collect();
        let mut after = state.project.clone();
        for (command, id) in commands.iter().zip(&args.clip_ids) {
            after.apply(command.clone()).with_context(|| format!("INVALID_ARGUMENTS: clip {id}"))?;
        }
        let files: Vec<_> = project
            .assets
            .iter()
            .filter(|asset| {
                project.tracks.iter().flat_map(|t| &t.clips).any(|clip| {
                    args.clip_ids.contains(&clip.id)
                        && matches!(&clip.content, ClipContent::Media { asset_id, .. } if *asset_id == asset.id)
                })
            })
            .cloned()
            .collect();
        vision_models::check(nuzky_vision::models::SEPARATION, &self.separation_refused)?;
        let refused = self.separation_refused.clone();
        let host = Arc::downgrade(&self.host);
        let cache = self.host.cache_dir.clone();
        let run_id = args.run_id.clone();
        let there = state.same_timeline();
        self.start_job(state, "split-sound", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::SEPARATION, &refused, &cancel, &progress)?;
            for (index, asset) in files.iter().enumerate() {
                nuzky_engine::stems::ensure_stem(&cache, asset, Stem::Voice, |part| {
                    progress.set("splitting_the_sound", Some((index as f32 + part) / files.len() as f32));
                    check_cancel(&cancel)
                })?;
            }
            check_cancel(&cancel)?;
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let applied = host.session.apply_edits(&run_id, &new_id(), commands, there)?;
            let made = applied.outcome.select.as_chunks::<2>().0;
            let clips: Vec<Value> = args
                .clip_ids
                .iter()
                .zip(made)
                .map(|(id, [voice, background])| json!({"clip_id": id, "voice": voice, "background": background}))
                .collect();
            Ok(json!({"clips": clips, "revision": applied.stamp.revision}))
        })
    }

    /// Compares one picture of a clip before and after enhancing, or enhances the clip as one edit of the run.
    fn enhance_clip(&self, args: EnhanceClip, state: &SessionState) -> Result<Value> {
        use nuzky_engine::enhance::{HELPS, enlarged, gain, missing, only, unfit_file};
        nuzky_engine::enhance::available()?;
        let project = self.media_project(&state.project);
        let (_, asset) = crate::enhance::clip(&project, &args.clip_id).context("INVALID_ARGUMENTS")?;
        ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
        if let Some(reason) = unfit_file(asset) {
            anyhow::bail!("CANNOT_ENHANCE: {reason}");
        }
        let run_id = match (&args.run_id, args.compare_at_us) {
            (_, Some(_)) => None,
            (Some(run_id), None) => {
                owns_run(state, run_id)?;
                Some(run_id.clone())
            }
            (None, None) => anyhow::bail!("INVALID_ARGUMENTS: pass run_id, or compare_at_us to only compare"),
        };
        vision_models::check(nuzky_vision::models::ENHANCE, &self.enhance_refused)?;
        let refused = self.enhance_refused.clone();
        let host = Arc::downgrade(&self.host);
        let cache = self.host.cache_dir.clone();
        let (width, height) = enlarged((asset.width, asset.height));
        let there = state.same_timeline();
        self.start_job(state, "enhance", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::ENHANCE, &refused, &cancel, &progress)?;
            let wanted = only(&project, std::slice::from_ref(&args.clip_id));
            let left = missing(&cache, &wanted);
            if let Some(at_us) = args.compare_at_us {
                progress.set("enhancing_one_picture", None);
                let made = crate::enhance::look(&project, &cache, &args.clip_id, at_us, &cancel)?;
                let path = media::before_after(&made, &cache)?;
                let seconds = nuzky_vision::enhance::seconds(&cache, &left).ceil();
                return Ok(json!({"before_after_path": path, "width": width, "height": height, "seconds": seconds,
                    "sharper": crate::enhance::hundredths(made.gain), "helps": made.gain >= HELPS}));
            }
            let models = nuzky_analysis::models_dir();
            for (asset, chunks) in &left {
                nuzky_vision::enhance::prepare_file(asset, chunks, &cache, &models, &cancel, &mut |p| {
                    progress.set("enhancing", Some(p))
                })?;
            }
            check_cancel(&cancel)?;
            let sharper = gain(&cache, &project, &args.clip_id);
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let on = json!({"type": "updateClip", "clipId": args.clip_id, "enhance": true});
            let run_id = run_id.unwrap_or_default();
            let edit = vec![serde_json::from_value(on)?];
            let applied = host.session.apply_edits(&run_id, &new_id(), edit, there)?;
            Ok(json!({"clip_id": args.clip_id, "width": width, "height": height, "sharper": sharper.map(crate::enhance::hundredths),
                "helps": sharper.map(|gain| gain >= HELPS), "revision": applied.stamp.revision}))
        })
    }

    /// Draws what points select in a clip's picture, or marks the object there as one edit of the run and follows it.
    fn mark_object(&self, args: MarkObject, state: &SessionState) -> Result<Value> {
        use nuzky_engine::model::Cutout;
        use nuzky_engine::object::{cutout_of, near_us, only, report, with_mark};
        use nuzky_vision::object::{clip_of, look, mark_at, prepare_file};
        let project = self.media_project(&state.project);
        let (clip, asset) = clip_of(&project, &args.clip_id).context("INVALID_ARGUMENTS")?;
        ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
        ensure!(
            clip.contains(args.at_us),
            "INVALID_RANGE: the clip shows from {} to {} us",
            clip.start_us,
            clip.end_us()
        );
        let run_id = match (&args.run_id, args.dry_run) {
            (_, true) => None,
            (Some(run_id), false) => {
                owns_run(state, run_id)?;
                Some(run_id.clone())
            }
            (None, false) => anyhow::bail!("INVALID_ARGUMENTS: pass run_id, or dry_run to only see the selection"),
        };
        vision_models::check(nuzky_vision::models::OBJECT, &self.object_refused)?;
        let refused = self.object_refused.clone();
        let host = Arc::downgrade(&self.host);
        let cache = self.host.cache_dir.clone();
        let there = state.same_timeline();
        let on = state.project.open_timeline().0.to_owned();
        self.start_job(state, "object", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::OBJECT, &refused, &cancel, &progress)?;
            let models = nuzky_analysis::models_dir();
            let (clip, asset) = clip_of(&project, &args.clip_id)?;
            progress.set("selecting", None);
            let mark = mark_at((clip, asset), args.at_us, (&args.object, &args.not_object), &cache)?;
            let mut result = json!({"clip_id": args.clip_id, "at_us": args.at_us});
            if !mark.add.is_empty() {
                let seen = look(asset, &mark, &models, &cancel);
                // Following it, or nobody, keeps the model.
                nuzky_vision::object::stop_looking();
                let seen = seen?;
                result["selection_path"] = json!(media::selection(asset, &seen, mark.at_us, &cache)?);
                result["share"] = json!(crate::enhance::hundredths(seen.share));
                result["sure"] = json!(seen.sure);
            }
            let Some(run_id) = run_id else { return Ok(result) };
            check_cancel(&cancel)?;
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            // Marked meanwhile elsewhere, as by the user, the clip keeps those marks.
            let now = host.session.state_on(&on)?.project;
            let (now, _) = clip_of(&now, &args.clip_id)?;
            let mut cutout = with_mark(cutout_of(now), mark, near_us(asset));
            if let (Cutout::Object { remove, .. }, Some(mode)) = (&mut cutout, args.mode) {
                *remove = mode == CutoutMode::Remove;
            }
            ensure!(cutout.valid(), "NO_OBJECT: mark the object in one frame before saying where it is gone");
            let edit = json!({"type": "updateClip", "clipId": args.clip_id, "cutout": cutout});
            let edit = vec![serde_json::from_value(edit)?];
            let applied = host.session.apply_edits(&run_id, &new_id(), edit, there)?;
            result["revision"] = json!(applied.stamp.revision);
            let after = host.session.state_on(&on)?.project;
            for (asset, tracks) in nuzky_engine::object::missing(&cache, &only(&after, &args.clip_id)) {
                prepare_file(&asset, &tracks, &cache, &models, &cancel, &mut |p| progress.set("following", Some(p)))?;
            }
            let (clip, _) = clip_of(&after, &args.clip_id)?;
            let report = report(&cache, &after, clip).unwrap_or_default();
            (result["unsure_us"], result["not_seen_us"]) = (json!(report.unsure), json!(report.gone));
            Ok(result)
        })
    }

    /// Dubs the open timeline into another language and adds the timeline that plays the dub, as one edit of the run.
    fn dub_video(&self, args: DubVideo, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request = dub::Request {
            to: args.language,
            same_voice: args.same_voice,
            also: args.also.clone().unwrap_or_default(),
        };
        dub::language_name(&request.to)?;
        let (cache, transcripts) = (self.host.cache_dir.clone(), self.host.transcripts.clone());
        let media = self.media_project(&state.project);
        let plan = dub::plan(&media, &transcripts)?;
        let unknown: Vec<String> = plan.unknown.iter().map(|(id, name)| format!("{name} ({id})")).collect();
        ensure!(
            unknown.is_empty() || args.also.is_some(),
            "SONG_OR_SPEECH: Only the user knows whether these are songs, which stay, or somebody speaking: {}. Call again with also: the ids of those where somebody speaks, or [].",
            unknown.join(", ")
        );
        ensure!(
            request.also.iter().all(|id| plan.unknown.iter().any(|(file, _)| file == id)),
            "INVALID_ARGUMENTS: also takes ids of these files: {}",
            unknown.join(", ")
        );
        dub::Speech::of(&media, &transcripts, &request)?;
        crate::sounds::ask_before(crate::sounds::MakerName::ElevenLabs, plan.price, args.price_agreed == Some(true))?;
        let host = Arc::downgrade(&self.host);
        let (project_dir, run_id) = (self.project_dir.clone(), args.run_id);
        let on = state.project.open_timeline().0.to_owned();
        self.start_job(state, "dub", move |cancel, progress| {
            let speech = dub::Speech::of(&media, &transcripts, &request)?;
            let from = speech.language(&transcripts);
            let dubbed = dub::make(&speech, from.as_deref(), &request, &cache, &cancel, &mut |part, _| {
                progress.set("dubbing", (part > 0.0).then_some(part));
            })?;
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let asset = dub::keep(&dubbed, &request, &transcripts)?;
            let mut name = String::new();
            let applied = read_aloud::with_newest(&host.session, &on, |state| {
                let now = with_full_paths(&state.project, &project_dir);
                let stores = (&transcripts, cache.as_path());
                let edits;
                (edits, name) = dub::edits(&speech, (&state.project, &now), &asset, &request, stores, &cancel)?;
                host.session.apply_edits(&run_id, &new_id(), edits, state.unchanged())
            })
            .inspect_err(|_| drop(std::fs::remove_file(&asset.path)))?;
            let timeline = dub::timeline_called(&host.session.state_on(&on)?.project, &name);
            let mut done = json!({"timeline_id": timeline, "name": name, "revision": applied.stamp.revision});
            if request.same_voice && dubbed.replaced {
                done["voice_replaced"] =
                    json!("ElevenLabs did not allow a copy of a voice, so another one speaks. Tell the user.");
            }
            Ok(done)
        })
    }

    /// Reads text aloud and puts it on the timeline, or in the place of speech there, as one edit of the run.
    fn add_speech(&self, args: AddSpeech, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let place = match (&args.clip_id, args.start_us) {
            (Some(_), Some(_)) => {
                anyhow::bail!("INVALID_ARGUMENTS: speech with clip_id keeps its place; leave out start_us")
            }
            (Some(id), None) => read_aloud::Place::Instead(id.clone()),
            (None, start) => read_aloud::Place::At(start.unwrap_or(0)),
        };
        let before = args.clip_id.as_deref().map(|id| {
            read_aloud::spoken(&state.project, id).with_context(|| {
                format!("NOT_READ_ALOUD: clip {id} is not in the project or was not read aloud from text")
            })
        });
        let voice = match (&args.voice, before.transpose()?) {
            (Some(id), _) => read_aloud::voice(id)?,
            (None, Some((.., speech))) => read_aloud::voice(&speech.voice)?,
            (None, None) => anyhow::bail!("INVALID_ARGUMENTS: new speech needs a voice. {}", read_aloud::choice()),
        };
        read_aloud::check_text(&args.text, &voice)?;
        read_aloud::require_here(&voice)?;
        read_aloud::check_price(&args.text, &voice, args.price_agreed == Some(true))?;
        read_aloud::check_captions(&state.project, &place, args.captions, &voice)?;
        ensure!(
            !voice.is_own() || read_aloud::left(&voice) == 0,
            "VOICE_NOT_DOWNLOADED: {} is the user's own voice and the model it speaks with was removed. Ask them to pick it in Voiceover › Read aloud, which downloads the model again, or use another voice.",
            voice.name
        );
        vision_models::check(&read_aloud::files(&voice), &self.voice_refused)?;
        let refused = self.voice_refused.clone();
        let host = Arc::downgrade(&self.host);
        let (text, captions) = (args.text, args.captions);
        let (cache, transcripts) = (self.host.cache_dir.clone(), self.host.transcripts.clone());
        let (project_dir, run_id) = (self.project_dir.clone(), args.run_id.clone());
        let on = state.project.open_timeline().0.to_owned();
        self.start_job(state, "speech", move |cancel, progress| {
            vision_models::ensure(&read_aloud::files(&voice), &refused, &cancel, &progress)?;
            let made = read_aloud::make(&text, &voice, &cache, &cancel, &mut |now| match now {
                read_aloud::Reading::Waiting => progress.set("waiting_for_another_voice", None),
                read_aloud::Reading::At(part) => progress.set("reading_aloud", Some(part)),
            })?;
            let host = host.upgrade().context("APP_CLOSED: project is closed")?;
            let asset = read_aloud::keep(&made, &text, &voice, &transcripts)?;
            let applied = read_aloud::with_newest(&host.session, &on, |state| {
                let media = with_full_paths(&state.project, &project_dir);
                let stores = (&transcripts, cache.as_path());
                let edits = read_aloud::plan(&state.project, &media, &asset, &place, captions, stores, &cancel)?;
                let expect = state.unchanged();
                host.session.apply_edits(&run_id, &new_id(), edits, expect)
            })
            .inspect_err(|_| drop(std::fs::remove_file(&asset.path)))?;
            let mut answer = read_aloud::answer(&host.session.state_on(&on)?.project, &asset, &transcripts)?;
            answer["revision"] = json!(applied.stamp.revision);
            Ok(answer)
        })
    }

    /// Masks the subject of one timeline frame as a job and keeps the mask in the cache.
    fn segment_subject(&self, args: SegmentSubject, state: &SessionState) -> Result<Value> {
        let project = self.media_project(&state.project);
        let (t, image) = match (args.time_us, args.format) {
            (Some(t), None) => (t, None),
            (None, Some(format)) => {
                let cover = thumbnail(&project, format)?;
                (cover.time_us, cover.image.clone())
            }
            _ => anyhow::bail!("INVALID_ARGUMENTS: pass time_us or format, not both"),
        };
        match image.as_deref().and_then(|id| project.asset(id)) {
            Some(image) => ensure!(Path::new(&image.path).is_file(), "MEDIA_MISSING: {}", image.path),
            None => {
                let (start, end) = activity::timeline_range(&project, None)?;
                ensure!((start..end).contains(&t), "INVALID_RANGE: time_us must be inside 0..{end}");
                media::check_media(&project)?;
            }
        }
        let models = nuzky_analysis::models_dir();
        vision_models::check(nuzky_vision::models::MASK, &self.vision_refused)?;
        let cache = self.host.cache_dir.clone();
        let refused = self.vision_refused.clone();
        self.start_job(state, "segment", move |cancel, progress| {
            vision_models::ensure(nuzky_vision::models::MASK, &refused, &cancel, &progress)?;
            let mut phases = |phase| progress.set(mask_phase(phase), None);
            let mask = match &image {
                Some(id) => {
                    phases(nuzky_vision::mask::Phase::Rendering);
                    let still = Renderer::new().context("Starting frame renderer")?.still(&project, id)?;
                    let rgba = std::sync::Arc::unwrap_or_clone(still.data);
                    nuzky_vision::segment_picture(
                        rgba,
                        (still.width, still.height),
                        &models,
                        &cache,
                        &cancel,
                        &mut phases,
                    )?
                }
                None => {
                    let around = nuzky_engine::enhance::around(&project, t);
                    vision_models::prepare_mattes(&around, &cache, &refused, &cancel, &progress)?;
                    nuzky_vision::segment_subject(&project, t, &models, &cache, &cancel, &mut phases)?
                }
            };
            Ok(json!({"time_us": t, "image": image, "mask_path": mask.path, "width": mask.width, "height": mask.height,
                "subject_box": mask.subject_box, "subject_share": mask.subject_share, "person": mask.person,
                "cached": mask.cached}))
        })
    }

    /// Without the app nothing prepares the sound of files whose words were stored earlier, and
    /// decoding a whole file inside a tool call could not be stopped, so it becomes a job.
    fn prepare_sound(&self, project: &Project, state: &SessionState, tool: &str) -> Result<()> {
        let heard = transcript::heard_assets(project);
        self.prepare_assets(project.assets.iter().filter(|a| heard.contains(&a.id)).cloned().collect(), state, tool)
    }

    /// Prepares the sound of those `assets` that have sound and no prepared sound yet, as one job.
    fn prepare_assets(&self, assets: Vec<nuzky_engine::model::Asset>, state: &SessionState, tool: &str) -> Result<()> {
        let cache = self.host.cache_dir.clone();
        let missing: Vec<_> = assets
            .into_iter()
            .filter(|a| nuzky_engine::audio::has_audio(a) && !nuzky_engine::audio::pcm_path(&cache, a).exists())
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let names = missing.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        let job = self.start_job(state, "analysis", move |cancel, progress| {
            for (i, asset) in missing.iter().enumerate() {
                progress.set("preparing_audio", Some(i as f32 / missing.len() as f32));
                nuzky_engine::audio::ensure_pcm(&cache, asset, |_| check_cancel(&cancel))?;
            }
            Ok(json!({"prepared": missing.iter().map(|a| &a.id).collect::<Vec<_>>()}))
        })?;
        let id = job["job_id"].as_str().unwrap_or_default();
        // Most files are ready within a second or two, while an answer that says to wait costs an agent two more requests.
        let within = self.answer_within.unwrap_or(std::time::Duration::from_secs(10));
        if self.host.jobs.wait_for(&self.client.id, id, within, &self.closed)?["status"] == "done" {
            return Ok(());
        }
        anyhow::bail!(
            "AUDIO_NOT_READY: preparing the sound of {names} as job {id}; wait with job action wait until done, then call {tool} again"
        )
    }

    fn transcribe(&self, args: Transcribe, state: &SessionState) -> Result<Value> {
        let project = self.media_project(&state.project);
        let mut assets = Vec::new();
        let mut skipped = Vec::new();
        if let Some(ids) = args.asset_ids.clone() {
            for id in ids {
                let asset = project.asset(&id).with_context(|| format!("UNKNOWN_ASSET: {id}"))?;
                if !assets.iter().any(|a: &nuzky_engine::model::Asset| a.id == id) {
                    assets.push(asset.clone());
                }
            }
        } else {
            let heard = transcript::heard_assets(&project);
            for asset in project.assets.iter().filter(|a| heard.contains(&a.id)) {
                match self.host.transcripts.get(asset) {
                    Ok(Some(_)) => {}
                    Ok(None) => assets.push(asset.clone()),
                    Err(error) => skipped.push(json!({"asset_id": asset.id, "error": format!("{error:#}")})),
                }
            }
        }
        if args.model.as_deref().map_or_else(online_speech::on, |model| model == online_speech::MODEL) {
            return self.transcribe_online(assets, skipped, args, state);
        }
        let ask = args.model.is_none().then(transcript::ask_for_model).flatten();
        let speech = self.phone.as_ref().map(|phone| phone.speech);
        let chosen = || speech.map_or_else(crate::speech_models::picked_language, |speech| Some(speech().language));
        let chosen = chosen().unwrap_or_else(|| "auto".into());
        let spoken = args.language.clone().unwrap_or_else(|| chosen.clone());
        if args.model.is_none() {
            crate::speech_models::check_memory(&spoken)?;
        }
        let (heard, other) = (spoken.clone(), args.language.as_ref().is_some_and(|language| *language != chosen));
        let installed = move || {
            let likely = crate::speech_models::likely(&heard);
            let here = |model: &str| transcript::models(model).is_ok() && !crate::speech_models::poor(model, likely);
            // What the user picked counts for the language they chose it in.
            let chosen = speech.map(|speech| speech()).filter(|speech| speech.picked && !other || here(&speech.model));
            chosen.map_or_else(|| transcript::best_model(Some(&heard)).into(), |speech| speech.model)
        };
        let named = args.model.clone();
        let mut name = args.model.unwrap_or_else(&installed);
        let (mut model_paths, mut asking) = (None, None);
        if !assets.is_empty() {
            match (transcript::models(&name), ask) {
                (Ok(paths), _) => model_paths = Some(paths),
                // The app asks the user inside the job, so the agent waits for the answer instead of retrying.
                (Err(error), Some(ask)) if error.to_string().starts_with("MODEL_MISSING") => {
                    if let Some(reason) = self.model_refused.lock().unwrap().clone() {
                        anyhow::bail!(reason);
                    }
                    asking = Some(ask);
                }
                (Err(error), _) => return Err(error),
            }
        }
        let refused = self.model_refused.clone();
        // The user's choice takes a transcript already there only from a wrong language to that of the speech, as in the app.
        let (asked, again) = (args.language, args.again);
        let language_for = move |stored: Option<&nuzky_session::transcripts::Record>| match (&asked, stored) {
            (Some(language), _) => language.clone(),
            (None, Some(stored))
                if !again
                    && chosen != "auto"
                    && stored.language != "auto"
                    && stored.mistaken_for() != Some(&chosen) =>
            {
                stored.language.clone()
            }
            _ => chosen.clone(),
        };
        let store = self.host.transcripts.clone();
        let mut unchanged = Vec::new();
        if !args.again && model_paths.is_some() {
            assets.retain(|asset| match store.get(asset) {
                Ok(Some(record))
                    if transcript::same_again(
                        &store,
                        asset,
                        &record,
                        named.as_deref(),
                        &language_for(Some(&record)),
                    ) =>
                {
                    unchanged
                        .push(json!({"asset_id": asset.id, "words": record.words.len(), "language": record.language}));
                    false
                }
                _ => true,
            });
        }
        if assets.is_empty() && !unchanged.is_empty() {
            return Ok(json!({"status": "done", "unchanged": unchanged, "note": transcript::SAME_AGAIN}));
        }
        let cache = self.host.cache_dir.clone();
        self.start_job(state, "transcription", move |cancel, progress| {
            if let Some(ask) = asking.take() {
                if let Err(error) = ask(&spoken, &|| transcript::models(&installed()).is_ok(), &cancel, &progress) {
                    // Declined, stopped or failed: this agent's next call says so at once instead of asking again.
                    if error.to_string().starts_with("MODEL_") {
                        *refused.lock().unwrap() = Some(format!("{error:#}"));
                    }
                    return Err(error);
                }
                name = installed();
                model_paths = Some(transcript::models(&name)?);
            }
            let mut recognised = Vec::new();
            let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
            let mut done = 0.0;
            let mut recognised_files = std::collections::HashSet::new();
            for asset in assets {
                check_cancel(&cancel)?;
                let weight = asset.duration_us.max(1) as f64;
                let fraction = |part: f32| Some(((done + weight * f64::from(part)) / total) as f32);
                progress.set("transcribing", fraction(0.0));
                let fingerprint = store.fingerprint(&asset)?;
                if !recognised_files.insert(fingerprint.clone()) {
                    recognised.push(json!({"asset_id":asset.id,"reused":true}));
                    done += weight;
                    continue;
                }
                let models = model_paths.as_ref().context("MODEL_MISSING: transcription model")?;
                let stage = |stage: transcript::Stage| match stage {
                    transcript::Stage::Waiting => progress.set("waiting_for_other_transcription", fraction(0.0)),
                    transcript::Stage::Recognising(part) => progress.set("transcribing", fraction(part * 0.5)),
                    transcript::Stage::Heard(_) => {}
                    transcript::Stage::DownloadingAligner(_) => {
                        progress.set("downloading_word_timing_model", fraction(0.5))
                    }
                    transcript::Stage::Aligning(part) => {
                        progress.set("measuring_word_times", fraction(0.5 + part * 0.5))
                    }
                };
                let timing = speech.map_or(transcript::Timing::Download, |speech| speech().timing);
                let language = language_for(store.get(&asset).ok().flatten().as_ref());
                let any_model = named.is_some();
                let record = transcript::recognise(
                    &store, &asset, &cache, &name, models, &language, any_model, timing, &cancel, stage,
                )?;
                done += weight;
                let mut said = json!({
                    "asset_id": asset.id,
                    "words": record.words.len(),
                    "language": record.language,
                    "word_times": if record.alignment.is_some() { "measured" } else { "estimated" },
                });
                if let Some(spoken) = record.mistaken_for() {
                    said["sounds_like"] = json!(spoken);
                }
                recognised.push(said);
            }
            let mut result = json!({"assets":recognised,"skipped":skipped});
            if !unchanged.is_empty() {
                result["unchanged"] = json!(unchanged);
                result["note"] = json!(transcript::SAME_AGAIN);
            }
            Ok(result)
        })
    }

    /// Recognises `assets` on the user's ElevenLabs account, once they agreed to what this costs; what was paid for before
    /// needs no agreement.
    fn transcribe_online(
        &self,
        mut assets: Vec<nuzky_engine::model::Asset>,
        mut skipped: Vec<Value>,
        args: Transcribe,
        state: &SessionState,
    ) -> Result<Value> {
        let chosen = || match &self.phone {
            Some(phone) => Some((phone.speech)().language),
            None => crate::speech_models::picked_language(),
        };
        let named = args.language.clone();
        let stays = |record: &nuzky_session::transcripts::Record| {
            args.model.is_none()
                && !args.again
                && named.as_ref().is_none_or(|language| *language == record.language || language == "auto")
        };
        let language = args.language.or_else(chosen).unwrap_or_else(|| "auto".into());
        nuzky_analysis::check_language(&language)?;
        ensure!(
            crate::elevenlabs::connected(),
            "ELEVENLABS_NOT_CONNECTED: The user connects ElevenLabs in Settings, AI, or you name a model of list_speech_models."
        );
        assets.retain(|asset| {
            let own = nuzky_engine::speech::speaks(asset) && asset.speech.is_none();
            if !own {
                skipped.push(json!({"asset_id": asset.id, "error": "NOT_A_RECORDING: library music, effects and text read aloud are never sent to be transcribed."}));
            }
            own
        });
        let store = self.host.transcripts.clone();
        let mut unchanged = Vec::new();
        assets.retain(|asset| match store.get(asset) {
            Ok(Some(record)) if online_speech::made(&record, &language) || stays(&record) => {
                unchanged.push(json!({"asset_id": asset.id, "words": record.words.len(), "language": record.language}));
                false
            }
            _ => true,
        });
        if assets.is_empty() && !unchanged.is_empty() {
            return Ok(json!({"status": "done", "unchanged": unchanged, "note": transcript::SAME_AGAIN}));
        }
        let cost = online_speech::cost(&store, &assets, &language);
        ensure!(
            args.price_agreed == Some(true) || cost.duration_us == 0,
            "PRICE_UNCONFIRMED: ElevenLabs would get {:.1} minutes of the sound of the user's files and charge them {}. Say so, ask with suggest_options, and only when they agree call again with the same arguments and price_agreed true. To recognise it on this device, name a model of list_speech_models instead.",
            cost.duration_us as f64 / 60e6,
            online_speech::about(cost.price)
        );
        let cache = self.host.cache_dir.clone();
        self.start_job(state, "transcription", move |cancel, progress| {
            let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
            let (mut recognised, mut done) = (Vec::new(), 0.0);
            for asset in assets {
                let weight = asset.duration_us.max(1) as f64;
                let fraction = |part: f32| Some(((done + weight * f64::from(part)) / total) as f32);
                let record =
                    online_speech::recognise(&store, &asset, &cache, &language, &cancel, &mut |stage| match stage {
                        online_speech::Stage::Preparing(part) => progress.set("preparing_audio", fraction(part * 0.3)),
                        online_speech::Stage::Sending(part) => progress.set("sending", fraction(0.3 + part * 0.4)),
                        online_speech::Stage::Waiting => progress.set("transcribing", fraction(0.7)),
                    })?;
                done += weight;
                recognised.push(json!({
                    "asset_id": asset.id, "words": record.words.len(), "language": record.language, "word_times": "measured",
                }));
            }
            let mut result = json!({"assets": recognised, "skipped": skipped});
            if !unchanged.is_empty() {
                result["unchanged"] = json!(unchanged);
            }
            Ok(result)
        })
    }

    /// Measures a finished video as a template, as a job: only numbers about how it is edited are kept.
    fn measure_template(&self, args: MeasureTemplate, state: &SessionState) -> Result<Value> {
        let given = [args.path.is_some(), args.asset_id.is_some(), args.link.is_some()];
        ensure!(given.iter().filter(|g| **g).count() == 1, "INVALID_ARGUMENTS: give one of path, asset_id or link");
        ensure!(
            args.rights_confirmed.is_none() || args.link.is_some(),
            "INVALID_ARGUMENTS: rights_confirmed goes only with a link"
        );
        if args.rights_confirmed == Some(true) {
            crate::sounds::confirm_youtube_rights()?;
        }
        let source = match (args.path, args.asset_id) {
            (Some(path), _) => {
                let path = PathBuf::from(path);
                ensure!(path.is_absolute(), "INVALID_ARGUMENTS: path must be absolute");
                Some((path, None))
            }
            (_, Some(id)) => {
                let project = self.media_project(&state.project);
                let asset = project.asset(&id).with_context(|| format!("UNKNOWN_ASSET: {id}"))?;
                Some((PathBuf::from(&asset.path), Some(asset.name.clone())))
            }
            _ => None,
        };
        let link = args.link;
        let cache = self.host.cache_dir.clone();
        let speech = self.phone.as_ref().map(|phone| phone.speech);
        let job = self.host.start_job(&self.client.id, None, "template", state.stamp.clone(), move |cancel, progress| {
            let chosen = || speech.map_or_else(crate::speech_models::picked_language, |speech| Some(speech().language));
            let spoken = chosen().unwrap_or_else(|| "auto".into());
            crate::speech_models::check_memory(&spoken)?;
            let picked = || speech.map(|speech| speech()).filter(|speech| speech.picked).map(|speech| speech.model);
            let wanted = || picked().unwrap_or_else(|| transcript::best_model(Some(&spoken)).into());
            let installed = || transcript::models(&wanted()).is_ok();
            if let (false, Some(ask)) = (installed(), transcript::ask_for_model()) {
                ask(&spoken, &installed, &cancel, &progress)?;
            }
            let (path, name, fetched) = match (source, link) {
                (Some((path, name)), _) => (path, name, false),
                (None, Some(link)) => {
                    progress.set("downloading", Some(0.0));
                    let (path, title) = crate::style::fetch_link(&link, &cache, &cancel, |part| {
                        progress.set("downloading", Some(part))
                    })?;
                    (path, Some(title), true)
                }
                (None, None) => anyhow::bail!("INVALID_ARGUMENTS: give one of path, asset_id or link"),
            };
            let mut hearing = crate::style::Hearing::of(&spoken);
            if let Some(speech) = speech.map(|speech| speech()) {
                hearing.timing = speech.timing;
                if transcript::models(&speech.model).is_ok() {
                    hearing.model = speech.model;
                }
            }
            let measured = crate::style::measure(
                &path,
                name.as_deref(),
                &hearing,
                &cache,
                &cancel,
                |stage| match stage {
                    transcript::Stage::Waiting => progress.set("waiting_for_other_transcription", None),
                    transcript::Stage::Heard(_) => {}
                    _ => progress.set("recognising_speech", None),
                },
                &mut |part| progress.set("reading_the_picture", Some(part)),
            );
            if fetched {
                std::fs::remove_file(&path).ok();
            }
            Ok(json!({"template": measured?, "next": "Show the user what it learned: each rule's summary and what was not measured. Then use_template with this job_id: target project to cut only this project like it, or target style to put it into the creator's style for every video once they agreed. leave_out names rules the user turned off."}))
        })?;
        // Answered at once, it still names its job, which use_template takes.
        let mut answer = self.answer_job(&job)?;
        if answer.get("template").is_some() {
            answer["job_id"] = job["job_id"].clone();
        }
        Ok(answer)
    }

    /// Uses a template: a saved one, or what `measure_template` learned from a finished video.
    fn use_template(&self, args: UseTemplate, state: &SessionState) -> Result<Value> {
        let Some(job_id) = args.job_id.clone() else { return self.use_saved_template(args, state) };
        ensure!(
            args.template.is_none() && args.shots.is_none() && args.on_beat.is_none(),
            "INVALID_ARGUMENTS: job_id goes with target and leave_out; template, shots and on_beat are for a saved template"
        );
        let target = args.target.context("INVALID_ARGUMENTS: job_id needs target, project or style")?;
        let job = self.host.jobs.get(&job_id, false)?;
        ensure!(job["kind"] == "template", "INVALID_ARGUMENTS: job {job_id} did not measure a template");
        ensure!(
            job["status"] == "done",
            "TEMPLATE_NOT_READY: the template is {}; wait for the job with job action wait",
            job["status"].as_str().unwrap_or("not measured")
        );
        let template: nuzky_analysis::style::Template = serde_json::from_value(job["result"]["template"].clone())
            .context("TEMPLATE_NOT_READY: the job holds no template")?;
        let unknown: Vec<&str> = args
            .leave_out
            .iter()
            .filter(|title| !template.rules.iter().any(|r| &r.title == *title))
            .map(String::as_str)
            .collect();
        ensure!(unknown.is_empty(), "INVALID_ARGUMENTS: the template has no rule {}", unknown.join(", "));
        match target {
            TemplateTarget::Project => {
                let run_id = args.run_id.context("INVALID_ARGUMENTS: target project needs run_id")?;
                owns_run(state, &run_id)?;
                let kept = crate::style::project_template(&template, &args.leave_out)?;
                let rules = kept.summaries.clone();
                let request_id = args.request_id.unwrap_or_else(new_id);
                let edit = EditCmd::SetTemplate { template: Some(kept) };
                let mut result = serde_json::to_value(self.host.session.apply_edits(
                    &run_id,
                    &request_id,
                    vec![edit],
                    Expect::default(),
                )?)?;
                result["template"] = json!({"name": template.name, "rules": rules});
                Ok(result)
            }
            TemplateTarget::Style => {
                ensure!(args.run_id.is_none(), "INVALID_ARGUMENTS: the style needs no run_id");
                if let Whose::Team(team) = self.whose_style(&state.project)? {
                    let project = &state.project.name;
                    let proposal = crate::team_style::add_template(&team, project, &template, &args.leave_out)?;
                    return Ok(crate::team_style::told(&team, &proposal));
                }
                let store = crate::style::Store::personal();
                let view = store.add_template(&template, &args.leave_out, "AI: ", None)?;
                self.knows_own_style(&store, &view)
            }
        }
    }

    /// Puts a saved template in place of the timeline, moves its cuts to the beat of its song and puts footage in its
    /// empty shots, all as one edit of the run. Without a template, the empty shots the project has now.
    fn use_saved_template(&self, args: UseTemplate, state: &SessionState) -> Result<Value> {
        ensure!(
            args.leave_out.is_empty() && args.target.is_none(),
            "INVALID_ARGUMENTS: leave_out and target go with job_id"
        );
        let run_id = args.run_id.clone().context("INVALID_ARGUMENTS: run_id is required")?;
        owns_run(state, &run_id)?;
        let shots = args.shots.clone().unwrap_or_default();
        ensure!(
            args.template.is_some() || !shots.is_empty(),
            "INVALID_ARGUMENTS: give template, a saved one's name, or shots for the empty shots of this project, or job_id"
        );
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (run_id.clone(), request_id.clone());
        let arguments = json!({"use_template": {"template": args.template, "shots": shots, "on_beat": args.on_beat}});
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &run_id);
        if let Some(prepared) = requests.get(&key) {
            ensure!(prepared.arguments == arguments, "REQUEST_CONFLICT: request_id was used with different arguments");
            return self.apply_transcript_edit(&run_id, &request_id, prepared);
        }
        let mut project = state.project.clone();
        let mut edits = Vec::new();
        let mut apply = |project: &mut Project, edit: EditCmd| -> Result<()> {
            project.apply(edit.clone()).map_err(|e| anyhow!("EDIT_REJECTED: {e:#}"))?;
            edits.push(edit);
            Ok(())
        };
        let mut answer = json!({});
        if let Some(which) = &args.template {
            let stopped = || self.closed.load(Ordering::Acquire) || self.host.session.check_run(&run_id).is_err();
            let whose = Whose::of(&state.project);
            let (name, timeline, missing) =
                team_things::template_timeline(&whose, which, &self.host.cache_dir, stopped)?;
            apply(&mut project, EditCmd::UseTemplate { timeline: Box::new(timeline) })?;
            answer["template"] = json!(name);
            answer["missing"] = json!(missing);
        }
        let empty: Vec<String> = project.empty_shots().iter().map(|c| c.id.clone()).collect();
        ensure!(!empty.is_empty(), "NO_SHOTS: this project has no empty shots; give template");
        // The shots still hold a picture here, which can be any length, so every cut can go to its beat.
        if args.on_beat != Some(false) {
            let mut resolved = self.media_project(&project);
            let stopped = || self.closed.load(Ordering::Acquire) || self.host.session.check_run(&run_id).is_err();
            let (cuts, song) = crate::templates::to_beat(&mut resolved, &self.host.cache_dir, stopped)?;
            for edit in cuts {
                apply(&mut project, edit)?;
            }
            answer["music"] = json!(song);
        }
        let mut open: Vec<Option<&String>> = empty.iter().map(Some).collect();
        for fill in &shots {
            let at = match fill.shot {
                Some(n) => n.checked_sub(1).filter(|&i| i < open.len()).with_context(|| {
                    format!("INVALID_ARGUMENTS: shot {n} is not one of the {} empty shots, counted from 1", open.len())
                })?,
                None => open.iter().position(Option::is_some).with_context(|| {
                    format!("TOO_MANY_SHOTS: there are {} empty shots and {} were given", empty.len(), shots.len())
                })?,
            };
            let clip_id =
                open[at].take().with_context(|| format!("INVALID_ARGUMENTS: shot {} is given twice", at + 1))?;
            apply(
                &mut project,
                EditCmd::ReplaceClip {
                    clip_id: clip_id.clone(),
                    asset_id: fill.asset_id.clone(),
                    source_in_us: fill.source_in_us,
                },
            )
            .with_context(|| format!("shot {}", at + 1))?;
        }
        nuzky_session::validate(&project)?;
        let clips: Vec<Value> = empty
            .iter()
            .enumerate()
            .filter_map(|(i, id)| {
                let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| &c.id == id)?;
                let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { return None };
                let asset = project.asset(asset_id)?;
                let mut shot =
                    json!({"shot": i + 1, "clip_id": id, "start_us": clip.start_us, "duration_us": clip.duration_us});
                if asset.empty_shot {
                    shot["empty"] = json!(asset.name);
                } else {
                    (shot["asset_id"], shot["source_in_us"], shot["speed"]) =
                        (json!(asset_id), json!(source_in_us), json!(speed));
                }
                Some(shot)
            })
            .collect();
        let left = open.iter().flatten().count();
        answer["shots"] = json!(clips);
        answer["empty_shots"] = json!(left);
        if left > 0 {
            answer["next"] = json!(
                "Fill the rest with use_template(shots) without template, or tell the user which shots are still empty; a video with empty shots does not export."
            );
        }
        let prepared = requests.entry(key).or_insert(PreparedTranscriptEdit {
            arguments,
            edits,
            expect: state.unchanged(),
            response: answer,
        });
        self.apply_transcript_edit(&run_id, &request_id, prepared)
    }

    fn find_broll(&self, args: FindBroll, state: &SessionState) -> Result<Value> {
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        if args.words.is_some() {
            let key = args
                .transcript_key
                .as_deref()
                .context("INVALID_ARGUMENTS: words need get_transcript's transcript_key")?;
            transcript::check_word_key(&state.project, &derived, key)?;
        }
        let suggestions: Vec<Value> =
            crate::broll::suggest(&state.project, &derived.words, args.words)?.iter().map(findings::broll).collect();
        let recordings: Vec<Value> = crate::broll::recordings(&state.project)
            .into_iter()
            .map(|a| json!({"asset_id": a.id, "name": a.name, "duration_us": a.duration_us}))
            .collect();
        Ok(json!({
            "transcript_key": transcript::word_key(&state.project, &derived.words),
            "recordings": recordings,
            "suggestions": suggestions,
        }))
    }

    fn get_transcript(&self, args: GetTranscript, state: &SessionState) -> Result<Value> {
        let limit = args.limit.unwrap_or(100);
        ensure!((1..=500).contains(&limit), "INVALID_ARGUMENTS: limit is 1 to 500");
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        let key = transcript::word_key(&state.project, &derived.words);
        let sped = transcript::sped_pauses(&self.media_project(&state.project), &derived);
        let every_word = !matches!(args.detail, Some(TranscriptDetail::Sentences));
        let mut sentences = transcript::read_sentences(&derived, &sped, args.range_us, every_word)?;
        let project = self.media_project(&state.project);
        let map = args.cursor.is_none().then(|| {
            video_map::answer(&self.host, &self.client.id, &project, state, &derived, args.range_us, &self.closed)
        });
        let map = map.flatten();
        let room = MAX_TRANSCRIPT_CHARS - map.as_ref().map_or(0, String::len).min(MAX_TRANSCRIPT_CHARS / 2);
        let from = match &args.cursor {
            Some(cursor) => {
                let (word, cursor_key) = cursor
                    .split_once('.')
                    .and_then(|(word, key)| word.parse::<usize>().ok().map(|word| (word, key)))
                    .context("INVALID_ARGUMENTS: cursor is not a next_cursor from get_transcript")?;
                ensure!(
                    cursor_key == key,
                    "SPEECH_CHANGED: the transcript changed since this cursor; start again without cursor"
                );
                word
            }
            None => 0,
        };
        sentences.retain(|s| s.from >= from);
        let (mut fits, mut size) = (0, 0);
        for sentence in &sentences {
            size += json!(sentence.text).to_string().len() + 1;
            if fits > 0 && size > room {
                break;
            }
            fits += 1;
        }
        let paged = args.limit.is_some() || args.cursor.is_some();
        let count = if paged { fits.min(limit) } else { fits };
        let next = sentences.get(count).map(|s| format!("{}.{key}", s.from));
        // A cut belongs to the page of the sentence after it.
        let page = (
            sentences.first().filter(|_| args.cursor.is_some()).map_or(i64::MIN, |s| s.start_us),
            sentences.get(count).map_or(i64::MAX, |s| s.start_us),
        );
        sentences.truncate(count);
        let unavailable: Vec<_> = derived
            .unavailable
            .iter()
            .map(|u| json!({"asset_id": u.asset_id, "kind": u.kind, "reason": u.reason}))
            .collect();
        let mut result =
            json!({"untranscribed": derived.untranscribed, "unavailable": unavailable, "next_cursor": next});
        let said: Vec<_> = sentences.into_iter().map(|s| s.text).collect();
        result[if every_word { "words" } else { "sentences" }] = json!(said);
        result["transcript_key"] = json!(key);
        let (pauses, cuts): (Vec<_>, Vec<_>) = transcript::cut_views(&state.project, &derived)
            .into_iter()
            .filter(|c| args.range_us.is_none_or(|[a, b]| a <= c.at_us && c.at_us <= b))
            .filter(|c| page.0 <= c.at_us && c.at_us < page.1)
            .partition(|c| c.kind == CutKind::Pause && c.words.is_empty() && !args.cut_pauses);
        if !pauses.is_empty() {
            result["cut_pauses"] = json!(pauses.len());
        }
        let cuts: Vec<_> = cuts
            .into_iter()
            .map(|c| json!({"id": c.id, "kind": c.kind, "at_us": c.at_us, "duration_us": c.duration_us, "text": nuzky_engine::writing::join(&c.words)}))
            .collect();
        result["cuts"] = json!(cuts);
        result["cut_level"] = json!(crate::cut_level::of(&state.project, &self.project_path)?);
        match crate::glossary::list() {
            Ok(names) => result["names"] = json!(names),
            Err(error) => {
                result["names"] = json!([]);
                result["names_error"] = json!(format!("{error:#}"));
            }
        }
        if let Some(map) = map {
            result["map"] = json!(map);
        }
        notes::transcript(&mut result, from == 0);
        Ok(result)
    }

    fn get_cuts(&self, args: GetCuts, state: &SessionState) -> Result<Value> {
        ensure!(
            args.path.is_none() || args.cursor.is_none(),
            "INVALID_ARGUMENTS: path writes every cut; leave out cursor"
        );
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        let cuts = cuts::list(&state.project, &derived.words, args.clip_ids.as_deref())?;
        let mut result = json!({
            "transcript_key": transcript::word_key(&state.project, &derived.words),
            "count": cuts.len(),
            "untranscribed": derived.untranscribed,
        });
        if let Some(path) = &args.path {
            ensure!(!state.read_only, "READ_ONLY: --allow-write is required to write a file");
            ensure!(
                self.phone.is_none(),
                "INVALID_ARGUMENTS: the user cannot open files on the phone; leave out path and read every page"
            );
            let out = in_folder(&self.project_dir, path);
            ensure!(
                out.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json")),
                "INVALID_ARGUMENTS: the path must end in .json"
            );
            let out = export_file(&out).context("INVALID_ARGUMENTS: nothing can be written at path")?;
            ensure!(
                !out.as_os_str().to_string_lossy().starts_with(&format!("{}.", self.project_path.display())),
                "INVALID_ARGUMENTS: the project's own files keep that name; choose another path"
            );
            let mut file = result.clone();
            file["project"] = json!(state.project.name);
            file["cuts"] = json!(cuts);
            let bytes = serde_json::to_vec_pretty(&file)?;
            write_new(&out, &bytes)?;
            result["path"] = json!(out);
            result["bytes"] = json!(bytes.len());
            return Ok(result);
        }
        let fingerprint = cuts::fingerprint(&cuts);
        let from = match &args.cursor {
            Some(cursor) => {
                let (from, key) = cursor
                    .split_once('.')
                    .and_then(|(from, key)| from.parse::<usize>().ok().filter(|&from| from < cuts.len()).zip(Some(key)))
                    .context("INVALID_ARGUMENTS: cursor is not a next_cursor from get_cuts")?;
                ensure!(
                    key == fingerprint,
                    "CUTS_CHANGED: the timeline or its words changed since this cursor; start again without cursor"
                );
                from
            }
            None => 0,
        };
        let (page, count) = cuts::page(&cuts[from..], MAX_CUTS_CHARS);
        let to = from + count;
        result.as_object_mut().context("The cuts are no object")?.extend(page);
        result["next_cursor"] = json!((to < cuts.len()).then(|| format!("{to}.{fingerprint}")));
        Ok(result)
    }

    fn edit_transcript(&self, args: EditTranscript, state: &SessionState) -> Result<Value> {
        // A dry run plans the cut before a run is open and changes nothing.
        if args.dry_run {
            return Ok(self.prepare_transcript_edit(&args, state, true)?.response);
        }
        let run_id = args.run_id.clone().context("INVALID_ARGUMENTS: run_id is required unless dry_run is true")?;
        owns_run(state, &run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (run_id.clone(), request_id.clone());
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &run_id);
        if let Some(prepared) = requests.get(&key) {
            ensure!(
                prepared.arguments == serde_json::to_value(&args)?,
                "REQUEST_CONFLICT: request_id was used with different transcript arguments"
            );
            return self.apply_transcript_edit(&run_id, &request_id, prepared);
        }
        let prepared = self.prepare_transcript_edit(&args, state, true)?;
        // Retain the original ranges and expectations even if the live edit's save fails.
        let prepared = requests.entry(key).or_insert(prepared);
        self.apply_transcript_edit(&run_id, &request_id, prepared)
    }

    fn apply_transcript_edit(
        &self,
        run_id: &str,
        request_id: &str,
        prepared: &PreparedTranscriptEdit,
    ) -> Result<Value> {
        let applied =
            self.host.session.apply_edits(run_id, request_id, prepared.edits.clone(), prepared.expect.clone())?;
        let mut response = prepared.response.clone();
        response["revision"] = json!(applied.stamp.revision);
        Ok(response)
    }

    /// `foresee` also says how the cuts will look and sound.
    fn prepare_transcript_edit(
        &self,
        args: &EditTranscript,
        state: &SessionState,
        foresee: bool,
    ) -> Result<PreparedTranscriptEdit> {
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        transcript::check_key(&state.project, &derived, &args.transcript_key)?;
        let before = state.project.duration_us();
        let hesitations = match args.delete_hesitations.as_deref() {
            Some(after) if !after.is_empty() => {
                let project = self.media_project(&state.project);
                transcript::pick_hesitations(&transcript::hesitations(&project, &derived, &self.host.cache_dir), after)?
            }
            _ => Vec::new(),
        };
        let mut from = crate::style::Defaults::read(&state.project);
        // What the user asks for, then the step they chose in the Transcript panel, for this project in a team, then the
        // style in its order, then the kind of video.
        let chosen = crate::cut_level::of(&state.project, &self.project_path)?;
        let chosen = (args.pace.is_none()
            && args.shorten_pauses_us.is_none()
            && chosen.source == crate::cut_level::CutLevelSource::Chosen)
            .then_some(chosen);
        let paced = args.pace.map(pacing::cut_at).or(chosen.map(pacing::cut_at_level));
        let pauses = match (args.shorten_pauses_us, paced) {
            (Some(us), _) => transcript::PauseCut::worth_a_cut(us),
            (None, Some((pauses, _))) => pauses,
            (None, None) => {
                pacing::by_meaning(from.pause_us().unwrap_or_else(|| pacing::default_us(&state.project, args.reel)))
            }
        };
        let pause = pauses.keep_us;
        let mut keep_before = args.keep_before_word_us;
        let mut keep_after = args.keep_after_word_us;
        if paced.is_none() {
            keep_before = keep_before.or_else(|| from.keep_before_word_us());
            keep_after = keep_after.or_else(|| from.keep_after_word_us());
        }
        let margins = paced.map_or([transcript::BEFORE_WORD_US, transcript::AFTER_WORD_US], |(_, margins)| margins);
        ensure!(
            keep_before.into_iter().chain(keep_after).all(|us| (0..=1_000_000).contains(&us)),
            "INVALID_ARGUMENTS: keep_before_word_us and keep_after_word_us must be from 0 to 1000000"
        );
        let speed = args.speed_up_pauses;
        ensure!(
            speed.is_none_or(|s| s.is_finite() && s > 1.0 && s <= 10.0),
            "INVALID_ARGUMENTS: speed_up_pauses is more than 1 and at most 10"
        );
        let gone: Vec<_> = hesitations.iter().map(|h| TimeRange { start_us: h.start_us, end_us: h.end_us }).collect();
        let media = self.media_project(&state.project);
        let clear = |ranges: &[TimeRange]| {
            foresight::clear_of_voice(&media, &derived.words, &gone, ranges, &self.host.cache_dir)
        };
        let delete =
            args.delete.as_deref().map(|d| foresight::in_quiet(&media, &derived.words, d, &self.host.cache_dir));
        // Pauses that speed up are left to the second edit; the jump a short cut makes does not apply to them.
        let ranges = transcript::paced_cut(
            &state.project,
            &derived,
            delete.as_deref(),
            args.keep.as_deref(),
            speed.is_none().then_some(pauses),
            &hesitations,
            [keep_before, keep_after],
            margins,
            &|ranges| ranges.iter().zip(clear(&ranges)).filter_map(|(r, cut)| cut.map(|_| *r)).collect(),
        )?;
        let ranges = foresight::settled(&media, &derived.words, &gone, ranges, &self.host.cache_dir);
        let ranges: Vec<_> = clear(&ranges).into_iter().flatten().collect();
        let mut edits = Vec::new();
        let (mut project, mut words, mut cut_ranges) = (state.project.clone(), derived.words.clone(), Vec::new());
        if !ranges.is_empty() || speed.is_none() {
            // Each cut says why it was made, as the retake analysis reads its words, so it can come back by kind.
            let cuts = transcript::cut_kinds(&derived, ranges, &hesitations, &transcript::word_kinds(&derived));
            let cut = transcript::plan_speech_cut(&state.project, &derived, cuts)?;
            edits.push(cut.edit);
            (project, words, cut_ranges) = (cut.preview, cut.words, cut.ranges);
        }
        let mut sped_up = Value::Null;
        if let Some(speed) = speed {
            let derived = derived.on(&project);
            let pauses = transcript::pause_ranges(
                &project,
                &derived,
                transcript::PauseCut { rings_out: true, ..transcript::PauseCut::every(pause) },
                [keep_before, keep_after],
            )?;
            if !pauses.is_empty() {
                let plan = transcript::plan_speed_up(&project, &derived, pauses, speed)?;
                sped_up = json!({"ranges": plan.ranges, "speed": speed, "saved_us": plan.saved_us});
                edits.push(plan.edit);
                project = plan.preview;
                words = nuzky_engine::speech::map_words(&project, &derived.sources);
            }
            ensure!(!edits.is_empty(), "NOTHING_TO_CUT: no deleted words and no pauses over shorten_pauses_us");
        }
        let after = project.duration_us();
        let preview_text: String =
            nuzky_engine::writing::join(words.iter().map(|w| w.text.trim())).chars().take(PREVIEW_CHARS).collect();
        let mut response = json!({"duration_us":{"before":before,"after":after},
            "removed_us":before-after,"preview_text":preview_text,
            "transcript_key":transcript::word_key(&project, &nuzky_engine::speech::map_words(&project, &derived.sources)),
            "revision":state.stamp.revision,"dry_run":args.dry_run});
        if args.ranges {
            response["ranges"] = json!(cut_ranges);
        }
        if !sped_up.is_null() {
            response["sped_up"] = sped_up;
        }
        if let Some(chosen) = chosen {
            response["cut_level"] = json!(chosen.level);
        }
        if foresee {
            response["cuts"] = self.foresee(
                &state.project,
                &self.media_project(&project),
                &derived,
                &words,
                Some(args.run_id.as_deref()),
            )?;
            if args.dry_run && !response["cuts"]["hide_jumps"].is_null() {
                response["cuts"]["jumps"] = json!(
                    "rough_cut with the same delete hides these itself; hide_jumps is only for a cut made step by step"
                );
            }
        }
        Ok(PreparedTranscriptEdit {
            arguments: serde_json::to_value(args)?,
            expect: Expect { speech_layout_key: Some(state.speech_layout_key.clone()), ..state.unchanged() },
            response: from.note(response),
            edits,
        })
    }

    fn choose_take(&self, args: ChooseTake, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let arguments = json!({"choose_take": args});
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        // A retry after a failed save applies what was chosen then: the key no longer matches.
        if let Some(prepared) = requests.get(&key) {
            ensure!(
                prepared.arguments == arguments,
                "REQUEST_CONFLICT: request_id was used with different transcript arguments"
            );
            return self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        }
        let project = self.media_project(&state.project);
        let derived = transcript::derive(&project, &self.host.transcripts)?;
        let tightness = transcript::cut_level(crate::cut_level::of(&state.project, &self.project_path)?.level)?;
        let choice = crate::takes::choose(
            &project,
            &derived,
            &self.host.cache_dir,
            &args.takes_key,
            (args.group, args.take),
            tightness,
            true,
        )?;
        nuzky_session::validate(&choice.preview)?;
        let after = transcript::derive(&choice.preview, &self.host.transcripts)?;
        let prepared = PreparedTranscriptEdit {
            arguments,
            expect: Expect { speech_layout_key: Some(state.speech_layout_key.clone()), ..state.unchanged() },
            response: json!({"restored_us": choice.restored_us, "removed_us": choice.removed_us,
                "start_us": choice.start_us,
                "duration_us": {"before": state.project.duration_us(), "after": choice.preview.duration_us()},
                "transcript_key": transcript::word_key(&choice.preview, &after.words)}),
            edits: choice.edits,
        };
        let prepared = requests.entry(key).or_insert(prepared);
        self.apply_transcript_edit(&args.run_id, &request_id, prepared)
    }

    fn correct_words(&self, args: CorrectWords, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let arguments = json!({"correct_words": args});
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        // A retry after a failed save applies what was planned then: the key no longer matches.
        if let Some(prepared) = requests.get(&key) {
            ensure!(
                prepared.arguments == arguments,
                "REQUEST_CONFLICT: request_id was used with different transcript arguments"
            );
            return self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        }
        let project = self.media_project(&state.project);
        let derived = transcript::derive(&project, &self.host.transcripts)?;
        transcript::check_word_key(&state.project, &derived, &args.transcript_key)?;
        let plan = transcript::plan_correction(&state.project, &derived, &word_fixes(&derived, &args.corrections))?;
        let mut preview = project;
        for edit in plan.edits.clone() {
            preview.apply(edit).context("EDIT_REJECTED: preview failed")?;
        }
        nuzky_session::validate(&preview)?;
        let after = transcript::derive(&preview, &self.host.transcripts)?;
        let words: Vec<_> =
            plan.words.iter().map(|(i, from, to)| json!({"i": i, "before": from, "after": to})).collect();
        let mut response = json!({"words": words, "captions_changed": plan.captions,
            "transcript_key": transcript::word_key(&preview, &after.words)});
        if !plan.captions_kept.is_empty() {
            response["captions_kept"] = json!(plan.captions_kept);
            response["note"] = json!(
                "captions_kept were deleted in part, moved or edited by hand, so where they show a corrected word is not certain and they were left as they are; build_captions makes them again from the corrected words"
            );
        }
        let prepared = PreparedTranscriptEdit { arguments, expect: state.unchanged(), response, edits: plan.edits };
        let prepared = requests.entry(key).or_insert(prepared);
        self.apply_transcript_edit(&args.run_id, &request_id, prepared)
    }

    /// The rough cut of the cut topic in one call, in a run of its own, so one undo step takes it back: cuts what the agent
    /// decided, reframes, captions and keeps the run, then exports. A step that fails discards the run.
    fn rough_cut(&self, args: RoughCut, state: &SessionState) -> Result<Value> {
        ensure!(!state.read_only, "READ_ONLY: restart with --allow-write");
        ensure!(state.open_run.is_none(), "RUN_ACTIVE: end your run first; rough_cut makes a run of its own");
        ensure!(args.path.is_some() == args.preset.is_some(), "INVALID_ARGUMENTS: give path and preset together");
        if let Some(path) = &args.path {
            ensure!(!self.export_path(path)?.exists(), "OUTPUT_EXISTS: choose a new export path");
        }
        if args.format.as_deref() == Some(WIDE) {
            check_unframed(&state.project)?;
        }
        if !args.corrections.is_empty() {
            let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
            transcript::check_key(&state.project, &derived, &args.transcript_key)?;
            transcript::plan_correction(&state.project, &derived, &word_fixes(&derived, &args.corrections))?;
        }
        // The cut's hesitations and the check of its cuts read the sound; prepared before the run, which would otherwise
        // be kept on its own after two quiet minutes of a long file.
        let project = self.media_project(&state.project);
        let heard = transcript::heard_assets(&project);
        for asset in project.assets.iter().filter(|a| heard.contains(&a.id) && nuzky_engine::audio::has_audio(a)) {
            nuzky_engine::audio::ensure_pcm(&self.host.cache_dir, asset, |_| self.going())?;
        }
        self.going()?;
        if args.asks_for_a_look() {
            self.check_look(&args, &state.project)?;
        }
        if args.jumps != Some(Jumps::Keep) && (args.jumps.is_some() || self.punch(&state.project).is_some()) {
            self.get_face_models(state)?;
        }
        let run = self.begin_run("Rough cut".into(), None)?.run_id;
        let made = self.rough_cut_in(&run, &args);
        let end = if made.is_ok() { nuzky_session::EndAction::Keep } else { nuzky_session::EndAction::Discard };
        let ended = self.host.session.end_run(&run, end);
        let mut answer = made?;
        ended?;
        if args.path.is_some() && answer["sound"]["error"].is_string() {
            answer["export_error"] =
                json!("NOT_EXPORTED: mix the sound with mix_sound in a run first, then export_video");
        } else if args.path.is_some() && !answer["slips_left"].is_null() {
            answer["export_error"] = json!("NOT_EXPORTED: slips_left first; export_video when they are to stay");
        } else if args.path.is_some() && !answer["cuts"]["problems"].is_null() {
            answer["export_error"] = json!(if answer["cuts"]["mend"].is_null() {
                "NOT_EXPORTED: hear the cuts in cuts.problems with get_waveform, fix those that sound wrong with trimClip in a run (cuts.beside has their clips), then export_video"
            } else {
                "NOT_EXPORTED: apply cuts.mend as the edits of an apply_edits in a run, which leaves every word as the captions have it, then export_video"
            });
        } else if let Some(path) = &args.path {
            // The cut is kept by now, so a failed start of the export comes back beside it rather than instead of it.
            match self.export(parse(json!({"path": path, "preset": args.preset}))?, &self.host.session.state()?) {
                Ok(job) => answer["export"] = job,
                Err(error) => answer["export_error"] = json!(format!("{error:#}")),
            }
        }
        Ok(answer)
    }

    /// Refuses a caption look that cannot be made before anything is cut, by planning the captions of the words as they are
    /// now on the canvas the cut will have.
    fn check_look(&self, args: &RoughCut, project: &Project) -> Result<()> {
        ensure!(args.captions != Some(false), "INVALID_ARGUMENTS: captions false leaves no captions to give a look");
        let mut project = project.clone();
        let canvas = &project.canvas;
        (project.canvas.width, project.canvas.height) = match args.format.as_deref() {
            None => (canvas.width, canvas.height),
            Some(WIDE) => wide(canvas),
            Some(format) => narrow(canvas, format)?,
        };
        let media = self.media_project(&project);
        let stores = (&self.host.transcripts, &*self.host.cache_dir);
        let stopped = || self.closed.load(Ordering::Acquire);
        let (edit, _) = caption_plan(&args.captions_in(""), &project, &media, stores, &stopped)?;
        project.apply(edit).map_err(|e| anyhow!("EDIT_REJECTED: {e:#}"))?;
        nuzky_session::validate(&project)
    }

    /// Fails once this client went away, as the panel's Stop closes it, so a long call writes nothing after.
    fn going(&self) -> Result<()> {
        ensure!(!self.closed.load(Ordering::Acquire), "CANCELLED: the client went away");
        Ok(())
    }

    fn rough_cut_in(&self, run: &str, args: &RoughCut) -> Result<Value> {
        let mut before = self.host.session.state()?;
        let uncut = transcript::derive(&self.media_project(&before.project), &self.host.transcripts)?.words;
        let bars = args.format.is_none() && leaves_bars(&before.project);
        let can_reframe = vision_models::check(nuzky_vision::models::REFRAME, &self.vision_refused).is_ok();
        let format = match args.format.as_deref() {
            None if bars && can_reframe => args.preset.and_then(|preset| reel_shape(preset, &before.project.canvas)),
            format => format.filter(|format| *format != WIDE),
        };
        // The length of the pauses, the captions and the look of the cuts go by the shape of the finished video.
        let canvas = &before.project.canvas;
        let (width, height) = wide(canvas);
        if args.format.as_deref() == Some(WIDE) && (width, height) != (canvas.width, canvas.height) {
            let widen = EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None };
            self.host.session.apply_edits(run, &new_id(), vec![widen], before.unchanged())?;
            before = self.host.session.state()?;
        }
        let mut transcript_key = json!(args.transcript_key);
        let mut corrected = Value::Null;
        if !args.corrections.is_empty() {
            let fixes = CorrectWords {
                run_id: run.to_owned(),
                request_id: None,
                transcript_key: args.transcript_key.clone(),
                corrections: args.corrections.clone(),
            };
            let done = self.correct_words(fixes, &before)?;
            transcript_key = done["transcript_key"].clone();
            corrected = json!({"words_corrected": done["words"].as_array().map_or(0, Vec::len)});
            // Captions made anew show every correction.
            if args.captions == Some(false) && !done["captions_kept"].is_null() {
                corrected["captions_kept"] = done["captions_kept"].clone();
                corrected["note"] = done["note"].clone();
            }
            before = self.host.session.state()?;
        }
        let mut cut = json!({"run_id": run, "transcript_key": transcript_key, "pace": args.pace});
        if !args.delete.is_empty() {
            cut["delete"] = json!(args.delete);
        }
        if !args.delete_hesitations.is_empty() {
            cut["delete_hesitations"] = json!(args.delete_hesitations);
        }
        let cut = EditTranscript { reel: format.is_some(), ..parse(cut)? };
        // How the cuts look is foreseen once the picture is reframed.
        let cut = self.prepare_transcript_edit(&cut, &before, false)?;
        let cut = self.apply_transcript_edit(run, &new_id(), &cut)?;
        let mut reframed = Value::Null;
        if let Some(format) = format {
            self.going()?;
            let state = self.host.session.state()?;
            let job = self.reframe(parse(json!({"run_id": run, "format": format}))?, &state)?;
            if let Some(id) = job["job_id"].as_str() {
                let done = loop {
                    let job = self.host.jobs.wait_for(
                        &self.client.id,
                        id,
                        std::time::Duration::from_secs(20),
                        &self.closed,
                    )?;
                    self.going()?;
                    self.host.session.check_run(run)?;
                    if job["status"] != "running" {
                        break job;
                    }
                    ensure!(job["cancel_requested"] != true, "CANCELLED: the reframing was stopped");
                    self.host.session.touch_run(None, |open| open == run)?;
                };
                ensure!(
                    done["status"] == "done",
                    "{}",
                    done["error"].as_str().unwrap_or("REFRAME_FAILED: reframing did not finish")
                );
                reframed = done["result"].clone();
            } else {
                reframed = job;
            }
        }
        self.going()?;
        let hidden = match args.jumps {
            Some(Jumps::Keep) => Ok(0),
            asked => self.hide_jumps(run, asked, &before.project),
        };
        self.going()?;
        let captions = if args.captions.unwrap_or(true) {
            self.captions(args.captions_in(run), &self.host.session.state()?)?
        } else {
            Value::Null
        };
        let mut sound = Value::Null;
        if let Some(asked) = &args.sound {
            self.going()?;
            let music = Some(asked.clone()).filter(|asked| asked != "voice");
            let mix = MixSound { run_id: Some(run.to_owned()), music, ..Default::default() };
            // The cut is good without its sound, so a mix that failed or waits for a job is said beside it.
            sound = self
                .mix_sound(mix, &self.host.session.state()?)
                .unwrap_or_else(|error| json!({"error": format!("{error:#}")}));
            self.going()?;
        }
        let project = self.media_project(&self.host.session.state()?.project);
        let derived = transcript::derive(&project, &self.host.transcripts)?;
        let mut cuts = self.foresee(&before.project, &project, &derived, &derived.words, None)?;
        if !cuts["problems"].is_null() {
            self.what_mends(&mut cuts, &before.project, &project, &derived)?;
        }
        match hidden {
            Ok(0) => {}
            Ok(hidden) => cuts["jumps_hidden"] = json!(hidden),
            // The cut is good without it, so it is kept and the answer says what is missing.
            Err(error) => cuts["picture_skipped"] = json!(format!("{error:#}")),
        }
        self.going()?;
        let mut answer = json!({
            "undo_run_id": run,
            "sound": sound,
            "cut": {"duration_us": cut["duration_us"], "removed_us": cut["removed_us"], "preview_text": cut["preview_text"],
                    "cut_level": cut["cut_level"],
                    "from_style": cut["from_style"], "style_warnings": cut["style_warnings"]},
            "reframe": reframed,
            "bars": (bars && format.is_none()).then_some(BARS_LEFT),
            "captions": captions,
            "cuts": cuts,
        });
        let mut left = nuzky_analysis::retakes(&derived.words, &derived.languages).said_again();
        // Numbered as in the transcript the cut was decided on, for the same call made again.
        let uncut = |word: usize| {
            let word = &derived.words[word];
            uncut.iter().position(|w| (&w.asset_id, w.source_start_us) == (&word.asset_id, word.source_start_us))
        };
        left.retain_mut(|slip| match (uncut(slip.from), uncut(slip.to)) {
            (Some(from), Some(to)) => {
                (slip.from, slip.to) = (from, to);
                true
            }
            _ => false,
        });
        if !left.is_empty() {
            answer["slips_left"] = json!({"words": findings::fillers(&left), "note": SLIPS_LEFT});
        }
        for field in ["from_team", "from_template"] {
            if !cut[field].is_null() {
                answer["cut"][field] = cut[field].clone();
            }
        }
        if let (Some(answer), Value::Object(corrected)) = (answer.as_object_mut(), corrected) {
            answer.extend(corrected);
        }
        Ok(answer)
    }

    /// Puts beside the problems of `cuts` what an agent needs to fix them in one step: the edits that leave every word
    /// whole when they mend them all, else the clips to trim.
    fn what_mends(
        &self,
        cuts: &mut Value,
        before: &Project,
        project: &Project,
        derived: &transcript::Derived,
    ) -> Result<()> {
        let heard = self.heard(before, project, derived, &derived.words);
        let times = |wrong: fn(&foresight::Heard) -> bool| -> Vec<i64> {
            heard.iter().filter(|(_, heard)| wrong(heard)).map(|(t, _)| *t).collect()
        };
        let split = times(|heard| matches!(heard, foresight::Heard::Split(_)));
        let mend = foresight::mend(project, &derived.sources, &derived.words, &split);
        if !mend.is_empty() {
            let mut mended = project.clone();
            for edit in mend.clone() {
                mended.apply(edit)?;
            }
            let after = transcript::Derived {
                words: nuzky_engine::speech::map_words(&mended, &derived.sources),
                sources: derived.sources.clone(),
                estimated: derived.estimated,
                ..Default::default()
            };
            if self.foresee(before, &mended, &after, &after.words, None)?["problems"].is_null() {
                cuts["mend"] = json!(mend);
                return Ok(());
            }
        }
        cuts["beside"] = json!(foresight::beside(project, &times(|heard| *heard != foresight::Heard::RunTogether)));
        Ok(())
    }

    /// How close a punch-in hides a jump: the creator's own zoom, or none when their style never zooms.
    fn punch(&self, project: &Project) -> Option<f64> {
        match crate::style::Defaults::read(project).punch_in() {
            Some(style) if style.scale <= 1.0 => None,
            Some(style) => Some(style.scale.clamp(1.1, 1.3)),
            None => Some(foresight::PUNCH),
        }
    }

    /// Has the app ask for the face models the look of the cuts needs, before a run is open. Declined, or without an app
    /// to ask, the cut goes on and says what it went without.
    fn get_face_models(&self, state: &SessionState) -> Result<()> {
        let needed = nuzky_vision::models::EYES;
        if nuzky_vision::models::missing(needed, &nuzky_analysis::models_dir()).is_empty()
            || vision_models::check(needed, &self.vision_refused).is_err()
        {
            return Ok(());
        }
        let refused = self.vision_refused.clone();
        let job =
            self.host.start_job(&self.client.id, None, "analysis", state.stamp.clone(), move |cancel, progress| {
                vision_models::ensure(needed, &refused, &cancel, &progress)?;
                Ok(json!({}))
            })?;
        let id = job["job_id"].as_str().unwrap_or_default();
        while self.host.jobs.wait_for(&self.client.id, id, std::time::Duration::from_secs(20), &self.closed)?["status"]
            == "running"
        {
            self.going()?;
        }
        self.going()
    }

    /// How the cuts of `project` look. Drawing them can take longer than an idle run stays open, so it keeps `run`, this
    /// client's own, going.
    fn picture(&self, project: &Project, run: Option<&str>) -> Result<Vec<nuzky_vision::joins::Join>> {
        let mut touched = std::time::Instant::now();
        foresight::picture(project, &self.closed, &mut |_| {
            if let Some(run) = run
                && touched.elapsed() >= std::time::Duration::from_secs(20)
            {
                touched = std::time::Instant::now();
                if let Err(error) = self.host.session.touch_run(None, |open| open == run) {
                    log::warn!("Keeping the run open while its cuts are drawn: {error:#}");
                }
            }
        })
    }

    /// Hides the jumps of the speaker with punch-ins, `asked` for or as the creator's style has it; how many clips it
    /// brought closer.
    fn hide_jumps(&self, run: &str, asked: Option<Jumps>, before: &Project) -> Result<usize> {
        let state = self.host.session.state()?;
        let Some(scale) = self.punch(&state.project).or(asked.map(|_| foresight::PUNCH)) else { return Ok(0) };
        let project = self.media_project(&state.project);
        let edits = {
            let new = foresight::new_cuts(before, &project);
            foresight::hide_jumps(&project, &self.picture(&project, Some(run))?, &new, scale)
        };
        let closer = edits.iter().filter(|edit| matches!(edit, EditCmd::UpdateClip { .. })).count();
        if closer > 0 {
            let expect = state.unchanged();
            self.host.session.apply_edits(run, &new_id(), edits, expect)?;
        }
        Ok(closer)
    }

    /// How the cuts of `project`, made from `before`, will sound and, with `picture`, look, which
    /// keeps the run it names, if any, going. Its sound is that of
    /// `derived`'s files and its words are `words`. A pause Nuzky shortened was heard as it was planned
    /// (`foresight::clear_of_voice`), so nobody is asked to hear it again.
    fn foresee(
        &self,
        before: &Project,
        project: &Project,
        derived: &transcript::Derived,
        words: &[nuzky_engine::speech::TimelineWord],
        picture: Option<Option<&str>>,
    ) -> Result<Value> {
        let sound = self.heard(before, project, derived, words);
        let joins = picture.map_or(Ok(Vec::new()), |run| self.picture(project, run));
        self.going()?;
        let new = foresight::new_cuts(before, project);
        let seen = joins.as_deref().unwrap_or_default();
        let mut answer = foresight::forecast(project, sound, seen, &new, words, self.punch(project));
        if let Err(error) = &joins {
            answer["picture_skipped"] = json!(format!("{error:#}"));
        }
        Ok(answer)
    }

    /// The cuts whose sound an agent has to know of.
    fn heard(
        &self,
        before: &Project,
        project: &Project,
        derived: &transcript::Derived,
        words: &[nuzky_engine::speech::TimelineWord],
    ) -> Vec<(i64, foresight::Heard)> {
        let mut sound = foresight::sound(project, &derived.sources, words, &self.host.cache_dir, derived.estimated);
        let places = project.speech_cuts.iter().zip(project.speech_cut_places());
        let pauses: Vec<i64> =
            places.filter(|(cut, _)| cut.kind == CutKind::Pause).filter_map(|(_, place)| place).collect();
        let (new, picture) = (foresight::new_cuts(before, project), foresight::picture_cuts(project));
        sound.retain(|(t, heard)| {
            (matches!(heard, foresight::Heard::Split(_)) || !pauses.contains(t))
                && (new.contains(t) || !picture.contains(t))
        });
        sound
    }

    /// The timeline as it is now and its words.
    fn now_said(&self) -> Option<(Project, transcript::Derived)> {
        let project = self.media_project(&self.host.session.state().ok()?.project);
        let derived = transcript::derive(&project, &self.host.transcripts).ok()?;
        Some((project, derived))
    }

    /// The trims after which none of `through`, cuts as `cuts_through_words` gives them, takes part of a word.
    fn mends(&self, through: &[Value]) -> Vec<EditCmd> {
        let Some((project, derived)) = self.now_said() else { return Vec::new() };
        let times: Vec<i64> = through.iter().filter_map(|cut| cut["t_us"].as_i64()).collect();
        foresight::mend(&project, &derived.sources, &derived.words, &times)
    }

    /// The cuts of the timeline that take part of a word, with those words, as get_waveform(each_cut) gives them.
    fn cuts_through_words(&self) -> Vec<Value> {
        let Some((project, derived)) = self.now_said() else { return Vec::new() };
        let mut cuts = waveform::split_words(&project, &derived.sources, &derived.words);
        cuts.retain(|cut| cut["split_words"].as_array().is_some_and(|words| !words.is_empty()));
        cuts
    }

    fn captions(&self, args: Captions, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let media = self.media_project(&state.project);
        let (mut edit, from) =
            caption_plan(&args, &state.project, &media, (&self.host.transcripts, &self.host.cache_dir), &|| false)?;
        let moved = transcript::keep_clear(&mut edit, &media, args.transform.is_some(), &self.closed);
        self.going()?;
        let texts = transcript::caption_texts(&edit);
        let warnings = crate::fonts::warnings(crate::fonts::edit_families(&edit));
        let named = untitled_name(&state.project, args.project_name.as_deref())?;
        let mut edits = vec![edit];
        edits.extend(named.map(|name| EditCmd::RenameProject { name: name.into() }));
        let result = self.host.session.apply_edits(&args.run_id, &new_id(), edits, state.unchanged())?;
        let mut answer = json!({"revision": result.stamp.revision, "caption_count": result.outcome.created.len(), "captions": texts});
        if let Some(name) = named {
            answer["project_named"] = json!(name);
        }
        if moved {
            answer["moved_into_safe_area"] = json!(true);
        }
        Ok(from.note(with_warnings(answer, warnings)))
    }

    /// The speech captions as sentences to translate, or, with translations, their captions in that language.
    fn translate_captions(&self, args: TranslateCaptions, state: &SessionState) -> Result<Value> {
        let project = &state.project;
        let source = translate::source_track(project, args.track_id.as_deref())?;
        let sentences = translate::sentences(source);
        let key = translate::key(&sentences);
        let existing = translate::translation_track(project, &args.language).map(|t| t.id.clone());
        let Some(translations) = args.translations else {
            translate::ensure_offered(&args.language)?;
            let sentences: Vec<Value> = sentences
                .iter()
                .enumerate()
                .map(|(i, s)| json!({"i": i, "start_us": s.start_us, "end_us": s.end_us, "text": s.text}))
                .collect();
            return Ok(json!({
                "language": args.language, "key": key, "source_track_id": source.id,
                "translation_track_id": existing, "sentences": sentences,
            }));
        };
        let run_id = args.run_id.as_deref().context("INVALID_ARGUMENTS: translations need run_id")?;
        owns_run(state, run_id)?;
        ensure!(
            args.key.as_deref() == Some(key.as_str()),
            "CAPTIONS_CHANGED: the speech captions changed since they were read; call translate_captions without translations again"
        );
        let mut texts = vec![None; sentences.len()];
        for t in translations {
            let slot =
                texts.get_mut(t.i).with_context(|| format!("INVALID_ARGUMENTS: there is no sentence {}", t.i))?;
            ensure!(slot.replace(t.text).is_none(), "INVALID_ARGUMENTS: sentence {} is translated twice", t.i);
        }
        let missing: Vec<usize> = texts.iter().enumerate().filter(|(_, t)| t.is_none()).map(|(i, _)| i).collect();
        ensure!(missing.is_empty(), "INVALID_ARGUMENTS: translate every sentence; missing {missing:?}");
        let texts: Vec<String> = texts.into_iter().flatten().collect();
        let defaults = translate::TRANSLATION_GROUPING;
        let grouping = nuzky_analysis::CaptionGrouping {
            max_words: args.max_words.unwrap_or(defaults.max_words),
            max_chars: args.max_chars.unwrap_or(defaults.max_chars),
            ..defaults
        };
        ensure!(grouping.max_words > 0 && grouping.max_chars > 0, "INVALID_GROUPING: caption limits must be positive");
        let frame_us = project.frame_duration_us().ceil() as i64;
        let segments = translate::translated_segments(&sentences, &texts, grouping, frame_us);
        let look = translate::asked_look(args.style, args.style_preset.as_deref(), project)?;
        let edit = translate::translation_edit(project, &args.language, segments, look, args.transform, source)?;
        let warnings = crate::fonts::warnings(crate::fonts::edit_families(&edit));
        let result = self.host.session.apply_edits(run_id, &new_id(), vec![edit], state.unchanged())?;
        let after = self.host.session.state()?.project;
        let track_id = translate::translation_track(&after, &args.language).map(|t| t.id.clone());
        Ok(with_warnings(
            json!({"revision": result.stamp.revision, "track_id": track_id, "caption_count": result.outcome.created.len(), "created": result.outcome.created, "removed": result.outcome.removed}),
            warnings,
        ))
    }

    /// Punch-ins on word ranges as one edit of the run. Splitting clips moves the speech layout and
    /// so the transcript key; a retry with the same request_id applies the zoom planned the first
    /// time instead of planning it again.
    fn apply_zooms(&self, args: ApplyZooms, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let arguments = json!({ "apply_zooms": &args });
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        if let Some(prepared) = requests.get(&key) {
            ensure!(prepared.arguments == arguments, "REQUEST_CONFLICT: request_id was used with different arguments");
            return self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        }
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        transcript::check_key(&state.project, &derived, &args.transcript_key)?;
        let ranges = crate::zooms::ranges(&state.project, &derived.words, &args.zooms)?;
        let edit = EditCmd::ZoomRanges { ranges: ranges.clone() };
        let mut preview = state.project.clone();
        let outcome = preview.apply(edit.clone()).map_err(|e| anyhow!("EDIT_REJECTED: {e:#}"))?;
        let words = nuzky_engine::speech::map_words(&preview, &derived.sources);
        let prepared = requests.entry(key).or_insert(PreparedTranscriptEdit {
            arguments,
            edits: vec![edit],
            expect: Expect { speech_layout_key: Some(state.speech_layout_key.clone()), ..state.unchanged() },
            response: json!({"ranges": ranges, "skipped": outcome.skipped,
                "transcript_key": transcript::word_key(&preview, &words)}),
        });
        self.apply_transcript_edit(&args.run_id, &request_id, prepared)
    }

    /// Recuts the main track to the song's beat as one edit of the run. The beat is found again from the prepared
    /// sound on every call, so a dry run and the cut it shows read the same song.
    fn cut_to_beats(&self, args: CutToBeats, state: &SessionState) -> Result<Value> {
        let run_id = match (&args.run_id, args.dry_run) {
            (_, true) => None,
            (Some(run_id), false) => Some(run_id.clone()),
            (None, false) => anyhow::bail!("INVALID_ARGUMENTS: run_id is required unless dry_run is true"),
        };
        let arguments = json!({ "cut_to_beats": &args });
        let mut requests = self.transcript_requests.lock().unwrap();
        let key = run_id.as_ref().map(|run_id| (run_id.clone(), args.request_id.clone().unwrap_or_else(new_id)));
        if let Some((run_id, request_id)) = &key {
            owns_run(state, run_id)?;
            requests.retain(|(run, _), _| run == run_id);
            if let Some(prepared) = requests.get(&(run_id.clone(), request_id.clone())) {
                ensure!(
                    prepared.arguments == arguments,
                    "REQUEST_CONFLICT: request_id was used with different arguments"
                );
                return self.apply_transcript_edit(run_id, request_id, prepared);
            }
        }
        let project = self.media_project(&state.project);
        let options = args.options();
        let (_, music) = crate::beats::music_clip(&project, options.music_clip_id.as_deref())?;
        let ClipContent::Media { asset_id, .. } = &music.content else { unreachable!("music_clip returns media") };
        let asset = project.asset(asset_id).with_context(|| format!("UNKNOWN_ASSET: {asset_id}"))?.clone();
        ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
        self.prepare_assets(vec![asset.clone()], state, "cut_to_beats")?;
        // Stop in the app ends the run, and with it the analysis.
        let run = state.open_run.as_ref().map(|run| run.run_id.as_str());
        let stopped = || {
            self.closed.load(Ordering::Acquire)
                || run.is_some_and(|run_id| self.host.session.check_run(run_id).is_err())
        };
        let beats = nuzky_analysis::beats_cancellable(&asset, &self.host.cache_dir, stopped)?;
        ensure!(
            beats.confidence >= crate::beats::MIN_CONFIDENCE,
            "NO_STEADY_BEAT: this sound has no steady beat to cut to (confidence {}); choose another song",
            beats.confidence
        );
        let plan = crate::beats::plan(&state.project, &beats, &options)?;
        let mut preview = state.project.clone();
        for edit in plan.edits.clone() {
            preview.apply(edit).map_err(|e| anyhow!("EDIT_REJECTED: {e:#}"))?;
        }
        nuzky_session::validate(&preview)?;
        let mut response = crate::beats::report(&state.project, &preview, &plan)?;
        response["dry_run"] = json!(args.dry_run);
        let Some((run_id, request_id)) = key else {
            return Ok(response);
        };
        let prepared = requests.entry((run_id.clone(), request_id.clone())).or_insert(PreparedTranscriptEdit {
            arguments,
            edits: plan.edits,
            expect: state.unchanged(),
            response,
        });
        self.apply_transcript_edit(&run_id, &request_id, prepared)
    }

    fn apply_motion(&self, args: ApplyMotion, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let range = args.range_us.map(|[start_us, end_us]| TimeRange { start_us, end_us });
        let edit = EditCmd::ApplyMotion { clip_id: args.clip_id, range, kind: args.kind, strength: args.strength };
        // The engine plans the motion from the project as it is, so a retry needs no revision.
        let request_id = args.request_id.unwrap_or_else(new_id);
        let result = self.host.session.apply_edits(&args.run_id, &request_id, vec![edit], Expect::default())?;
        Ok(json!({"revision": result.stamp.revision,
            "changed": result.changed, "skipped": result.outcome.skipped}))
    }

    /// Plans zooms on the clicks of screen recordings' clips and, unless a dry run, applies them as one edit of the run.
    fn zoom_on_clicks(&self, args: ZoomOnClicks, state: &SessionState) -> Result<Value> {
        let run_id = match (&args.run_id, args.dry_run) {
            (_, true) => None,
            (Some(run_id), false) => Some(run_id.clone()),
            (None, false) => anyhow::bail!("INVALID_ARGUMENTS: run_id is required unless dry_run is true"),
        };
        if let Some(run_id) = &run_id {
            owns_run(state, run_id)?;
        }
        let project = self.media_project(&state.project);
        let every = args.clip_id.is_none();
        let clip_ids = match args.clip_id {
            Some(id) => vec![id],
            None => nuzky_vision::clicks::recorded(&project),
        };
        ensure!(!clip_ids.is_empty(), "NO_POINTER: no clip of a screen recording made with Record screen in Nuzky");
        let mut clips = Vec::new();
        let mut skipped = Vec::new();
        let mut commands = Vec::new();
        for id in &clip_ids {
            let plan = match nuzky_vision::clicks::plan(&project, id, args.scale, args.at_us.as_deref()) {
                Ok(plan) => plan,
                // Of every recording's clips, one that cannot zoom, such as a picture in picture, is left as it is.
                Err(error) if every => {
                    skipped.push(json!({"clip_id": id, "reason": format!("{error:#}")}));
                    continue;
                }
                Err(error) => return Err(error),
            };
            let keyframes = plan.keyframes.len();
            clips
                .push(json!({"clip_id": plan.clip_id, "clicks": plan.clicks, "zooms": plan.zooms, "scale": plan.scale,
                "follows_pointer": plan.follows, "keyframes": keyframes}));
            commands.extend(plan.commands);
        }
        let mut out = json!({ "clips": clips, "skipped": skipped });
        if let (Some(run_id), false) = (run_id, commands.is_empty()) {
            let applied = self.host.session.apply_edits(&run_id, &new_id(), commands, state.unchanged())?;
            out["revision"] = json!(applied.stamp.revision);
        }
        Ok(out)
    }

    fn get_chapters(&self, state: &SessionState) -> Result<Value> {
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        let mut out = json!(chapters::list(&state.project, &derived));
        out["duration_us"] = json!(state.project.duration_us());
        Ok(out)
    }

    /// The chapters replace those of the project, as one edit of the run. A retry with the same request_id after a
    /// failed save applies what was planned the first time.
    fn propose_chapters(&self, args: ProposeChapters, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let arguments = json!({ "propose_chapters": &args });
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        if let Some(prepared) = requests.get(&key) {
            ensure!(prepared.arguments == arguments, "REQUEST_CONFLICT: request_id was used with different arguments");
            return self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        }
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        transcript::check_key(&state.project, &derived, &args.transcript_key)?;
        let proposed = chapters::plan(&state.project, &derived, &args.chapters)?;
        let placed = chapters::list(&Project { chapters: proposed.clone(), ..state.project.clone() }, &derived);
        let prepared = requests.entry(key).or_insert(PreparedTranscriptEdit {
            arguments,
            edits: vec![EditCmd::SetChapters { chapters: proposed }],
            expect: state.unchanged(),
            response: json!(placed),
        });
        self.apply_transcript_edit(&args.run_id, &request_id, prepared)
    }

    /// The candidates replace those not made yet, as one edit of the run. A retry with the same request_id after a
    /// failed save applies what was planned the first time.
    fn propose_reels(&self, args: ProposeReels, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let arguments = json!({ "propose_reels": &args });
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        if let Some(prepared) = requests.get(&key) {
            ensure!(prepared.arguments == arguments, "REQUEST_CONFLICT: request_id was used with different arguments");
            return self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        }
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        transcript::check_key(&state.project, &derived, &args.transcript_key)?;
        let made: Vec<_> =
            state.project.reel_candidates.iter().filter(|c| c.status == ReelStatus::Made).cloned().collect();
        let max = args.max_duration_us.unwrap_or(reels::DEFAULT_MAX_DURATION_US);
        let mut from = crate::style::Defaults::read(&state.project);
        let pause = args.shorten_pauses_us.or_else(|| from.pause_us()).unwrap_or(transcript::DEFAULT_PAUSE_US);
        let proposed = reels::plan(&state.project, &derived, &args.candidates, max, pause)?;
        let prepared = requests.entry(key).or_insert(PreparedTranscriptEdit {
            arguments,
            edits: vec![EditCmd::SetReelCandidates { candidates: made.into_iter().chain(proposed.clone()).collect() }],
            expect: state.unchanged(),
            response: from.note(json!({ "candidates": proposed })),
        });
        self.apply_transcript_edit(&args.run_id, &request_id, prepared)
    }

    /// Writes the reels' projects, then marks them made as one edit of the run. A retry with the same request_id
    /// after a failed save marks the projects written the first time instead of writing new ones.
    fn make_reels(&self, args: MakeReels, state: &SessionState) -> Result<Value> {
        owns_run(state, &args.run_id)?;
        let request_id = args.request_id.clone().unwrap_or_else(new_id);
        let key = (args.run_id.clone(), request_id.clone());
        let arguments = json!({ "make_reels": &args });
        let mut requests = self.transcript_requests.lock().unwrap();
        requests.retain(|(run, _), _| run == &args.run_id);
        if let Some(prepared) = requests.get(&key) {
            ensure!(prepared.arguments == arguments, "REQUEST_CONFLICT: request_id was used with different arguments");
            return self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        }
        let derived = transcript::derive(&self.media_project(&state.project), &self.host.transcripts)?;
        let framing = args.canvas.unwrap_or_default();
        let stored = (&self.host.transcripts, self.host.cache_dir.as_path());
        let finish = args.finish.unwrap_or_default();
        let (made, edits) = reels::make(
            &self.project_path,
            &state.project,
            &derived,
            &args.ids,
            framing,
            finish,
            stored,
            &mut |_| Ok(()),
            &|| false,
        )?;
        let prepared = requests.entry(key.clone()).or_insert(PreparedTranscriptEdit {
            arguments,
            edits,
            expect: state.unchanged(),
            response: with_warnings(
                json!({ "reels": made }),
                crate::fonts::warnings(made.iter().flat_map(|reel| reel.fonts.iter().map(String::as_str))),
            ),
        });
        let applied = self.apply_transcript_edit(&args.run_id, &request_id, prepared);
        if applied.is_err() && reels::forget(&made, &self.host.session.state()?.project) {
            requests.remove(&key);
        }
        applied
    }

    fn export(&self, args: Export, state: &SessionState) -> Result<Value> {
        ensure!(!state.read_only, "READ_ONLY: --allow-write is required to write an export");
        let sound = AudioFormat::of(Path::new(&args.path));
        if args.audio_only {
            ensure!(
                args.preset.is_none()
                    && args.resolution.is_none()
                    && args.fps.is_none()
                    && args.quality.is_none()
                    && !args.hdr
                    && args.codec.is_none()
                    && args.encoder.is_none()
                    && args.bitrate_mbps.is_none()
                    && !args.chapters,
                "INVALID_ARGUMENTS: audio_only takes no preset, resolution, fps, quality, hdr, codec, encoder, bitrate_mbps or chapters"
            );
            let sound =
                sound.context("INVALID_ARGUMENTS: audio_only writes .wav, .flac, .m4a or .mp3; end path with one")?;
            sound.check()?;
        } else {
            ensure!(
                args.preset.is_some() || (args.resolution.is_some() && args.fps.is_some()),
                "INVALID_ARGUMENTS: give resolution and fps, or a preset"
            );
            ensure!(
                sound.is_none(),
                "INVALID_ARGUMENTS: a .wav, .flac, .m4a or .mp3 file holds the sound alone; add audio_only: true"
            );
            ensure!(
                args.loudness.is_none(),
                "INVALID_ARGUMENTS: loudness goes with audio_only; a video takes a preset"
            );
        }
        ensure!(
            args.resolution.is_none_or(|r| (2..=7680).contains(&r)) && args.fps.is_none_or(|f| (1..=240).contains(&f)),
            "Invalid export resolution or fps"
        );
        let bitrate = args.bitrate_mbps.map(|mbps| (mbps * 1e6).round());
        ensure!(
            bitrate.is_none_or(|bits| (f64::from(*BITRATES.start())..=f64::from(*BITRATES.end())).contains(&bits)),
            "INVALID_ARGUMENTS: bitrate_mbps goes from 0.1 to 500"
        );
        let out = self.export_path(&args.path)?;
        ensure!(!out.exists(), "OUTPUT_EXISTS: choose a new export path");
        let out = export_file(&out)?;
        ensure!(
            out != self.project_path
                && !out.as_os_str().to_string_lossy().starts_with(&format!("{}.", self.project_path.display())),
            "Export cannot overwrite the project or its sidecars"
        );
        let mut project = self.media_project(&state.project);
        ensure!(
            args.range_us.is_none() || (args.leave_out_us.is_empty() && !args.chapters),
            "INVALID_ARGUMENTS: range_us takes no leave_out_us or chapters"
        );
        if !args.leave_out_us.is_empty() {
            let duration = project.duration_us();
            ensure!(
                args.leave_out_us.iter().all(|&[start, end]| 0 <= start && start < end && end <= duration),
                "INVALID_ARGUMENTS: each leave_out_us range is [start_us, end_us) inside the timeline, 0 to {duration}"
            );
            let ranges = args.leave_out_us.iter().map(|&[start_us, end_us]| TimeRange { start_us, end_us }).collect();
            project
                .apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None })
                .map_err(|e| anyhow!("INVALID_ARGUMENTS: {e:#}"))?;
            ensure!(project.duration_us() > 0, "INVALID_ARGUMENTS: leave_out_us leaves nothing to export");
        }
        let chapters = if args.chapters {
            let list = chapters::list(&project, &transcript::derive(&project, &self.host.transcripts)?);
            ensure!(!list.chapters.is_empty(), "NO_CHAPTERS: propose_chapters first");
            let text = nuzky_engine::chapters::file_text(&list)
                .with_context(|| format!("CHAPTERS_INVALID: {}", list.problem.unwrap_or_default()))?;
            let path = nuzky_engine::chapters::file_path(&out);
            ensure!(
                path.symlink_metadata().is_err(),
                "OUTPUT_EXISTS: {} already exists; choose a new export path",
                path.display()
            );
            Some((path, text))
        } else {
            None
        };
        let options = ExportOptions {
            resolution: args.resolution,
            fps: args.fps,
            crf: args.quality.unwrap_or(Quality::Recommended).crf(),
            replace_existing: false,
            delivery: args.preset,
            hdr: args.hdr,
            codec: args.codec.unwrap_or_default(),
            encoder: args.encoder.unwrap_or_default(),
            bitrate: bitrate.map(|bits| bits as u32),
            chapters,
            audio_only: args.audio_only,
            audio_loudness: args.loudness.unwrap_or_default(),
            range: args.range_us.map(|[start_us, end_us]| TimeRange { start_us, end_us }),
            ..ExportOptions::default()
        };
        check_options(&project, &options).map_err(|e| match e.to_string() {
            e if e.starts_with("HDR_UNAVAILABLE") || e.starts_with("FORMAT_UNAVAILABLE") => anyhow!(e),
            e => anyhow!("INVALID_ARGUMENTS: {e}"),
        })?;
        check_extension(&out, &options).map_err(|e| anyhow!("INVALID_ARGUMENTS: {e}"))?;
        let options = if self.phone.is_some() { phone::in_hardware(&project, options)? } else { options };
        let on_a_phone = self.phone.is_some();
        let span = nuzky_engine::export::span(&project, &options)?;
        media::check_media(&project)?;
        let cache = self.host.cache_dir.clone();
        let queue = self.export_queue.clone();
        let refused = self.vision_refused.clone();
        let separation_refused = self.separation_refused.clone();
        if !nuzky_engine::stems::missing(&cache, &project).is_empty() {
            nuzky_engine::stems::available()?;
        }
        // What the creator's cut teaches, checked against the project as exported. This state may
        // hide another client's open run, so the session is asked too.
        let run_open = state.open_run.is_some() || self.host.session.state()?.open_run.is_some();
        // A file that leaves part of the timeline out is not the creator's cut, and the AI's runs are known only of the
        // open timeline.
        let shown = state.project.open_timeline().0 == self.host.session.timeline().0;
        let moment = match shown && args.leave_out_us.is_empty() && args.range_us.is_none() {
            true => crate::style::moment(&self.host.session, state.project.clone(), run_open, false),
            false => Ok(None),
        };
        let transcripts = self.host.transcripts.clone();
        let timeline = timeline_meant(&state.project);
        self.start_job(state, "export", move |cancel, progress| {
            progress.set("waiting_for_export", None);
            let exporting = wait_turn(&queue, &cancel)?;
            if !options.audio_only {
                let shown = nuzky_engine::export::waited_for(&project, &options)?;
                vision_models::prepare_mattes(&shown, &cache, &refused, &cancel, &progress)?;
            }
            if !nuzky_engine::stems::missing(&cache, &project).is_empty() {
                vision_models::ensure(nuzky_vision::models::SEPARATION, &separation_refused, &cancel, &progress)?;
            }
            let Exported { measured, options, note } = export_again(&project, &cache, &out, options, &cancel, |p| {
                let phase = match p.phase {
                    ExportPhase::Loudness => "measuring_loudness",
                    ExportPhase::Rendering => "exporting",
                    ExportPhase::RenderingAgain => "exporting_again",
                };
                progress.set(phase, Some(p.fraction * EXPORT_SHARE))
            })?;
            // The next export need not wait for this one's check.
            drop(exporting);
            // Learned on its own thread once the export is done, so no export waits for it.
            std::thread::spawn(move || {
                let learned = moment.and_then(|m| match m {
                    Some(m) => {
                        m.lesson(&transcripts)?.map(|e| crate::style::Store::personal().keep_evidence(e)).transpose()
                    }
                    None => Ok(None),
                });
                if let Err(error) = learned {
                    log::error!("Learning the style from this export failed: {error:#}");
                }
            });
            let check = check_export(&project, &measured, &cancel, &progress);
            let mut done =
                json!({"path": out, "duration_us": span.end - span.start, "preset": options.delivery, "hdr": options.hdr, "audio_only": options.audio_only, "loudness": options.audio_only.then_some(options.audio_loudness), "check": check});
            if let Some(timeline) = timeline {
                done["timeline"] = timeline;
            }
            done["bytes"] = json!(std::fs::metadata(&out).map(|meta| meta.len()).ok());
            if on_a_phone && !options.audio_only {
                done["codec"] = json!(phone::codec(&options));
            } else if !options.audio_only {
                done["codec"] = json!(options.video_codec());
                done["encoder"] = json!(options.encoder);
            }
            if let Some((path, _)) = &options.chapters {
                done["chapters_path"] = json!(path);
            }
            let mut warnings: Vec<String> = note.into_iter().collect();
            if !options.audio_only {
                warnings.extend(nuzky_engine::plugin_effects::left_out(&project, &project, &measured.drawn_without));
            }
            if !warnings.is_empty() {
                done["warning"] = json!(warnings.join(" "));
            }
            Ok(done)
        })
    }

    /// Draws the thumbnail at once from the cached mask. Without one it starts the mask as a job and
    /// says so, since making a mask takes seconds and a read cannot be stopped halfway.
    fn inspect_thumbnail(&self, args: InspectThumbnail, state: &SessionState) -> Result<CallToolResult> {
        let project = self.media_project(&state.project);
        let thumbnail = thumbnail(&project, args.format)?;
        let full = args.format.size().0;
        let width = args.width.unwrap_or(full / 2);
        ensure!((96..=full).contains(&width), "INVALID_ARGUMENTS: width must be 96..={full}");
        cover_media(&project, thumbnail)?;
        if thumbnail.image.is_none() {
            self.await_mattes(&project, state, &[thumbnail.time_us])?;
        }
        let mut renderer = Renderer::new().context("Starting frame renderer")?;
        renderer.use_mattes(self.host.cache_dir.clone(), Pending::Fail);
        let frame = renderer.thumbnail_frame(&project, thumbnail)?;
        let mask = match thumbnail.needs_mask() {
            false => None,
            true => {
                vision_models::check(nuzky_vision::models::MASK, &self.vision_refused)?;
                let size = (frame.width, frame.height);
                match nuzky_vision::cached_alpha(&frame.data, size, &self.host.cache_dir) {
                    Some(alpha) => Some(alpha),
                    None => {
                        drop(renderer);
                        let job =
                            self.segment_subject(SegmentSubject { time_us: None, format: Some(args.format) }, state)?;
                        anyhow::bail!(
                            "MASK_NOT_READY: making the person's mask as job {}; wait with job action wait until done, then inspect_thumbnail again",
                            job["job_id"].as_str().unwrap_or_default()
                        )
                    }
                }
            }
        };
        let mut rendered = renderer.render_thumbnail(&project, thumbnail, &frame, mask.as_deref(), width)?;
        if args.safe_zones {
            media::shade_thumbnail_zones(&mut rendered.rgba, rendered.width, rendered.height, args.format);
        }
        let png = nuzky_engine::thumbnail::encode(&rendered, ImageKind::Png)?;
        let info = json!({"revision": state.stamp.revision,
            "format": args.format, "time_us": thumbnail.time_us, "image": thumbnail.image, "width": rendered.width, "height": rendered.height,
            "texts": texts(thumbnail, &rendered.hidden)});
        Ok(CallToolResult::success(vec![
            ContentBlock::text(info.to_string()),
            ContentBlock::image(BASE64_STANDARD.encode(png), "image/png"),
        ]))
    }

    /// A project image as Nuzky draws it, such as a logo, so an agent can look at it or hand it to an image generator.
    fn inspect_image(&self, args: InspectImage, state: &SessionState) -> Result<CallToolResult> {
        let size = args.size.unwrap_or(768);
        ensure!((96..=1536).contains(&size), "INVALID_ARGUMENTS: size must be 96..=1536");
        let project = self.media_project(&state.project);
        let asset = project
            .asset(&args.asset_id)
            .filter(|a| a.kind == nuzky_engine::model::AssetKind::Image)
            .with_context(|| format!("UNKNOWN_ASSET: {} is not an image of this project", args.asset_id))?;
        ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
        let still = Renderer::new().context("Starting frame renderer")?.still_within(&project, &asset.id, size)?;
        let (width, height) = (still.width, still.height);
        let png = nuzky_engine::thumbnail::encode_rgba(&still.data, width, height, ImageKind::Png)?;
        let (visible, colors) = media::image_colors(Path::new(&asset.path))?;
        let info = json!({"asset_id": asset.id, "name": asset.name, "width": width, "height": height,
            "visible": visible, "colors": colors});
        Ok(CallToolResult::success(vec![
            ContentBlock::text(info.to_string()),
            ContentBlock::image(BASE64_STANDARD.encode(png), "image/png"),
        ]))
    }

    /// Renders the thumbnail at its full size into a new file as a job, making the mask first when needed.
    fn export_timeline(&self, args: ExportTimeline, state: &SessionState) -> Result<Value> {
        ensure!(!state.read_only, "READ_ONLY: --allow-write is required to write an export");
        let out = self.export_path(&args.path)?;
        let format = crate::editors::Format::of(&out).context(
            "INVALID_ARGUMENTS: end path with .xml (Premiere Pro), .fcpxml (Final Cut Pro, DaVinci Resolve) or .otio (OpenTimelineIO)",
        )?;
        let out = export_file(&out)?;
        ensure!(
            out != self.project_path
                && !out.as_os_str().to_string_lossy().starts_with(&format!("{}.", self.project_path.display())),
            "Export cannot overwrite the project or its sidecars"
        );
        // Unknown, as when a file moved, only leaves the language out of the captions' names.
        let speech = transcript::heard_language(&state.project, &self.host.transcripts).ok().flatten();
        let exported =
            crate::editors::export(&state.project, &self.project_dir, format, &out, speech.as_deref(), false, false)?;
        let text = |path: &std::path::Path| path.to_string_lossy().into_owned();
        Ok(json!({
            "path": text(&exported.path),
            "editor": crate::editors::name(format),
            "captions": exported.captions.iter().map(|p| text(p)).collect::<Vec<_>>(),
            "left_out": exported.left_out,
        }))
    }

    fn export_thumbnail(&self, args: ExportThumbnail, state: &SessionState) -> Result<Value> {
        ensure!(!state.read_only, "READ_ONLY: --allow-write is required to write an export");
        let out = self.export_path(&args.path)?;
        let kind = ImageKind::of(&out).context("INVALID_ARGUMENTS: the path must end in .png, .jpg or .jpeg")?;
        ensure!(!out.exists(), "OUTPUT_EXISTS: choose a new export path");
        let out = export_file(&out)?;
        let project = self.media_project(&state.project);
        nuzky_engine::export::check_source_path(&project, &out)?;
        let thumbnail = thumbnail(&project, args.format)?.clone();
        cover_media(&project, &thumbnail)?;
        let models = nuzky_analysis::models_dir();
        if thumbnail.needs_mask() {
            vision_models::check(nuzky_vision::models::MASK, &self.vision_refused)?;
        }
        let cache = self.host.cache_dir.clone();
        let refused = self.vision_refused.clone();
        self.start_job(state, "export", move |cancel, progress| {
            if thumbnail.needs_mask() {
                vision_models::ensure(nuzky_vision::models::MASK, &refused, &cancel, &progress)?;
            }
            if thumbnail.image.is_none() {
                let around = nuzky_engine::enhance::around(&project, thumbnail.time_us);
                vision_models::prepare_mattes(&around, &cache, &refused, &cancel, &progress)?;
            }
            progress.set("rendering", None);
            let mut renderer = Renderer::new().context("Starting frame renderer")?;
            renderer.use_mattes(cache.clone(), Pending::Fail);
            renderer.wait_for_effects();
            let frame = renderer.thumbnail_frame_until(&project, &thumbnail, &cancel)?;
            let mask = match thumbnail.needs_mask() {
                false => None,
                true => Some(
                    nuzky_vision::subject_alpha(
                        &frame.data,
                        (frame.width, frame.height),
                        &models,
                        &cache,
                        &cancel,
                        &mut |phase| progress.set(mask_phase(phase), None),
                    )?
                    .0,
                ),
            };
            check_cancel(&cancel)?;
            progress.set("rendering", None);
            let rendered =
                renderer.render_thumbnail(&project, &thumbnail, &frame, mask.as_deref(), args.format.size().0)?;
            let bytes = nuzky_engine::thumbnail::encode(&rendered, kind)?;
            nuzky_engine::thumbnail::save(&out, &bytes, false, &cancel)?;
            let mut done = json!({"path": out, "format": args.format, "width": rendered.width, "height": rendered.height,
                "bytes": bytes.len(), "texts": texts(&thumbnail, &rendered.hidden)});
            if let Some(note) = nuzky_engine::thumbnail::left_out(&project, &thumbnail, renderer.effects_drawn_without()) {
                done["warning"] = json!(note);
            }
            Ok(done)
        })
    }

    /// Waits a while for the outlines a picture of the frames at `times` shows, so an agent that asked for several
    /// pictures at once gets them instead of an error for each. They are found first; those of the rest of the project
    /// follow in the background, which the preview and an export wait for.
    fn await_mattes(&self, project: &Project, state: &SessionState, times: &[i64]) -> Result<()> {
        let cache = &self.host.cache_dir;
        let measuring = !nuzky_engine::eyes::missing(cache, project).is_empty()
            || !nuzky_engine::stabilize::missing(cache, project).is_empty();
        let whole = || measuring || self.speakers_unmeasured(project);
        let ready = || {
            !whole()
                && nuzky_engine::matte::missing_at(cache, project, times).is_empty()
                && nuzky_engine::object::missing_at(cache, project, times).is_empty()
        };
        if ready() {
            return Ok(());
        }
        let Err(error) = self.require_mattes(project, state) else { return Ok(()) };
        let glance = if whole() { None } else { self.glance(project, state, times) };
        let Some(job) = glance.clone().or_else(|| self.host.jobs.running_id(MATTE)) else { return Err(error) };
        let waited = self.host.jobs.wait_for(&self.client.id, &job, MATTES_WITHIN, &self.closed);
        if ready() {
            return Ok(());
        }
        match glance {
            Some(job) if waited.is_ok_and(|job| job["status"] == "running") => Err(self.outline(job).into()),
            _ => self.require_mattes(project, state),
        }
    }

    /// Whether colour fields wait for outlines this computer can make: they are laid out by the speaker's whole shots when
    /// the run ends, so a look at single frames is not enough for them.
    fn speakers_unmeasured(&self, project: &Project) -> bool {
        let models = nuzky_vision::models::missing(nuzky_vision::models::BACKGROUND, &nuzky_analysis::models_dir());
        let unmade = |clip: &nuzky_engine::model::Clip| {
            let range = [(clip.start_us, clip.end_us())];
            !nuzky_engine::matte::missing_in(&self.host.cache_dir, project, &range).is_empty()
        };
        let mut clips = project.tracks.iter().filter(|track| !track.hidden).flat_map(|track| &track.clips);
        models.is_empty() && clips.any(|clip| unmeasured_fields(clip) && unmade(clip))
    }

    /// The job that finds the person only in the frames at `times`, started unless it runs. None when it ended without
    /// them or cannot start, such as while the app still asks the user for the models.
    fn glance(&self, project: &Project, state: &SessionState, times: &[i64]) -> Option<String> {
        let models = nuzky_analysis::models_dir();
        let cache = &self.host.cache_dir;
        let lacks = |set, needed: bool| needed && !nuzky_vision::models::missing(set, &models).is_empty();
        if lacks(nuzky_vision::models::BACKGROUND, !nuzky_engine::matte::missing_at(cache, project, times).is_empty())
            || lacks(nuzky_vision::models::OBJECT, !nuzky_engine::object::missing_at(cache, project, times).is_empty())
        {
            return None;
        }
        let mut glances = self.glances.lock().unwrap();
        let running = |job: &str| self.host.jobs.get_for(None, job, false).is_ok_and(|job| job["status"] == "running");
        let asked = (state.stamp.revision, times.to_vec());
        if let Some(job) = glances.get(&asked) {
            return Some(job.clone()).filter(|job| running(job));
        }
        glances.retain(|_, job| running(job));
        let (project, times, cache) = (project.clone(), times.to_vec(), self.host.cache_dir.clone());
        let started = self.start_job(state, GLANCE, move |cancel, progress| {
            nuzky_vision::matte::prepare_at(&project, &times, &cache, &models, &cancel, &mut |p| {
                progress.set("finding_the_person", Some(p))
            })?;
            Ok(json!({"prepared": true}))
        });
        let job = started.ok()?["job_id"].as_str()?.to_owned();
        glances.insert(asked, job.clone());
        Some(job)
    }

    /// How far the job that finds the person is.
    fn outline(&self, job: String) -> Outline {
        let now = self.host.jobs.get_for(None, &job, false).unwrap_or_default();
        let asking = now["phase"] == "waiting_for_user";
        let done = (!asking).then(|| (now["progress"].as_f64().unwrap_or(0.0) * 100.0) as u32);
        Outline { job, done }
    }

    /// Fails with `MATTE_NOT_READY` naming a job that finds the person in the frames the project's backgrounds
    /// show, when some are not found yet; a running one is named again instead of starting the work twice.
    fn require_mattes(&self, project: &Project, state: &SessionState) -> Result<()> {
        // A copy of an enhanced clip takes minutes; a look at the frames shows the original until it is made.
        let project = &nuzky_engine::enhance::off(project);
        let cache = self.host.cache_dir.clone();
        if nuzky_engine::matte::prepared(&cache, project) {
            return Ok(());
        }
        if !nuzky_engine::matte::missing(&cache, project).is_empty() {
            vision_models::check(nuzky_vision::models::BACKGROUND, &self.vision_refused)?;
        }
        if !nuzky_engine::object::missing(&cache, project).is_empty() {
            vision_models::check(nuzky_vision::models::OBJECT, &self.object_refused)?;
        }
        if !nuzky_engine::eyes::missing(&cache, project).is_empty() {
            vision_models::check(nuzky_vision::models::EYES, &self.vision_refused)?;
        }
        let job = match self.host.jobs.running_id(MATTE) {
            Some(job) => job,
            None => {
                let project = project.clone();
                let refused = self.vision_refused.clone();
                let started = self.start_job(state, MATTE, move |cancel, progress| {
                    vision_models::prepare_mattes(&project, &cache, &refused, &cancel, &progress)?;
                    Ok(json!({"prepared": true, "stabilized": media::stabilized(&project, &cache)}))
                })?;
                started["job_id"].as_str().unwrap_or_default().to_owned()
            }
        };
        Err(self.outline(job).into())
    }

    /// Where a video, a picture or a timeline the agent exports goes: a name alone into the user's Videos folder, as
    /// from the app, when the project is in Nuzky's own folder, which systems hide, else beside the project.
    fn export_path(&self, path: &str) -> Result<PathBuf> {
        if let Some(phone) = &self.phone {
            return phone.export_path(path);
        }
        let own =
            dunce::canonicalize(nuzky_session::store::data_dir()).is_ok_and(|own| self.project_dir.starts_with(own));
        let folder = videos_dir().filter(|_| own).unwrap_or_else(|| self.project_dir.clone());
        Ok(in_folder(&folder, path))
    }

    fn resolve(&self, path: &str) -> PathBuf {
        self.project_dir.join(path)
    }

    /// Puts the colour of the clip's screen in place of `auto` in chroma keys.
    fn find_screens(&self, edits: &mut [EditCmd]) -> Result<()> {
        for edit in edits {
            let EditCmd::UpdateClip { clip_id, chroma_key: Some(key), .. } = edit else { continue };
            let nuzky_engine::model::ChromaKey::Color { color, .. } = &mut **key else { continue };
            if color == "auto" {
                let project = self.media_project(&self.host.session.state()?.project);
                *color =
                    nuzky_engine::key::find_screen(&self.host.cache_dir, &project, clip_id)?.with_context(|| {
                        format!(
                            "SCREEN_NOT_FOUND: no green or blue screen fills enough of {clip_id}; look at it with \
                         inspect_frames and give the screen's colour as #rrggbb, or use background to cut out a person"
                        )
                    })?;
            } else {
                ensure!(
                    nuzky_engine::key::has_hue(nuzky_engine::model::parse_color(color)[..3].try_into()?),
                    "INVALID_COLOR: {color} is too grey for a screen; give a green, a blue or another strong colour"
                );
            }
        }
        Ok(())
    }

    /// The edits that let the wide footage of a tall video fill the frame and follow the face before its first colour
    /// fields, for the same batch: under fields a letterboxed speaker is tiny. Footage that anyone placed or cropped, and
    /// one blurred behind itself, stays as it is, as does all of it without the face model.
    fn fill_tall_frame(&self, run_id: &str, edits: &[EditCmd]) -> Result<Vec<EditCmd>> {
        const WITHIN: std::time::Duration = std::time::Duration::from_secs(90);
        if !edits.iter().any(|e| matches!(e, EditCmd::AddGraphic { scene, .. } if graphics::wants_head(scene)))
            || self.unfilled.lock().unwrap().as_deref() == Some(run_id)
            // The footage it would fill is that of the timeline open before the batch, not of the one the fields are on.
            || edits.iter().any(on_timelines)
        {
            return Ok(Vec::new());
        }
        let state = self.host.session.state()?;
        let revision = state.stamp.revision;
        let project = self.media_project(&state.project);
        let mut then = project.clone();
        for edit in edits.iter() {
            then.apply(edit.clone()).ok();
        }
        let (width, height) = (then.canvas.width, then.canvas.height);
        if width >= height || then.canvas.background_blur > 0.0 {
            return Ok(Vec::new());
        }
        let main = |p: &Project| {
            p.tracks
                .iter()
                .find(|t| t.id == nuzky_engine::edit::MAIN_TRACK)
                .map(|t| t.clips.clone())
                .unwrap_or_default()
        };
        let placed = |id: &str| main(&then).into_iter().find(|c| c.id == id);
        let wide: Vec<String> = main(&project)
            .into_iter()
            .filter(|clip| {
                let bars = project.clip_asset(clip).is_some_and(|a| {
                    a.kind == nuzky_engine::model::AssetKind::Video
                        && a.width as f64 / a.height.max(1) as f64 > 1.1 * width as f64 / height as f64
                });
                let untouched = |clip: &nuzky_engine::model::Clip| {
                    matches!(&clip.content, ClipContent::Media { transform, .. } if *transform == Default::default())
                        && clip.keyframes.is_empty()
                };
                bars && untouched(clip) && placed(&clip.id).is_none_or(|clip| untouched(&clip))
            })
            .map(|clip| clip.id)
            .collect();
        let models = nuzky_analysis::models_dir();
        if wide.is_empty()
            || !nuzky_vision::models::missing(nuzky_vision::models::REFRAME, &models).is_empty()
            || nuzky_vision::runtime::require().is_err()
        {
            return Ok(Vec::new());
        }
        *self.unfilled.lock().unwrap() = Some(run_id.to_owned());
        ensure!(self.host.jobs.running_id("reframe").is_none(), "another reframe is running");
        let found = Arc::new(Mutex::new(Vec::new()));
        let into = found.clone();
        let cache = self.host.cache_dir.clone();
        let started =
            self.host.start_job(&self.client.id, Some(run_id), "reframe", state.stamp, move |cancel, progress| {
                let mut told = |p| progress.set("following_the_face", Some(p));
                let result = nuzky_vision::reframe::reframe(
                    &project,
                    &models,
                    (width, height),
                    Some(&wide),
                    &cache,
                    &cancel,
                    &mut told,
                )?;
                *into.lock().unwrap() = result.commands;
                Ok(json!({"format": "9:16"}))
            })?;
        let job = started["job_id"].as_str().unwrap_or_default();
        let ended = self.host.jobs.wait_for(&self.client.id, job, WITHIN, &self.closed)?;
        if ended["status"] == "running" {
            self.host.jobs.get_for(Some(&self.client.id), job, true)?;
            anyhow::bail!("following the face took too long");
        }
        ensure!(ended["status"] == "done", "following the face ended as {}", ended["status"]);
        let commands = std::mem::take(&mut *found.lock().unwrap());
        let unchanged_meanwhile = self.host.session.state()?.stamp.revision == revision;
        ensure!(unchanged_meanwhile, "the project changed while following the face");
        *self.unfilled.lock().unwrap() = None;
        Ok(commands)
    }

    /// Writes into new colour fields where the speaker's head is, which their layout and their crop of the footage follow.
    /// Without the person model they keep a usual place for it. The outlines are made here, so inspect_frames finds them.
    fn find_heads(&self, run_id: &str, fill: &[EditCmd], edits: &mut [EditCmd]) -> Result<()> {
        /// How long an answer waits for the heads.
        const HEADS_WITHIN: std::time::Duration = std::time::Duration::from_secs(120);
        let wants = |e: &EditCmd| matches!(e, EditCmd::AddGraphic { scene, .. } if graphics::wants_head(scene));
        if !edits.iter().any(wants) {
            return Ok(());
        }
        let state = self.host.session.state()?;
        let mut project = self.media_project(&state.project);
        for edit in fill {
            project.apply(edit.clone())?;
        }
        // Each with the timeline it goes on, which the batch may open on its way.
        let mut wanted: Vec<(usize, (i64, i64), String)> = Vec::new();
        for (k, edit) in edits.iter().enumerate() {
            if let EditCmd::AddGraphic { start_us, duration_us, .. } = edit
                && wants(edit)
            {
                let long = duration_us.unwrap_or(4_000_000);
                wanted.push((k, (*start_us, start_us + long), project.open_timeline().0.to_owned()));
            }
            // An edit that cannot be applied fails the batch right after this.
            project.apply(edit.clone()).ok();
        }
        let cache = self.host.cache_dir.clone();
        type Ranges = Vec<(i64, i64)>;
        let mut timelines: Vec<(String, Project, Ranges)> = Vec::new();
        for (_, range, on) in &wanted {
            match timelines.iter_mut().find(|(id, ..)| id == on) {
                Some((.., ranges)) => ranges.push(*range),
                // One the batch deletes again needs no heads.
                None => timelines.extend(project.viewing(on).ok().map(|view| (on.clone(), view, vec![*range]))),
            }
        }
        let missing = || -> Vec<_> {
            timelines
                .iter()
                .flat_map(|(_, view, ranges)| nuzky_engine::matte::missing_in(&cache, view, ranges))
                .collect()
        };
        // Asking the user for the model takes as long as they do; `lay_out_round_speakers` then does this later.
        let models = nuzky_vision::models::missing(nuzky_vision::models::BACKGROUND, &nuzky_analysis::models_dir());
        if !missing().is_empty() && models.is_empty() && nuzky_vision::runtime::require().is_ok() {
            if let Some(job) = self.host.jobs.running_id(MATTE) {
                self.host.jobs.wait_for(&self.client.id, &job, MATTES_WITHIN, &self.closed).ok();
            }
            let views: Vec<Project> = timelines.iter().map(|(_, view, _)| view.clone()).collect();
            let (refused, dir) = (self.vision_refused.clone(), cache.clone());
            let started =
                self.host.start_job(&self.client.id, Some(run_id), MATTE, state.stamp, move |cancel, progress| {
                    for view in &views {
                        vision_models::prepare_mattes(view, &dir, &refused, &cancel, &progress)?;
                    }
                    Ok(json!({"prepared": true}))
                });
            let until = std::time::Instant::now() + HEADS_WITHIN;
            let closed = || self.closed.load(Ordering::Acquire);
            let look = || {
                while started.is_ok()
                    && self.host.jobs.running_id(MATTE).is_some()
                    && !missing().is_empty()
                    && !closed()
                    && std::time::Instant::now() < until
                {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            };
            nuzky_session::turns::let_go(closed, look, |()| true);
        }
        for (k, range, on) in wanted {
            let EditCmd::AddGraphic { scene, .. } = &mut edits[k] else { continue };
            let Some((_, view, _)) = timelines.iter().find(|(id, ..)| *id == on) else { continue };
            graphics::fields::keep_shots(
                &mut scene["fields"],
                &nuzky_engine::render::shots_over(view, &cache, &[range]),
            );
        }
        Ok(())
    }

    /// Lays out the colour fields of a run that were added before the speaker could be found, now that their outline is
    /// made; what is not made yet leaves them as they are.
    fn lay_out_round_speakers(&self, run_id: &str) -> Result<()> {
        let project = self.media_project(&self.host.session.state()?.project);
        let cache = &self.host.cache_dir;
        let found = project.tracks.iter().flat_map(|t| &t.clips).filter_map(|clip| {
            let ClipContent::Graphic { scene, .. } = &clip.content else { return None };
            let range = [(clip.start_us, clip.end_us())];
            if !unmeasured_fields(clip) || !nuzky_engine::matte::missing_in(cache, &project, &range).is_empty() {
                return None;
            }
            let mut fields = scene["fields"].clone();
            graphics::fields::keep_shots(&mut fields, &nuzky_engine::render::shots_over(&project, cache, &range));
            let set: std::collections::BTreeMap<String, Value> = ["head", "shots"]
                .into_iter()
                .filter_map(|key| Some((format!("fields.{key}"), fields.get(key)?.clone())))
                .collect();
            (!set.is_empty()).then(|| EditCmd::UpdateGraphic {
                clip_id: clip.id.clone(),
                scene: None,
                set: Some(set),
                values: None,
                cues: None,
            })
        });
        let edits: Vec<EditCmd> = found.collect();
        if !edits.is_empty() {
            let any = Expect::default();
            self.host.session.apply_edits(run_id, "speakers-found", edits, any)?;
        }
        Ok(())
    }

    /// What is wrong with the other new graphics of a batch refused for `first`, so they are all fixed in one answer.
    fn broken_graphics(&self, edits: &[EditCmd], first: &str) -> String {
        let Ok(state) = self.host.session.state() else { return String::new() };
        let wrong = edits.iter().enumerate().filter(|(_, e)| matches!(e, EditCmd::AddGraphic { .. })).filter_map(
            |(k, edit)| {
                let why = format!("{:#}", state.project.clone().apply(edit.clone()).err()?);
                let why = why.split_once("GRAPHIC_BROKEN: ")?.1.to_owned();
                (!first.contains(&why)).then(|| format!("; edits[{k}]: {why}"))
            },
        );
        wrong.collect()
    }

    pub(crate) fn media_project(&self, project: &Project) -> Project {
        with_full_paths(project, &self.project_dir)
    }
}

fn mask_phase(phase: nuzky_vision::mask::Phase) -> &'static str {
    match phase {
        nuzky_vision::mask::Phase::Rendering => "rendering",
        nuzky_vision::mask::Phase::Waiting => "waiting_for_other_mask",
        nuzky_vision::mask::Phase::Loading => "loading_model",
        nuzky_vision::mask::Phase::Segmenting => "segmenting",
    }
}

/// `project` with the paths of its media from `dir`, the folder it lies in.
pub(crate) fn with_full_paths(project: &Project, dir: &Path) -> Project {
    let mut project = project.clone();
    for asset in &mut project.assets {
        asset.path = dir.join(&asset.path).to_string_lossy().into_owned();
    }
    project
}

/// An agent that read sentences knows a word's sentence, not its number: the number the sentence starts with means the
/// word it expects there when that is said once in the sentence. Any other number means its own word alone.
fn word_fixes(derived: &transcript::Derived, corrections: &[WordFix]) -> Vec<(usize, String, Option<String>)> {
    let sentences = transcript::sentences(&derived.words);
    let meant = |fix: &WordFix| {
        let expected = fix.expected.as_deref()?.trim();
        let reads = |i: &usize| derived.words[*i].text.trim() == expected;
        let [from, to] = *sentences.iter().find(|[from, _]| *from == fix.i)?;
        let mut said = (from..=to).filter(reads);
        said.next().filter(|_| said.next().is_none())
    };
    corrections.iter().map(|c| (meant(c).unwrap_or(c.i), c.text.clone(), c.expected.clone())).collect()
}

/// The format of rough_cut that shows the whole picture instead of reframing it.
const WIDE: &str = "16:9";

/// The width and height of a wide canvas with the short side `canvas` has.
fn wide(canvas: &Canvas) -> (u32, u32) {
    let height = canvas.width.min(canvas.height);
    (2 * (height as f64 * 16.0 / 9.0 / 2.0).round() as u32, height)
}

/// The width and height reframing to `format` gives a canvas with the short side `canvas` has.
fn narrow(canvas: &Canvas, format: &str) -> Result<(u32, u32)> {
    let short = canvas.width.min(canvas.height);
    Ok(match format {
        "9:16" => (short, 2 * (short as f64 * 16.0 / 9.0 / 2.0).round() as u32),
        "4:5" => (short, 2 * (short as f64 * 5.0 / 4.0 / 2.0).round() as u32),
        "1:1" => (short, short),
        _ => anyhow::bail!("INVALID_ARGUMENTS: format is \"9:16\", \"4:5\" or \"1:1\""),
    })
}

/// Refuses to widen a canvas whose footage was cropped or doubled to fill the shape it has: it would stay so on the wide
/// one, and only the user or the agent knows which of its zooms, masks and moves are to stay.
fn check_unframed(project: &Project) -> Result<()> {
    let canvas = &project.canvas;
    let (width, height) = wide(canvas);
    let framed = |clip: &Clip| {
        let ClipContent::Media { asset_id, .. } = &clip.content else { return false };
        project.asset(asset_id).filter(|asset| asset.kind != AssetKind::Audio).is_some_and(|asset| {
            layout::fills(canvas, asset, &layout::base(clip)) && !layout::fills(canvas, asset, &Transform::default())
                || !layout::stack_copies(project, std::slice::from_ref(&clip.id)).is_empty()
        })
    };
    let clips = || project.tracks.iter().flat_map(|track| &track.clips).filter(|clip| !clip.layer);
    ensure!(
        (width, height) == (canvas.width, canvas.height) || !clips().any(framed),
        "FOOTAGE_FRAMED: footage was cropped or stacked to fill the {}x{} canvas. Show it whole in a run of its own first, with apply_edits setLayout {{width: {width}, height: {height}, layout: \"fade\"}} and overlays by updateClip, then call rough_cut again",
        canvas.width,
        canvas.height
    );
    Ok(())
}

/// What rough_cut says of words given up and said again that it was not told to cut.
const SLIPS_LEFT: &str = "Given up and said again right after, and still in the video. Unless the user wants them kept, undo_run this rough cut and call it again with them in delete too";

/// What rough_cut says when it left the bars of `leaves_bars` in.
const BARS_LEFT: &str = "The footage does not fill the canvas, so black bars show. Unless the user wants them, undo this rough cut and call it again with format";

/// Whether every video on the main track is wide where the canvas is not, or the other way round, and nobody has framed
/// it yet, as in a new vertical project.
fn leaves_bars(project: &Project) -> bool {
    let canvas = &project.canvas;
    let main = project.tracks.iter().find(|track| track.kind == TrackKind::Video);
    let mut videos = main
        .into_iter()
        .flat_map(|track| &track.clips)
        .filter_map(|clip| match &clip.content {
            ClipContent::Media { asset_id, .. } => Some((clip, project.asset(asset_id)?)),
            _ => None,
        })
        .filter(|(_, asset)| asset.kind == AssetKind::Video)
        .peekable();
    canvas.background_blur <= 0.0
        && videos.peek().is_some()
        && videos.all(|(clip, asset)| {
            (asset.width > asset.height) != (canvas.width > canvas.height)
                && layout::base(clip) == Transform::default()
                && layout::stack_copies(project, std::slice::from_ref(&clip.id)).is_empty()
        })
}

/// The format `reframe` takes for `preset`, when the canvas has its shape already.
fn reel_shape(preset: Delivery, canvas: &Canvas) -> Option<&'static str> {
    let (across, down) = preset.aspect();
    let format = match (across, down) {
        (9, 16) => "9:16",
        (4, 5) => "4:5",
        (1, 1) => "1:1",
        _ => return None,
    };
    (canvas.width * down == canvas.height * across).then_some(format)
}

/// The name build_captions gives the project: the one asked for, only while the project has its first name.
fn untitled_name<'a>(project: &Project, asked: Option<&'a str>) -> Result<Option<&'a str>> {
    let Some(name) = asked.map(str::trim).filter(|name| !name.is_empty()) else { return Ok(None) };
    if project.name != nuzky_engine::model::UNTITLED_PROJECT {
        return Ok(None);
    }
    ensure!(name.chars().count() <= 80, "INVALID_ARGUMENTS: project_name is at most 80 characters");
    Ok(Some(name))
}

/// The captions build_captions makes from the stored words of `project` (`media` is the same with full paths), and
/// the creator's style it read. It never transcribes and never waits for sound: it reads only the stored transcripts,
/// the prepared sound, the creator's style and the saved caption styles, so a plugin may ask for it too.
pub(crate) fn caption_plan(
    args: &Captions,
    project: &Project,
    media: &Project,
    (transcripts, cache): (&nuzky_session::transcripts::TranscriptStore, &Path),
    stopped: &dyn Fn() -> bool,
) -> Result<(EditCmd, crate::style::Defaults)> {
    let scope = args.clip_ids.as_deref().map(|ids| transcript::clip_ranges(project, ids)).transpose()?;
    let needed = scope.as_deref().map(|ranges| transcript::heard_assets_in(project, ranges));
    let derived = transcript::derive(media, transcripts)?;
    ensure!(
        derived.untranscribed.iter().all(|id| needed.as_ref().is_some_and(|needed| !needed.contains(id))),
        "TRANSCRIPT_MISSING: transcribe all heard assets before captions"
    );
    transcript::ensure_drawn(transcript::spoken_language(&derived).as_deref())?;
    captions_of(args, project, media, (&derived, &derived.caption_words()), scope.as_deref(), cache, stopped)
}

/// `caption_plan` from the words `derived` has that start in `scope`, whatever else is heard there. `shown` are the same
/// words as captions show them, which depends on what is said before them.
pub(crate) fn captions_of(
    args: &Captions,
    project: &Project,
    media: &Project,
    (derived, shown): (&transcript::Derived, &[nuzky_engine::speech::TimelineWord]),
    scope: Option<&[TimeRange]>,
    cache: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<(EditCmd, crate::style::Defaults)> {
    ensure!(!stopped(), "CANCELLED: job cancelled");
    let language = transcript::spoken_language(derived);
    let mut from = crate::style::Defaults::read(project);
    let choices = crate::caption_choices::choose(args, project, &mut from)?;
    let energy = nuzky_analysis::prepared_word_energy(media, &derived.words, &derived.sources, cache)?;
    ensure!(!stopped(), "CANCELLED: job cancelled");
    let keys = nuzky_analysis::key_words(&derived.words, &energy);
    let look = transcript::in_language(choices.look, language);
    let (edit, _) = transcript::caption_edit_in(shown, &keys, project, look, choices.grouping, scope, choices.place)?;
    Ok((edit, from))
}

fn guide_text(arguments: Value, whose: &Whose) -> Result<CallToolResult> {
    let args: GetGuide = parse(arguments)?;
    let mut parts = Vec::new();
    if !args.topics.is_empty() || args.edits.is_empty() {
        let text = crate::guide::read(&args.topics)?;
        parts.push(crate::guide::with_covers(&args.topics, text, &whose.style()));
    }
    if !args.edits.is_empty() {
        parts.push(crate::edit_types(&args.edits)?);
    }
    Ok(CallToolResult::success(vec![ContentBlock::text(parts.join("\n\n"))]))
}

/// The guide needs no project, so the server answers it itself, also while no app has one open.
pub(crate) fn guide(arguments: Value, whose: &Whose) -> CallToolResult {
    guide_text(arguments, whose)
        .unwrap_or_else(|e| CallToolResult::error(vec![ContentBlock::text(error_message(format!("{e:#}")))]))
}

/// Writes `bytes` to a file that must not exist yet, so nothing of the user's is replaced, and leaves no half file
/// behind when writing fails.
fn write_new(out: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(out).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            anyhow!("OUTPUT_EXISTS: {} already exists; choose a new path", out.display())
        } else {
            anyhow!(error).context(format!("Writing {}", out.display()))
        }
    })?;
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|error| {
        let _ = std::fs::remove_file(out);
        anyhow!(error).context(format!("Writing {}", out.display()))
    })
}

/// The tools that write one timeline to a file and leave the project alone.
const EXPORTS: &[&str] = &["export_video", "export_timeline", "export_thumbnail"];
/// The tools that work on a timeline that is not open when `timeline` names it.
const LOOKS: &[&str] =
    &["get_state", "get_transcript", "get_cuts", "get_chapters", "inspect_frames", "inspect_thumbnail"];

pub(crate) fn takes_timeline(name: &str) -> bool {
    LOOKS.contains(&name) || EXPORTS.contains(&name)
}

/// Takes `timeline` out of the arguments and has a tool that only looks or exports work on it, while the app goes on
/// showing the open one. Any other tool works on the open one, so another name is an error that says how to open it.
fn look_at_timeline(name: &str, arguments: &mut Value, state: &mut SessionState) -> Result<()> {
    let asked = arguments.as_object_mut().and_then(|a| a.remove("timeline")).filter(|asked| !asked.is_null());
    let Some(asked) = asked else { return Ok(()) };
    let asked = asked.as_str().context("INVALID_ARGUMENTS: timeline is the id or the name of a timeline")?;
    let id = state.project.find_timeline(asked)?;
    if id == state.project.open_timeline().0 {
        return Ok(());
    }
    ensure!(
        takes_timeline(name),
        "TIMELINE_NOT_OPEN: {name} works on the open timeline “{}”; open “{asked}” first with apply_edits {{\"type\":\"openTimeline\",\"timelineId\":\"{id}\"}} in your run",
        state.project.open_timeline().1
    );
    state.project.open(&id)?;
    state.speech_layout_key = nuzky_engine::speech::speech_layout_key(&state.project);
    (state.selection, state.playhead_us) = (Vec::new(), 0);
    Ok(())
}

/// The timeline an answer about `project` is about, once there is more than one to mean.
fn timeline_meant(project: &Project) -> Option<Value> {
    let (id, name) = project.open_timeline();
    project.has_timelines().then(|| json!({"id": id, "name": name}))
}

/// Whether the edit is about the project's timelines rather than what is on the open one.
pub(crate) fn on_timelines(edit: &EditCmd) -> bool {
    matches!(
        edit,
        EditCmd::AddTimeline { .. }
            | EditCmd::DuplicateTimeline { .. }
            | EditCmd::RenameTimeline { .. }
            | EditCmd::MoveTimeline { .. }
            | EditCmd::DeleteTimeline { .. }
            | EditCmd::OpenTimeline { .. }
            | EditCmd::CopyClipsToTimeline { .. }
    )
}

/// get_state's answer, which is also the project a plugin reads.
fn leave_out_unread(track: &mut nuzky_engine::model::Track) {
    for clip in &mut track.clips {
        clip.reading = None;
        if let ClipContent::Text { style, .. } = &mut clip.content {
            style.even_lines = false;
        }
    }
}

pub(crate) fn state_value(state: &SessionState, args: State) -> Result<Value> {
    if let Some(range) = args.range {
        ensure!(
            range.start_us >= 0 && range.end_us > range.start_us,
            "INVALID_RANGE: invalid half-open timeline range"
        );
    }
    let mut project = state.project.clone();
    for track in &mut project.tracks {
        track.clips.retain(|clip| {
            args.range.is_none_or(|r| clip.start_us < r.end_us && clip.end_us() > r.start_us)
                && args.clip_ids.as_ref().is_none_or(|ids| ids.contains(&clip.id))
        });
        leave_out_unread(track);
    }
    let mut value = serde_json::to_value(state)?;
    let object = value.as_object_mut().context("Invalid state")?;
    object.remove("project");
    object.insert("name".into(), json!(project.name));
    object.insert("canvas".into(), json!(project.canvas));
    object.insert("assets".into(), json!(project.assets));
    object.insert("tracks".into(), json!(project.tracks));
    object.insert("thumbnails".into(), json!(project.thumbnails));
    object.insert("reel_candidates".into(), json!(project.reel_candidates));
    object.insert("imported".into(), json!(project.imported));
    if !project.script.is_empty() {
        object.insert("script".into(), json!(project.script));
    }
    let whose = Whose::of(&project);
    if let Some(team) = &project.team {
        let note = match whose {
            Whose::Team(_) => {
                "This video is made for the team: its style wins over the template and over the creator's own style, which holds only where the team says nothing. text_styles, search_sounds, list_templates and list_team_images give the team's things."
            }
            Whose::Personal => {
                "The account signed in is not in this team, so the creator's own style and library hold here, as in a personal video."
            }
        };
        object.insert("team".into(), json!({"name": team.name, "note": note}));
    }
    object.insert("style".into(), json!(whose.fingerprint()));
    if let Some(template) = &project.template {
        let (text, note) = match whose {
            Whose::Team(_) => (
                nuzky_analysis::style::in_a_team(&template.text),
                "This project is cut like this template: follow it where the team's style says nothing; it wins over everything of the creator's own style. Take only how it is edited, never anything of that video.",
            ),
            Whose::Personal => (
                template.text.clone(),
                "This project is cut like this template: where it gives a rule or a number, follow it instead of the creator's style; the creator's own rules (Your rules) still win. Take only how it is edited, never anything of that video.",
            ),
        };
        object.insert(
            "template".into(),
            json!({"name": template.name, "rules": template.summaries, "text": text, "note": note}),
        );
    }
    let empty: Vec<Value> = state
        .project
        .empty_shots()
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"shot": i + 1, "clip_id": c.id, "start_us": c.start_us, "duration_us": c.duration_us}))
        .collect();
    if !empty.is_empty() {
        object.insert("empty_shots".into(), json!(empty));
        object.insert(
            "empty_shots_note".into(),
            json!("This project was made from a template and these shots wait for the user's footage. Fill them with use_template(shots)."),
        );
    }
    if let Some(look) = &project.caption_look {
        object.insert("caption_look".into(), json!(look));
    }
    object.insert("unlinked".into(), json!(project.unlinked));
    if state.project.has_timelines() {
        let timelines: Vec<Value> = state
            .project
            .list_timelines()
            .iter()
            .map(|t| {
                json!({"id": t.id, "name": t.name, "open": t.open, "canvas": [t.width, t.height], "fps": t.fps,
                    "duration_us": t.duration_us, "clips": t.clips})
            })
            .collect();
        object.insert("timelines".into(), json!(timelines));
    }
    object.insert("duration_us".into(), json!(state.project.duration_us()));
    object.insert("caption_stats".into(), caption_stats(&state.project));
    object.insert("missing_fonts".into(), json!(crate::fonts::missing(crate::fonts::families(&state.project))));
    let effects = nuzky_engine::plugin_effects::issues(&state.project);
    if !effects.is_empty() {
        let issues: Vec<Value> = effects
            .iter()
            .map(|i| {
                let mut issue = json!({"plugin": i.plugin, "effect": i.effect, "clip_ids": i.clip_ids,
                    "message": i.sentence()});
                if i.transition {
                    issue["transition"] = json!(true);
                }
                if !i.version.is_empty() {
                    issue["version"] = json!(i.version);
                }
                if let Some(installed) = &i.installed {
                    issue["installed_version"] = json!(installed);
                }
                issue
            })
            .collect();
        object.insert("effect_issues".into(), json!(issues));
    }
    let graphics = nuzky_engine::graphics::issues(&state.project);
    if !graphics.is_empty() {
        let issues: Vec<Value> =
            graphics.iter().map(|(clip, message)| json!({"clip_id": clip, "message": message})).collect();
        object.insert("graphic_issues".into(), json!(issues));
    }
    object.insert("filtered".into(), json!(args.range.is_some() || args.clip_ids.is_some()));
    Ok(value)
}

/// Whether the clip has colour fields that were added before the speaker's head could be found.
fn unmeasured_fields(clip: &nuzky_engine::model::Clip) -> bool {
    let ClipContent::Graphic { scene, .. } = &clip.content else { return false };
    graphics::wants_head(scene) && ["head", "shots"].iter().all(|key| scene["fields"].get(key).is_none())
}

/// A graphic's clip without its scene, which its writer knows and which may be longer than the rest of the state: its
/// name, its inputs and how to read the whole.
fn name_scene(clip: &mut Value) {
    let Some(scene) = clip.pointer_mut("/content/scene").filter(|scene| scene["scene_omitted"].is_null()) else {
        return;
    };
    let mut short = json!({"scene_omitted": "read it with get_state(clip_ids)"});
    for key in ["name", "inputs"] {
        if let Some(value) = scene.get(key) {
            short[key] = value.clone();
        }
    }
    *scene = short;
}

/// `name_scene` of a graphic with a 3D part, whose objects are most of a state, with each of them as
/// `updateGraphic.set` finds it: `#lamp` by its id, else `[4]` by its place in `three.objects`, what it is, its colour
/// and text, and the ids inside a group. An agent that did not write the scene then need not read it to change a part.
fn outline_3d(clip: &mut Value) {
    let Some(scene) = clip.pointer("/content/scene").filter(|scene| scene["three"].is_object()) else { return };
    let mut listed = Vec::new();
    for (at, object) in scene["three"]["objects"].as_array().into_iter().flatten().enumerate() {
        let mut said = match object["id"].as_str() {
            Some(id) => format!("#{id}"),
            None => format!("[{at}]"),
        };
        for key in ["type", "color", "text"] {
            if let Some(what) = object[key].as_str() {
                said.push(' ');
                said.extend(what.chars().take(30));
            }
        }
        let mut inside = Vec::new();
        object["children"].as_array().into_iter().flatten().for_each(|child| ids_in(child, &mut inside));
        listed.push(if inside.is_empty() { said } else { format!("{said} ({})", inside.join(", ")) });
    }
    let mut flat = Vec::new();
    [&scene["root"], &scene["portrait"]].into_iter().for_each(|part| ids_in(part, &mut flat));
    let whole = format!("set \"#id.color\" changes a part; to rebuild it, read get_state(clip_ids: [{}])", clip["id"]);
    name_scene(clip);
    let short = &mut clip["content"]["scene"];
    short["scene_omitted"] = json!(whole);
    short["object_count"] = json!(listed.len());
    short["three.objects"] = json!(listed);
    if !flat.is_empty() {
        short["ids"] = json!(flat);
    }
}

fn has_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map.contains_key(key) || map.values().any(|value| has_key(value, key)),
        Value::Array(list) => list.iter().any(|value| has_key(value, key)),
        _ => false,
    }
}

fn ids_in(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let (Some(id), true) = (map.get("id").and_then(Value::as_str), map.contains_key("type")) {
                out.push(format!("#{id}"));
            }
            map.values().for_each(|value| ids_in(value, out));
        }
        Value::Array(list) => list.iter().for_each(|value| ids_in(value, out)),
        _ => {}
    }
}

fn ensure_file(path: &Path) -> Result<()> {
    if path.is_file() {
        return Ok(());
    }
    match nuzky_agent::hidden(path) {
        Some(hidden) => anyhow::bail!(hidden),
        None => anyhow::bail!("MEDIA_MISSING: {}", path.display()),
    }
}

/// The user's Videos folder; Linux without desktop folders names none.
fn videos_dir() -> Option<PathBuf> {
    dirs::video_dir().or_else(|| dirs::home_dir().map(|home| home.join("Videos")))
}

/// `path` from `folder`. An agent that names the folder the panel started it in means no place of the user's, and a file
/// there would be lost, so it goes into `folder` under its name.
fn in_folder(folder: &Path, path: &str) -> PathBuf {
    let out = folder.join(path);
    match out.file_name() {
        Some(name) if nuzky_agent::in_work_dir(&out) => folder.join(name),
        _ => out,
    }
}

/// The new file an agent asks for, in a folder that exists and where the user finds it.
fn export_file(out: &Path) -> Result<PathBuf> {
    if let Some(hidden) = nuzky_agent::hidden(out) {
        anyhow::bail!(hidden);
    }
    let parent = out.parent().context("Output has no parent")?;
    if videos_dir().is_some_and(|videos| videos == parent) {
        std::fs::create_dir_all(parent).context("Creating the Videos folder")?;
    }
    let parent = dunce::canonicalize(parent).context("Export directory must exist")?;
    Ok(parent.join(out.file_name().context("Output needs a filename")?))
}

/// An image Codex generated, copied into Nuzky's own folder, since a project should not depend on Codex's home;
/// any other file as it is. Codex saves them as `<its home>/generated_images/<thread>/<call>.png`, and the agent
/// that imports one may use another home than this process knows, so the path's shape tells.
fn kept(path: PathBuf) -> Result<PathBuf> {
    let (Some(file), Some(thread)) = (path.file_name(), path.parent().and_then(Path::file_name)) else {
        return Ok(path);
    };
    let generated =
        path.parent().and_then(Path::parent).and_then(Path::file_name).is_some_and(|n| n == "generated_images");
    if !generated || path.extension().is_none_or(|e| e != "png") {
        return Ok(path);
    }
    let bytes = std::fs::read(&path).context("Reading the generated image")?;
    let mut copy = crate::sounds::data_dir().join("generated-images").join(thread).join(file);
    // Another image under the same names keeps the copy a project may already use.
    if copy.is_file() && std::fs::read(&copy).ok().as_deref() != Some(bytes.as_slice()) {
        copy.set_file_name(format!("{}-{}", new_id(), file.to_string_lossy()));
    }
    if !copy.is_file() {
        crate::sounds::publish(&copy, |out| Ok(std::io::Write::write_all(out, &bytes)?))?;
    }
    dunce::canonicalize(&copy).context("Resolving media path")
}

/// Agents add media as existing local files, as import_media does; projects may keep missing ones. Relinked media
/// is the file as relink_media reads it.
fn check_new_assets(edits: &[EditCmd]) -> Result<()> {
    for edit in edits {
        match edit {
            EditCmd::AddAssets { assets } => {
                for asset in assets {
                    nuzky_session::local_media_path(&asset.path)?;
                    ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
                }
            }
            EditCmd::RelinkAssets { .. } => anyhow::bail!("INVALID_ARGUMENTS: relink missing media with relink_media"),
            EditCmd::UseTemplate { .. } => anyhow::bail!("INVALID_ARGUMENTS: use a template with use_template"),
            EditCmd::ReplaceSpeech { .. } => {
                anyhow::bail!("INVALID_ARGUMENTS: change what a clip says with add_speech and its clip_id")
            }
            _ => {}
        }
    }
    Ok(())
}

/// The files a cover is drawn from are there: its image, or the timeline's media, and the images on it.
fn cover_media(project: &Project, thumbnail: &Thumbnail) -> Result<()> {
    match thumbnail.image.as_deref().and_then(|id| project.asset(id)) {
        Some(image) => ensure!(Path::new(&image.path).is_file(), "MEDIA_MISSING: {}", image.path),
        None => media::check_media(project)?,
    }
    for image in thumbnail.overlays.iter().filter_map(|o| project.asset(&o.asset_id)) {
        ensure!(Path::new(&image.path).is_file(), "MEDIA_MISSING: {}", image.path);
    }
    Ok(())
}

fn thumbnail(project: &Project, format: ThumbnailFormat) -> Result<&Thumbnail> {
    project.thumbnail(format).with_context(|| {
        format!("THUMBNAIL_MISSING: the project has no {} thumbnail; apply_edits setThumbnail first", json!(format))
    })
}

/// Each text with the share of it the person covers.
fn texts(thumbnail: &Thumbnail, hidden: &[f32]) -> Value {
    let round = |share: f32| (share * 1000.0).round() / 1000.0;
    json!(
        thumbnail
            .texts
            .iter()
            .zip(hidden)
            .map(|(t, &h)| json!({"text": t.text, "behind": t.behind, "hidden": round(h)}))
            .collect::<Vec<_>>()
    )
}

/// Built-in sounds of the kind, and the user's own, those added from YouTube or made by AI, first, then a page from online; offline
/// those still come back.
/// The team's sounds come first and apart, in a project of a team.
fn search_sounds(args: SearchSounds, whose: &Whose) -> Result<Value> {
    let ours = match args.page.unwrap_or(1) == 1 && args.license.is_none() {
        true => team_things::sounds(whose, args.kind, &args.query),
        false => Vec::new(),
    };
    let found = library_sounds(args);
    if ours.is_empty() {
        return found;
    }
    let mut answer = json!({"team_sounds": ours});
    match found {
        Ok(Value::Object(found)) => answer.as_object_mut().context("Invalid sounds")?.extend(found),
        Ok(_) => {}
        Err(error) => answer["online_error"] = json!(format!("{error:#}")),
    }
    Ok(answer)
}

fn library_sounds(args: SearchSounds) -> Result<Value> {
    use crate::sounds::{built_in, search};
    // Without the user's settings, effects come from Openverse and YouTube rights count as not confirmed.
    let settings_error = crate::sounds::settings_error();
    let said = |mut result: Value| {
        if let Some(error) = &settings_error {
            result["settings_error"] = json!(error);
        }
        result
    };
    if crate::youtube::is_link(&args.query) {
        let sound = crate::sounds::link(&args.query)?;
        let rights_confirmed = crate::sounds::settings().youtube_rights;
        return Ok(said(
            json!({"sounds": [sound], "more": false, "online": "YouTube", "rights_confirmed": rights_confirmed}),
        ));
    }
    let page = args.page.unwrap_or(1);
    let mut sounds = Vec::new();
    if page == 1 && args.license != Some(nuzky_engine::model::License::CcBy) {
        sounds.extend(built_in(&args.query).into_iter().filter(|s| s.kind == args.kind));
    }
    if page == 1 && args.license.is_none() {
        let query = args.query.trim().to_lowercase();
        sounds.extend(
            crate::sounds::downloaded()
                .into_iter()
                .filter(|s| s.kind == args.kind)
                .filter(|s| s.title.to_lowercase().contains(&query) || s.author.to_lowercase().contains(&query)),
        );
    }
    if args.query.trim().is_empty() {
        return Ok(json!({"sounds": sounds, "more": false}));
    }
    match search(&args.query, args.kind, args.license, page) {
        Ok(found) => {
            sounds.extend(found.sounds);
            Ok(said(json!({"sounds": sounds, "more": found.more, "online": found.service})))
        }
        Err(error) if !sounds.is_empty() => {
            Ok(said(json!({"sounds": sounds, "more": false, "online_error": format!("{error:#}")})))
        }
        Err(error) => Err(error),
    }
}

fn owns_run(state: &SessionState, id: &str) -> Result<()> {
    ensure!(!state.read_only, "READ_ONLY: restart with --allow-write");
    ensure!(state.open_run.as_ref().is_some_and(|r| r.run_id == id), "INVALID_RUN: begin a run first");
    Ok(())
}

/// A tool's answer with `warnings` when there are any.
fn with_warnings(mut value: Value, warnings: Vec<String>) -> Value {
    if !warnings.is_empty() {
        value["warnings"] = json!(warnings);
    }
    value
}

fn parse<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).context("INVALID_ARGUMENTS")
}

pub async fn call(backend: Arc<Backend>, name: String, arguments: Value) -> CallToolResult {
    let errors = backend.clone();
    match tokio::task::spawn_blocking(move || backend.call(&name, arguments)).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => tool_error(&errors, format!("{error:#}")),
        Err(error) => tool_error(&errors, format!("TOOL_FAILED: worker failed: {error}")),
    }
}

pub(crate) fn error_message(message: String) -> String {
    if message
        .split_once(": ")
        .is_some_and(|(code, _)| !code.is_empty() && code.bytes().all(|c| c.is_ascii_uppercase() || c == b'_'))
    {
        message
    } else {
        format!("TOOL_FAILED: {message}")
    }
}

pub(crate) fn tool_error(backend: &Backend, message: String) -> CallToolResult {
    let message = error_message(message);
    let stamp = backend.host.session.stamp();
    CallToolResult::structured_error(json!({
        "error": message, "revision": stamp.revision,
    }))
}

fn with_sheets(info: &Value, sheets: Vec<Vec<u8>>) -> CallToolResult {
    let pictures = sheets.into_iter().map(|png| ContentBlock::image(BASE64_STANDARD.encode(png), "image/png"));
    CallToolResult::success(std::iter::once(ContentBlock::text(info.to_string())).chain(pictures).collect())
}

fn caption_stats(project: &Project) -> Value {
    let captions =
        project.tracks.iter().filter(|track| track.is_speech_captions()).flat_map(|track| &track.clips).filter_map(
            |clip| match &clip.content {
                nuzky_engine::model::ClipContent::Text { text, .. } => Some(text),
                _ => None,
            },
        );
    let (count, max_chars, max_words) = captions.fold((0, 0, 0), |(count, chars, words), text| {
        (count + 1, chars.max(text.chars().count()), words.max(nuzky_engine::writing::words(text).count()))
    });
    json!({"count": count, "max_chars": max_chars, "max_words": max_words})
}

/// The share of an export job's progress the file takes; checking it takes the rest.
const EXPORT_SHARE: f32 = 0.98;

/// What `check::review` found in a published export, or why it did not finish. The video is finished either way, so
/// neither an error nor a stop turns the job into a failed or cancelled one.
fn check_export(project: &Project, measured: &check::Measured, cancel: &AtomicBool, progress: &Progress) -> Value {
    progress.set("checking_export", Some(EXPORT_SHARE));
    let cancelled = || cancel.load(Ordering::Relaxed);
    let mut report =
        |fraction: f32| progress.set("checking_export", Some(EXPORT_SHARE + (1.0 - EXPORT_SHARE) * fraction));
    let reviewed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        check::review(project, measured, &cancelled, &mut report)
    }));
    let why = match reviewed {
        Ok(Ok(review)) => return json!(review),
        _ if cancelled() => "the check was stopped".to_owned(),
        Ok(Err(error)) => format!("the check failed: {error:#}"),
        Err(_) => "the check failed".to_owned(),
    };
    log::warn!("Export check skipped: {why}");
    json!({"skipped": why})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_refused_picture_says_which_outline_it_waits_for() {
        for done in [Some(42), None] {
            let read = Outline::read(&Outline { job: "job-7".into(), done }.to_string()).unwrap();
            assert_eq!((read.job.as_str(), read.done), ("job-7", done));
        }
        assert!(Outline::read("AUDIO_NOT_READY: preparing the sound as job job-7; wait").is_none());
    }

    #[test]
    fn agent_assets_must_be_existing_local_files() {
        let dir = std::env::temp_dir().join(format!("add-assets-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("still.ppm");
        std::fs::write(&image, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("assets")).unwrap()).unwrap();
        let backend = Backend::open(&path, true, dir.join("cache")).unwrap();
        let run = backend.call("begin_run", json!({"label":"assets"})).unwrap().structured_content.unwrap();
        let mut asset = probe(&image, "still".into()).unwrap();
        let add = |asset: &nuzky_engine::model::Asset, request: &str| {
            backend.call(
                "apply_edits",
                json!({"run_id":run["run_id"],"request_id":request,"edits":[{"type":"addAssets","assets":[asset]}]}),
            )
        };
        let missing = dir.join("missing.mp4").to_string_lossy().into_owned();
        for (path, code) in [
            ("http://127.0.0.1:9/x.mp4", "INVALID_ASSET_PATH"),
            ("concat:/a.mp4|/b.mp4", "INVALID_ASSET_PATH"),
            ("still.ppm", "INVALID_ASSET_PATH"),
            (missing.as_str(), "MEDIA_MISSING"),
        ] {
            let mut bad = asset.clone();
            bad.path = path.into();
            let error = format!("{:#}", add(&bad, path).unwrap_err());
            assert!(error.starts_with(code), "{path}: {error}");
        }
        assert!(backend.host.session.state().unwrap().project.assets.is_empty());
        asset.path = image.to_string_lossy().into();
        add(&asset, "ok").unwrap();
        assert_eq!(backend.host.session.state().unwrap().project.assets.len(), 1);
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_refused_batch_of_graphics_is_fixed_by_its_wrong_parts_and_scenes_stay_out_of_the_state() {
        let dir = std::env::temp_dir().join(format!("fix-graphics-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("graphics")).unwrap()).unwrap();
        let backend = Backend::open(&path, true, dir.join("cache")).unwrap();
        let run = backend.call("begin_run", json!({"label":"graphics"})).unwrap().structured_content.unwrap();
        let apply = |mut arguments: Value| {
            arguments["run_id"] = run["run_id"].clone();
            backend.call("apply_edits", arguments).map(|result| result.structured_content.unwrap())
        };
        let graphic = |ball: Value| {
            json!({"type":"addGraphic","startUs":0,"durationUs":3000000,
                "scene":{"name":"Balls","three":{"objects":[ball, {"type":"sphere","id":"small","radius":0.2}]}}})
        };
        let edits = json!([graphic(json!({"type":"sphere"})), graphic(json!({"type":"sphere","color":7,"count":0}))]);
        let error = format!("{:#}", apply(json!({"request_id":"a","edits":edits})).unwrap_err());
        assert!(error.contains("edits[1]") && error.contains("three.objects[0].color"), "{error}");
        assert!(backend.host.session.state().unwrap().project.duration_us() == 0);
        let fix = json!({"edits[1].scene.three.objects[0].color":"#ff0000"});
        let error = format!("{:#}", apply(json!({"request_id":"a","fix":fix})).unwrap_err());
        assert!(error.contains("count is 1 to"), "the fix is kept and the next thing named: {error}");
        let fix = json!({"edits[1].scene.three.objects[0].count":null});
        let done = apply(json!({"request_id":"a","fix":fix})).unwrap();
        assert_eq!(done["created"].as_array().unwrap().len(), 2);
        assert!(apply(json!({"request_id":"b","fix":{"edits[0]":null}})).is_err(), "nothing refused is left");

        let whole = json!([{"type":"addShape","startUs":0,"kind":"rectangle"}]);
        let late = json!({"run_id":"gone","request_id":"d","edits":whole});
        let error = format!("{:#}", backend.call("apply_edits", late).unwrap_err());
        assert!(error.starts_with("INVALID_RUN") && error.contains("fix {}"), "{error}");
        assert_eq!(apply(json!({"request_id":"d","fix":{}})).unwrap()["created"].as_array().unwrap().len(), 1);

        let clip = done["created"][1][0].as_str().unwrap();
        let set = json!([{"type":"updateGraphic","clipId":clip,"set":{"#small.radius":0.4}}]);
        apply(json!({"request_id":"c","edits":set})).unwrap();
        let state = |arguments: Value| backend.call("get_state", arguments).unwrap().structured_content.unwrap();
        let shown = |state: &Value| -> Value {
            let mut clips = state["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap());
            clips.find(|c| c[0] == *clip).unwrap()[4].clone()
        };
        for asked in [json!({}), json!({"range":[0, 1_000_000]})] {
            let state = state(asked);
            let scene = &shown(&state)["scene"];
            assert_eq!(scene["three.objects"], json!(["[0] sphere #ff0000", "#small sphere"]), "{scene}");
            assert_eq!((&scene["name"], &scene["object_count"]), (&json!("Balls"), &json!(2)));
            assert!(scene["scene_omitted"].as_str().unwrap().contains(clip), "it says how to read the whole: {scene}");
            assert!(!state.to_string().contains("radius"), "no object comes with what it is made of");
        }
        let short = shown(&state(json!({"range":[0, 1_000_000]})));
        let copy = json!({"id": "copy", "startUs": 0, "durationUs": 3_000_000, "content": short});
        let paste = json!([{"type":"pasteClips","atUs":0,
            "clips":[{"clip":copy,"trackId":"x","trackKind":"video","keepInPlace":false}]}]);
        let refused = format!("{:#}", apply(json!({"request_id":"p","edits":paste})).unwrap_err());
        assert!(refused.contains("get_state(clip_ids)"), "a scene cut short is never pasted as one: {refused}");
        let set = json!([{"type":"updateGraphic","clipId":clip,"set":{"three.objects[0].color":"#00ff00"}}]);
        apply(json!({"request_id":"e","edits":set})).unwrap();
        for asked in [json!({"clip_ids":[clip]}), json!({"clip_ids":[clip],"range":[0, 1_000_000]})] {
            let whole = state(asked).to_string();
            assert!(whole.contains("\"radius\":0.4") && whole.contains("#00ff00"), "{whole}");
        }
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_batch_answers_with_what_is_not_as_it_was_sent() {
        let dir = std::env::temp_dir().join(format!("told-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("told")).unwrap()).unwrap();
        let backend = Backend::open(&path, true, dir.join("cache")).unwrap();
        let run = backend.call("begin_run", json!({"label":"told"})).unwrap().structured_content.unwrap();
        let apply = |request: &str, edits: Value| {
            let batch = json!({"run_id":run["run_id"],"request_id":request,"edits":edits});
            backend.call("apply_edits", batch).unwrap().structured_content.unwrap()
        };
        let text = |at: i64, text: &str| json!({"type":"addText","startUs":at,"text":text,"style":{"fontSize":90.3,"color":"#ffffff"}});
        let made = apply("a", json!([text(8_000_000, "C"), text(0, "A"), text(4_000_000, "B")]));
        let starts: Vec<&Value> = made["created"].as_array().unwrap().iter().map(|row| &row[2]).collect();
        assert_eq!(starts, [&json!(8_000_000), &json!(0), &json!(4_000_000)], "in the order of the edits: {made}");
        assert!(made["set_by_nuzky"].is_null(), "{made}");
        let (a, b, track) = (&made["created"][1][0], &made["created"][2][0], &made["created"][1][1]);

        let animate = |clip: &Value, long: i64| json!({"type":"setAnimation","clipId":clip,"slot":"in","animation":{"kind":"fade","durationUs":long}});
        let set = apply("b", json!([animate(a, 40_000_000), animate(b, 500_000)]));
        assert_eq!(set["changed_as_sent"], 1, "{set}");
        assert_eq!(set["set_by_nuzky"], json!([[{"animIn.durationUs":3_000_000}, [a]]]));

        let again = apply("b2", json!([animate(a, 40_000_000)]));
        assert_eq!(
            again["set_by_nuzky"],
            json!([[{"animIn.durationUs":3_000_000}, [a]]]),
            "limited as before: {again}"
        );

        let cut = json!([{"type":"rippleDeleteRanges","ranges":[{"startUs":3_200_000,"endUs":3_700_000}]}]);
        let cut = apply("c", cut);
        assert_eq!(cut["moved"], json!([[track, b, 3_500_000, 2, -500_000]]), "{cut}");
        let through = json!([{"type":"updateClip","clipId":b,"text":"B2","fadeInUs":500_000},
            {"type":"rippleDeleteRanges","ranges":[{"startUs":3_400_000,"endUs":6_600_000}]}]);
        let through = apply("d", through);
        assert_eq!((&through["removed"], &through["removed_as_sent"]), (&json!([b]), &Value::Null), "{through}");
        let ignored = apply("e", json!([{"type":"updateClip","clipId":a,"text":"A2","fadeInUs":500_000}]));
        assert_eq!(ignored["set_by_nuzky"], json!([[{"fadeInUs":null}, [a]]]), "a text has no fade: {ignored}");
        let off = apply("f", json!([{"type":"setAnimation","clipId":a,"slot":"in","animation":null}]));
        assert_eq!((&off["changed_as_sent"], &off["set_by_nuzky"]), (&json!(1), &Value::Null), "{off}");
        let gone = apply("g", json!([{"type":"deleteClips","clipIds":[a]}]));
        assert_eq!((&gone["removed_as_sent"], &gone["removed"]), (&json!(1), &Value::Null), "{gone}");
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn other_clients_reads_do_not_keep_an_idle_run_open() {
        let dir = std::env::temp_dir().join(format!("idle-clients-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("idle")).unwrap()).unwrap();
        let timeout = std::time::Duration::from_millis(300);
        let session = ProjectSession::open_with_idle_timeout(&path, Mode::Write, timeout, None).unwrap();
        let host = Arc::new(Host::new(session, dir.join("cache")).unwrap());
        let client = |access| Backend::shared(host.clone(), &path, Client { id: new_id(), access }).unwrap();
        let (agent, viewer) = (client(Access::Write), client(Access::ReadOnly));
        agent.call("begin_run", json!({"label":"abandoned"})).unwrap();
        let began = std::time::Instant::now();
        while host.session.state().unwrap().open_run.is_some() {
            assert!(began.elapsed() < timeout * 5, "another client's reads kept the run open");
            viewer.call("get_state", json!({})).unwrap();
            let _ = viewer.call("job", json!({"job_id":"missing","action":"get"}));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        agent.call("begin_run", json!({"label":"active"})).unwrap();
        let began = std::time::Instant::now();
        while began.elapsed() < timeout * 3 {
            agent.call("get_state", json!({})).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(host.session.state().unwrap().open_run.is_some());
        drop((agent, viewer, host));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_only_clients_cancel_their_own_jobs_only() {
        let dir = std::env::temp_dir().join(format!("job-owners-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("jobs")).unwrap()).unwrap();
        let session = ProjectSession::open(&path, Mode::Write, None).unwrap();
        let host = Arc::new(Host::new(session, dir.join("cache")).unwrap());
        let client = |access| Backend::shared(host.clone(), &path, Client { id: new_id(), access }).unwrap();
        let (writer, reader) = (client(Access::Write), client(Access::ReadOnly));
        let stamp = host.session.stamp();
        let job = |owner: &Backend| {
            let started = host.start_job(&owner.client.id, None, "analysis", stamp.clone(), |cancel, _| {
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                anyhow::bail!("CANCELLED: test")
            });
            started.unwrap()["job_id"].as_str().unwrap().to_owned()
        };
        let (theirs, mine) = (job(&writer), job(&reader));
        let refused = format!("{:#}", reader.call("job", json!({"job_id": theirs, "action": "cancel"})).unwrap_err());
        assert!(refused.starts_with("UNAUTHORIZED"), "{refused}");
        let cancel =
            reader.call("job", json!({"job_id": mine, "action": "cancel"})).unwrap().structured_content.unwrap();
        assert_eq!(cancel["cancel_requested"], true);
        host.jobs.get(&theirs, true).unwrap();
        drop((writer, reader));
        // Closing the project waits for its writer, which may still be saving the version it opened as.
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_request_id_retries_a_failed_save_without_adding_assets_twice() {
        let dir = std::env::temp_dir().join(format!("import-retry-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("still.ppm");
        std::fs::write(&image, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("import")).unwrap()).unwrap();
        let backend = Backend::open(&path, true, dir.join("cache")).unwrap();
        let run = backend.call("begin_run", json!({"label":"import"})).unwrap().structured_content.unwrap();
        let args = json!({"run_id":run["run_id"],"paths":["still.ppm"],"request_id":"import-once"});
        let backup = dir.join("backup");
        std::fs::rename(&path, &backup).unwrap();
        std::fs::create_dir(&path).unwrap();
        let error = format!("{:#}", backend.call("import_media", args.clone()).unwrap_err());
        assert!(error.contains("SAVE_FAILED"), "{error}");
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(&backup, &path).unwrap();
        let first = backend.call("import_media", args.clone()).unwrap().structured_content.unwrap();
        let again = backend.call("import_media", args.clone()).unwrap().structured_content.unwrap();
        assert_eq!(first["asset_ids"], again["asset_ids"]);
        let disk: Project = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(disk.assets.len(), 1);
        assert_eq!(backend.host.session.state().unwrap().project.assets.len(), 1);
        let mut other = args;
        other["paths"] = json!(["still.ppm", "still.ppm"]);
        let conflict = format!("{:#}", backend.call("import_media", other).unwrap_err());
        assert!(conflict.starts_with("REQUEST_CONFLICT"), "{conflict}");
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod transcript_tests {
    use super::*;
    use nuzky_session::transcripts::{Record, VERSION};

    fn fixture() -> (PathBuf, Backend, Project) {
        let dir = std::env::temp_dir().join(format!("transcript-tools-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mut project, sources) = transcript::tests::fixture();
        let asset_path = dir.join("talk.mov");
        std::fs::write(&asset_path, b"fixture content").unwrap();
        project.assets[0].path = asset_path.to_string_lossy().into();
        let clip = project.tracks[0].clips[0].id.clone();
        project.apply(EditCmd::SplitClip { clip_id: clip, at_us: 5_000_000 }).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        let store = nuzky_session::transcripts::TranscriptStore::at(dir.join("transcripts")).unwrap();
        store
            .put(
                &project.assets[0],
                &Record {
                    version: VERSION,
                    duration_us: project.assets[0].duration_us,
                    fingerprint: store.fingerprint(&project.assets[0]).unwrap(),
                    model: "fixture".into(),
                    language: "en".into(),
                    words: sources["talk"].clone(),
                    segments: vec![],
                    alignment: None,
                    heard: None,
                    unwritten: Vec::new(),
                },
            )
            .unwrap();
        let backend = Backend {
            style_read: Mutex::default(),
            host: Arc::new(Host {
                session: ProjectSession::open(&path, Mode::Write, None).unwrap(),
                jobs: Default::default(),
                transcripts: store,
                cache_dir: dir.join("cache"),
            }),
            client: Client { id: "test".into(), access: Access::Write },
            runs: Mutex::default(),
            closed: AtomicBool::new(false),
            project_dir: dir.clone(),
            project_path: path,
            export_queue: Arc::default(),
            transcript_requests: Mutex::default(),
            import_requests: Mutex::default(),
            sound_requests: Mutex::default(),
            video_requests: Mutex::default(),
            sticker_requests: Mutex::default(),
            model_refused: Arc::default(),
            vision_refused: Arc::default(),
            rejected: Mutex::default(),
            unfilled: Mutex::default(),
            glances: Mutex::default(),
            scene_refused: Arc::default(),
            separation_refused: Arc::default(),
            enhance_refused: Arc::default(),
            object_refused: Arc::default(),
            voice_refused: Arc::default(),
            answer_within: None,
            wait_within: None,
            frame_width: None,
            kept: Mutex::default(),
            alone: Mutex::default(),
            phone: None,
        };
        (dir, backend, project)
    }

    #[test]
    fn a_kept_run_names_the_cuts_that_take_part_of_a_word() {
        let (dir, backend, project) = fixture();
        let end = |run: &str| {
            let state = backend.host.session.state().unwrap();
            backend.dispatch("end_run", json!({"run_id": run, "action": "keep"}), &state).unwrap()
        };
        let clean = backend.host.session.begin_run("look".into()).unwrap();
        assert!(end(&clean.run_id).get("cuts_through_words").is_none());
        let run = backend.host.session.begin_run("trim".into()).unwrap();
        let trim = EditCmd::TrimClip {
            clip_id: project.tracks[0].clips[0].id.clone(),
            start_us: 0,
            duration_us: 4_700_000,
            source_in_us: None,
        };
        backend.host.session.apply_edits(&run.run_id, &new_id(), vec![trim], Expect::default()).unwrap();
        assert_eq!(
            end(&run.run_id)["cuts_through_words"],
            json!([{"t_us": 4_700_000, "split_words": ["word4"], "kept_words": []}])
        );
        let longer = backend.host.session.begin_run("longer".into()).unwrap();
        let trim = EditCmd::TrimClip {
            clip_id: project.tracks[0].clips[0].id.clone(),
            start_us: 0,
            duration_us: 4_750_000,
            source_in_us: None,
        };
        backend.host.session.apply_edits(&longer.run_id, &new_id(), vec![trim], Expect::default()).unwrap();
        assert_eq!(
            end(&longer.run_id)["cuts_through_words"],
            json!([{"t_us": 4_750_000, "split_words": ["word4"], "kept_words": ["word4"]}])
        );
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The panel's agent sends no run_id: its edits are one undo step, an export waits until it heard of a word cut
    /// through and leaves the editor free, and nothing starts over after Stop.
    #[test]
    fn nuzky_opens_and_keeps_the_runs_of_the_panels_agent() {
        let (dir, backend, project) = fixture();
        let host = backend.host.clone();
        host.jobs.begin_conversation("chat");
        let client = || Client { id: "chat".into(), access: Access::Write };
        let agent = Backend::shared(host.clone(), &dir.join("project.nuzky"), client()).unwrap().answering_jobs();
        let call = |name: &str, arguments: Value| agent.call(name, arguments).map(|a| a.structured_content.unwrap());
        let open = || host.session.state().unwrap().open_run.is_some();
        let rename = |name: &str| json!({"request_id": name, "edits": [{"type": "renameProject", "name": name}]});
        call("apply_edits", rename("First")).unwrap();
        let trim =
            json!({"type": "trimClip", "clipId": project.tracks[0].clips[0].id, "startUs": 0, "durationUs": 4_700_000});
        call("apply_edits", json!({"request_id": "trim", "edits": [trim]})).unwrap();
        assert!(open());
        let export = json!({"path": dir.join("cut.fcpxml")});
        let refused = call("export_timeline", export.clone()).unwrap();
        assert_eq!(refused["cuts_through_words"][0]["split_words"], json!(["word4"]), "{refused}");
        assert!(!open() && !dir.join("cut.fcpxml").exists());
        let again = call("export_timeline", export);
        assert!(again.as_ref().map_or(true, |done| done["not_exported"].is_null()), "{again:?}");
        call("apply_edits", rename("Second")).unwrap();
        assert_eq!(call("end_run", json!({"action": "keep"})).unwrap()["cuts_through_words"][0]["t_us"], 4_700_000);
        assert_eq!(call("end_run", json!({"action": "keep"})).unwrap()["ended"], false);
        host.session.undo().unwrap();
        assert!(host.session.state().unwrap().project.same_as(&project), "one Undo takes back the whole message");

        call("apply_edits", rename("Third")).unwrap();
        host.stop_run().unwrap();
        let late = format!("{:#}", call("apply_edits", rename("Late")).unwrap_err());
        assert!(late.starts_with("RUN_STOPPED") && !open(), "{late}");
        let terminal = Client { id: "terminal".into(), access: Access::Write };
        let terminal = Backend::shared(host.clone(), &dir.join("project.nuzky"), terminal).unwrap();
        assert!(terminal.call("apply_edits", rename("Terminal")).is_err() && !open());
        drop((agent, terminal));

        // Another message while the first one's run is open begins an undo step of its own.
        let agent = Backend::shared(host.clone(), &dir.join("project.nuzky"), client()).unwrap().answering_jobs();
        let name = || host.session.state().unwrap().project.name;
        host.session.new_message();
        agent.call("apply_edits", rename("Fourth")).unwrap();
        host.session.new_message();
        agent.call("apply_edits", rename("Fifth")).unwrap();
        agent.call("end_run", json!({"action": "keep"})).unwrap();
        agent.call("apply_edits", rename("Sixth")).unwrap();
        agent.disconnect().unwrap();
        host.session.undo().unwrap();
        assert_eq!(name(), "Fourth");
        drop(agent);

        // A job that has yet to write into the run keeps it open, whatever the agent does meanwhile.
        let agent = Backend::shared(host.clone(), &dir.join("project.nuzky"), client()).unwrap().answering_jobs();
        agent.call("apply_edits", rename("Seventh")).unwrap();
        let run = host.session.state().unwrap().open_run.unwrap().run_id;
        let looks = |cancel: Arc<AtomicBool>, _: nuzky_session::jobs::Progress| {
            while !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Ok(json!({}))
        };
        host.start_job("chat", Some(&run), MATTE, host.session.stamp(), looks).unwrap();
        assert!(!host.jobs.works_in(&run), "finding the person writes nothing into the run");
        let (release, held) = std::sync::mpsc::channel::<()>();
        let work = move |_, _: nuzky_session::jobs::Progress| Ok(json!({"held": held.recv().is_err()}));
        let job = host.start_job("chat", Some(&run), "enhance", host.session.stamp(), work).unwrap()["job_id"].clone();
        host.session.new_message();
        agent.call("apply_edits", rename("Eighth")).unwrap();
        agent.call("job", json!({"job_id": job, "action": "wait", "timeout_s": 0})).unwrap();
        assert_eq!(host.session.state().unwrap().open_run.unwrap().run_id, run);
        drop(release);
        agent.call("job", json!({"job_id": job, "action": "wait"})).unwrap();
        agent.call("apply_edits", rename("Ninth")).unwrap();
        assert_ne!(host.session.state().unwrap().open_run.unwrap().run_id, run);
        agent.disconnect().unwrap();
        host.session.undo().unwrap();
        assert_eq!(name(), "Eighth");
        drop(agent);

        // Stop between two runs, as during an export, ends the conversation.
        let agent = Backend::shared(host.clone(), &dir.join("project.nuzky"), client()).unwrap().answering_jobs();
        host.jobs.end_conversation("chat");
        let late = format!("{:#}", agent.call("apply_edits", rename("Too late")).unwrap_err());
        assert!(late.starts_with("RUN_STOPPED") && name() == "Eighth", "{late}");
        drop((agent, backend, host));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_panels_agent_leaves_one_undo_step_for_a_message_and_another_agent_one_per_run() {
        let (dir, backend, project) = fixture();
        let host = backend.host.clone();
        let two_runs = |id: &str| {
            let agent = Backend::shared(
                host.clone(),
                &dir.join("project.nuzky"),
                Client { id: id.into(), access: Access::Write },
            )
            .unwrap();
            for name in ["First", "Second"] {
                let run = agent.call("begin_run", json!({"label": name})).unwrap().structured_content.unwrap();
                let edit = json!({"run_id": run["run_id"], "request_id": name, "edits": [{"type": "renameProject", "name": format!("{id} {name}")}]});
                agent.call("apply_edits", edit).unwrap();
                agent.call("end_run", json!({"run_id": run["run_id"], "action": "keep"})).unwrap();
            }
        };
        let name = || host.session.state().unwrap().project.name;
        host.jobs.begin_conversation("chat");
        two_runs("chat");
        assert_eq!(name(), "chat Second");
        host.session.undo().unwrap();
        assert_eq!(name(), project.name);
        two_runs("terminal");
        host.session.undo().unwrap();
        assert_eq!(name(), "terminal First");

        // A call in a run of its own leaves nothing open, a later one joins its undo step, and a failed one changes nothing.
        let terminal = Client { id: "alone".into(), access: Access::Write };
        let agent = Backend::shared(host.clone(), &dir.join("project.nuzky"), terminal).unwrap();
        let rename = |run: &str, name: &str| {
            let edit = json!({"run_id": run, "request_id": name, "edits": [{"type": "renameProject", "name": name}]});
            let done = agent.call("apply_edits", edit).map(|answer| answer.structured_content.unwrap());
            assert!(host.session.state().unwrap().open_run.is_none());
            done.map(|answer| answer["run_id"].as_str().unwrap().to_owned())
        };
        let first = rename("alone", "Alone").unwrap();
        assert_eq!(rename("alone", "Alone").unwrap(), first, "the same call again is answered, not done twice");
        rename(&first, "Mended").unwrap();
        let broken = json!({"run_id": first, "request_id": "broken", "edits": [
            {"type": "renameProject", "name": "Broken"},
            {"type": "trimClip", "clipId": "none", "startUs": 0, "durationUs": 1_000_000}]});
        assert!(agent.call("apply_edits", broken).is_err());
        assert!(host.session.state().unwrap().open_run.is_none() && name() == "Mended");
        rename("alone", "Another message").unwrap();
        host.session.undo().unwrap();
        assert_eq!(name(), "Mended");
        host.session.undo().unwrap();
        assert_eq!(name(), "terminal First");

        // It cut into a word and heard of it, so the export waits once and says how to mend it.
        let clip = project.tracks[0].clips[0].id.clone();
        let trim = json!({"type": "trimClip", "clipId": clip, "startUs": 0, "durationUs": 4_750_000});
        let edit = |edits: Value| json!({"run_id": "alone", "request_id": edits.to_string(), "edits": edits});
        agent.call("apply_edits", edit(json!([trim]))).unwrap();
        let hand_on = || agent.call("export_timeline", json!({"path": dir.join("cut.fcpxml")}));
        let held = hand_on().unwrap().structured_content.unwrap();
        assert!(!held["not_exported"].is_null() && !dir.join("cut.fcpxml").exists(), "{held}");
        agent.call("apply_edits", edit(held["mend"].clone())).unwrap();
        assert!(backend.cuts_through_words().is_empty());
        assert!(hand_on().map_or(true, |done| done.structured_content.unwrap()["not_exported"].is_null()));
        drop((agent, backend, host));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dry_run_stale_key_and_multiple_clip_slips_are_one_undo() {
        let (dir, backend, project) = fixture();
        let run = backend.host.session.begin_run("remove slips".into()).unwrap();
        let state = backend.host.session.state().unwrap();
        let initial = backend.get_transcript(GetTranscript::default(), &state).unwrap();
        let args = json!({"run_id":run.run_id,"transcript_key":initial["transcript_key"],"delete":[[1,2],[6,6]],"dry_run":true});
        let preview = backend.dispatch("edit_transcript", args.clone(), &state).unwrap();
        assert_eq!(backend.host.session.state().unwrap().project, project);
        assert_eq!(backend.host.session.state().unwrap().stamp.revision, state.stamp.revision);
        let mut apply = args;
        apply["dry_run"] = json!(false);
        let result = backend.dispatch("edit_transcript", apply.clone(), &state).unwrap();
        assert_eq!(preview["duration_us"], result["duration_us"]);
        assert_eq!(preview["preview_text"], result["preview_text"]);
        let changed = backend.host.session.state().unwrap();
        assert_eq!(
            result["transcript_key"],
            backend.get_transcript(GetTranscript::default(), &changed).unwrap()["transcript_key"]
        );
        assert!(
            backend.dispatch("edit_transcript", apply, &changed).unwrap_err().to_string().contains("SPEECH_CHANGED")
        );
        let transcript = backend.get_transcript(GetTranscript::default(), &changed).unwrap();
        let lines = |words: &Value| -> usize {
            words.as_array().unwrap().iter().map(|sentence| sentence.as_str().unwrap().lines().count()).sum()
        };
        assert_eq!(lines(&transcript["words"]), 5);
        backend.host.session.end_run(&run.run_id, nuzky_session::EndAction::Keep).unwrap();
        backend.host.session.undo_run(&run.run_id).unwrap();
        assert_eq!(backend.host.session.state().unwrap().project, project);
        let mut record = backend.host.transcripts.get(&project.assets[0]).unwrap().unwrap();
        record.words.remove(0);
        backend.host.transcripts.put(&project.assets[0], &record).unwrap();
        let new_run = backend.host.session.begin_run("stale recognition".into()).unwrap();
        let current = backend.host.session.state().unwrap();
        let stale =
            json!({"run_id":new_run.run_id,"transcript_key":initial["transcript_key"],"delete":[[0,0]],"dry_run":true});
        assert!(
            backend.dispatch("edit_transcript", stale, &current).unwrap_err().to_string().contains("SPEECH_CHANGED")
        );
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A voice that recognition did not write fills the pause after the second word.
    #[test]
    fn an_agent_hears_of_a_voice_only_in_a_cut_it_chose() {
        let (dir, backend, project) = fixture();
        let mut samples = vec![0f32; 10 * 48_000 * nuzky_engine::model::CHANNELS];
        for (from, to) in (0..8).map(|i| (500 + i * 1_000, 900 + i * 1_000)).chain([(1_900, 2_500)]) {
            samples[from * 48 * nuzky_engine::model::CHANNELS..to * 48 * nuzky_engine::model::CHANNELS].fill(0.1);
        }
        let pcm = nuzky_engine::audio::pcm_path(&backend.host.cache_dir, &project.assets[0]);
        std::fs::create_dir_all(pcm.parent().unwrap()).unwrap();
        std::fs::write(&pcm, samples.iter().flat_map(|s| s.to_ne_bytes()).collect::<Vec<u8>>()).unwrap();
        let run = backend.call("begin_run", json!({"label": "pauses"})).unwrap().structured_content.unwrap()["run_id"]
            .clone();
        let state = backend.host.session.state().unwrap();
        let key = backend.get_transcript(GetTranscript::default(), &state).unwrap()["transcript_key"].clone();
        let plan = |more: Value| {
            let mut args =
                json!({"transcript_key": key, "shorten_pauses_us": 300_000, "dry_run": true, "ranges": true});
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            backend.dispatch("edit_transcript", args, &state).unwrap()
        };
        let heard = |plan: &Value| plan["cuts"].to_string().contains("sound runs through");
        let paused = plan(json!({}));
        let cut = |plan: &Value, t: i64| {
            let holds = |r: &Value| r["startUs"].as_i64().unwrap() <= t && t < r["endUs"].as_i64().unwrap();
            plan["ranges"].as_array().unwrap().iter().any(holds)
        };
        assert!(cut(&paused, 1_200_000) && !cut(&paused, 2_200_000), "{paused}");
        assert!(!heard(&paused), "{paused}");
        let chosen = plan(json!({"delete": [[2, 2]]}));
        assert!(cut(&chosen, 2_600_000) && heard(&chosen), "{chosen}");

        // Cut pauses are only counted until asked for; one comes back by its id.
        plan(json!({"run_id": run, "dry_run": false}));
        let state = backend.host.session.state().unwrap();
        let read = |args: Value| backend.dispatch("get_transcript", args, &state).unwrap();
        let (short, long) = (read(json!({})), read(json!({"cut_pauses": true})));
        let listed = long["cuts"].as_array().unwrap();
        assert!(listed.len() > 1 && short["cuts"] == json!([]) && short["cut_pauses"] == listed.len(), "{short}");
        let edits = json!([{"type": "restoreSpeechCuts", "ids": [listed[1]["id"]]}]);
        backend.call("apply_edits", json!({"run_id": run, "request_id": "back", "edits": edits})).unwrap();
        let back = backend.host.session.state().unwrap().project.duration_us() - state.project.duration_us();
        assert_eq!(listed[1]["duration_us"], back);
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn transcript_request_id_retries_failed_save_without_cutting_again() {
        let (dir, backend, before) = fixture();
        let run = backend.host.session.begin_run("retry transcript".into()).unwrap();
        let initial = backend.host.session.state().unwrap();
        let transcript = backend.get_transcript(GetTranscript::default(), &initial).unwrap();
        let args = json!({"run_id":run.run_id,"request_id":"cut-once","transcript_key":transcript["transcript_key"],"delete":[[1,2]]});
        std::fs::remove_file(&backend.project_path).unwrap();
        std::fs::create_dir(&backend.project_path).unwrap();
        let error = backend.dispatch("edit_transcript", args.clone(), &initial).unwrap_err();
        assert!(format!("{error:#}").contains("SAVE_FAILED"));
        let live = backend.host.session.state().unwrap();
        assert_ne!(live.project, before);
        assert_eq!(live.stamp.revision, initial.stamp.revision + 1);
        std::fs::remove_dir(&backend.project_path).unwrap();
        let saved = backend.dispatch("edit_transcript", args.clone(), &live).unwrap();
        let disk: Project = serde_json::from_slice(&std::fs::read(&backend.project_path).unwrap()).unwrap();
        assert_eq!(disk, live.project);
        assert_eq!(backend.host.session.state().unwrap().project, live.project);
        assert_eq!(saved["revision"], live.stamp.revision);
        assert_eq!(backend.dispatch("edit_transcript", args.clone(), &live).unwrap(), saved);
        let mut conflict = args;
        conflict["delete"] = json!([[0, 0]]);
        assert!(
            backend.dispatch("edit_transcript", conflict, &live).unwrap_err().to_string().contains("REQUEST_CONFLICT")
        );
        backend.host.session.end_run(&run.run_id, nuzky_session::EndAction::Keep).unwrap();
        backend.host.session.undo_run(&run.run_id).unwrap();
        assert_eq!(backend.host.session.state().unwrap().project, before);
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dry_run_plans_before_a_run_even_for_read_only_clients() {
        let (dir, backend, before) = fixture();
        let state = backend.host.session.state().unwrap();
        let key = backend.get_transcript(GetTranscript::default(), &state).unwrap()["transcript_key"].clone();
        let plan_args = json!({"transcript_key":key,"delete":[[1,2]],"dry_run":true});
        let plan = backend.call("edit_transcript", plan_args.clone()).unwrap().structured_content.unwrap();
        assert_eq!(plan["dry_run"], true);
        let viewer = Backend::shared(
            backend.host.clone(),
            &backend.project_path,
            Client { id: "viewer".into(), access: Access::ReadOnly },
        )
        .unwrap();
        let viewed = viewer.call("edit_transcript", plan_args).unwrap().structured_content.unwrap();
        assert_eq!(viewed["duration_us"], plan["duration_us"]);
        assert_eq!(backend.host.session.state().unwrap().project, before);
        let missing_run = format!(
            "{:#}",
            backend.call("edit_transcript", json!({"transcript_key":key,"delete":[[1,2]]})).unwrap_err()
        );
        assert!(missing_run.starts_with("INVALID_ARGUMENTS"), "{missing_run}");
        let run = backend.call("begin_run", json!({"label":"cut"})).unwrap().structured_content.unwrap();
        let applied = backend
            .call("edit_transcript", json!({"run_id":run["run_id"],"transcript_key":key,"delete":[[1,2]]}))
            .unwrap()
            .structured_content
            .unwrap();
        assert_eq!(applied["duration_us"], plan["duration_us"]);
        assert_ne!(backend.host.session.state().unwrap().project, before);
        drop((viewer, backend));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn correct_words_changes_captions_survives_rebuilding_retries_and_undoes() {
        let (dir, backend, before) = fixture();
        let run = backend.call("begin_run", json!({"label":"fix words"})).unwrap().structured_content.unwrap();
        let run_id = run["run_id"].as_str().unwrap().to_owned();
        let call = |name: &str, args: Value| backend.call(name, args).map(|r| r.structured_content.unwrap());
        call("build_captions", json!({"run_id": run_id, "max_words": 3, "max_chars": 100})).unwrap();
        let transcript = call("get_transcript", json!({})).unwrap();
        let key = transcript["transcript_key"].clone();
        let caption = |backend: &Backend| {
            let project = backend.host.session.state().unwrap().project;
            project
                .tracks
                .iter()
                .filter(|t| t.is_captions())
                .flat_map(|t| &t.clips)
                .map(|c| match &c.content {
                    nuzky_engine::model::ClipContent::Text { text, .. } => text.clone(),
                    _ => unreachable!(),
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };
        assert!(caption(&backend).contains("word3"));
        let args = json!({"run_id": run_id, "request_id": "fix-once", "transcript_key": key,
            "corrections": [{"i": 3, "text": "fixed"}]});
        // A failed save keeps the live edit; the retry finishes it without correcting twice.
        std::fs::remove_file(&backend.project_path).unwrap();
        std::fs::create_dir(&backend.project_path).unwrap();
        let error = format!("{:#}", backend.call("correct_words", args.clone()).unwrap_err());
        assert!(error.contains("SAVE_FAILED"), "{error}");
        std::fs::remove_dir(&backend.project_path).unwrap();
        let fixed = call("correct_words", args.clone()).unwrap();
        assert_eq!(fixed["words"], json!([{"i": 3, "before": "word3", "after": "fixed"}]));
        assert_eq!(fixed["captions_changed"].as_array().unwrap().len(), 1);
        assert_eq!(call("correct_words", args.clone()).unwrap(), fixed);
        let mut conflict = args.clone();
        conflict["corrections"] = json!([{"i": 3, "text": "other"}]);
        assert!(format!("{:#}", backend.call("correct_words", conflict).unwrap_err()).starts_with("REQUEST_CONFLICT"));
        let disk: Project = serde_json::from_slice(&std::fs::read(&backend.project_path).unwrap()).unwrap();
        assert_eq!(disk.word_corrections.len(), 1);
        let shown = caption(&backend);
        assert!(shown.contains("fixed") && !shown.contains("word3"), "{shown}");
        let after = call("get_transcript", json!({})).unwrap();
        let said: Vec<_> =
            after["words"].as_array().unwrap().iter().flat_map(|s| s.as_str().unwrap().lines()).collect();
        assert!(said[3].starts_with("3 ") && said[3].contains(" fixed"), "{said:?}");
        assert_eq!(after["transcript_key"], fixed["transcript_key"]);
        // The old key numbers words that read differently now.
        let stale = json!({"run_id": run_id, "transcript_key": key, "corrections": [{"i": 4, "text": "x"}]});
        assert!(format!("{:#}", backend.call("correct_words", stale).unwrap_err()).starts_with("SPEECH_CHANGED"));
        // Rebuilding the captions keeps the correction, and retakes read it too.
        call("build_captions", json!({"run_id": run_id, "max_words": 3, "max_chars": 100})).unwrap();
        assert_eq!(caption(&backend), shown);
        let retakes = call("analyze", json!({"kind": "retakes"})).unwrap();
        assert_eq!(retakes["transcript_key"], fixed["transcript_key"]);
        call("end_run", json!({"run_id": run_id, "action": "keep"})).unwrap();
        call("undo_run", json!({"run_id": run_id})).unwrap();
        assert_eq!(backend.host.session.state().unwrap().project, before);
        drop(backend);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod project_surface_tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    const REQUIRED: &str = include_str!("project_required_fields.txt");

    /// The required fields of every type in the project schema.
    fn required(value: &Value, owner: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
        match value {
            Value::Object(map) => {
                let fields = out.entry(owner.into()).or_default();
                if let Some(Value::Array(names)) = map.get("required") {
                    fields.extend(names.iter().filter_map(Value::as_str).map(String::from));
                }
                for (key, child) in map {
                    match child.as_object().filter(|_| key == "$defs") {
                        Some(defs) => defs.iter().for_each(|(name, def)| required(def, name, out)),
                        None => required(child, owner, out),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| required(item, owner, out)),
            _ => {}
        }
    }

    fn line(name: &str, fields: &BTreeSet<String>) -> String {
        format!("{name}:{}", fields.iter().map(|f| format!(" {f}")).collect::<String>())
    }

    #[test]
    fn a_project_saved_by_an_older_version_still_opens() {
        let mut now = BTreeMap::new();
        required(&schemars::schema_for!(Project).to_value(), "Project", &mut now);
        let known: BTreeMap<String, BTreeSet<String>> = REQUIRED
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(name, fields)| (name.to_string(), fields.split_whitespace().map(String::from).collect()))
            .collect();
        let mut problems = Vec::new();
        for (name, fields) in &now {
            match known.get(name) {
                None => problems.push(format!(
                    "{name} is a new type of the project: add the line `{}` to crates/mcp/src/project_required_fields.txt",
                    line(name, fields)
                )),
                Some(was) => {
                    for field in fields.difference(was) {
                        problems.push(format!(
                            "{name}.{field} is new and required, so a project saved before it no longer opens: give it #[serde(default)] or make it an Option"
                        ));
                    }
                    if was.difference(fields).next().is_some() {
                        problems.push(format!("{name} requires fewer fields: change its line to `{}`", line(name, fields)));
                    }
                }
            }
        }
        problems.extend(
            known.keys().filter(|name| !now.contains_key(*name)).map(|name| format!("{name} is gone: remove its line")),
        );
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}

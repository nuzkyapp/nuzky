//! The AI panel's conversations: one message at a time per app, the message as the agent gets it with what the user
//! had selected, Stop that ends the agent's run first, steering, the jobs a conversation started, and its chats saved
//! in Nuzky's own data. ChatGPT, and Claude on the phone, run in the app with Nuzky's tools; each shell starts the
//! turn itself and passes its events through `AgentPanel::on_event`.

use crate::attachments::{Attachment, AttachmentKind, model_image};
use crate::team::Team;
use anyhow::Context as _;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use nuzky_agent::{AgentEvent, AgentId, Message, Tools, Turn, forget_thinking};
use nuzky_mcp::known::{Known, Task};
use nuzky_mcp::{Access, Backend, Client, phone::Phone, team_style::Whose};
use nuzky_session::host::Host;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

const BUSY: &str = "AGENT_BUSY: The agent is still answering. Wait for it, or stop it.";

/// One conversation with an agent; a later message resumes its session.
struct Chat {
    agent: AgentId,
    session: String,
    /// Whether a turn got far enough for the agent to keep the conversation.
    resumable: bool,
    /// The conversation of an agent that runs in Nuzky, which Nuzky keeps, and the model it was last with.
    history: Arc<Mutex<Vec<Value>>>,
    model: Option<String>,
    /// What the last turn went out with before the conversation, by its hash.
    guide: Option<u64>,
    project: PathBuf,
    /// The title and what the panel showed as it last saved the chat; None until it did.
    shown: Option<(String, Value)>,
    /// An answer has begun and neither ended nor was stopped.
    unfinished: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedChat {
    #[serde(default = "default_agent")]
    agent: AgentId,
    #[serde(default)]
    session: String,
    #[serde(default)]
    resumable: bool,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    history: Vec<Value>,
    #[serde(default)]
    unfinished: bool,
    #[serde(default)]
    title: String,
    #[serde(default)]
    updated_ms: u64,
    #[serde(default)]
    items: Value,
}

fn default_agent() -> AgentId {
    AgentId::Claude
}

/// A saved chat as the panel lists it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    #[serde(skip_deserializing)]
    id: String,
    #[serde(default = "default_agent")]
    agent: AgentId,
    #[serde(default)]
    title: String,
    #[serde(default)]
    updated_ms: u64,
}

/// A saved chat the panel opened, with what it shows.
#[derive(Serialize)]
pub struct OpenedChat {
    id: String,
    agent: AgentId,
    items: Value,
    /// Whether the agent has something to go on from: what it said before Nuzky ended it, or a session of its own.
    remembered: bool,
}

/// Refuses a chat id that could name a file outside the project's chats.
pub fn validate_chat_id(chat: &str) -> Result<(), String> {
    if chat.is_empty() || chat.len() > 64 || !chat.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err("INVALID_CHAT: A chat id must contain 1 to 64 letters, digits or hyphens.".into());
    }
    Ok(())
}

/// The project's chats, in Nuzky's own data rather than beside the project, which may be shared. The folder of a project
/// in the data folder is named by its place there, as iOS moves the data folder with every update of the app; one made
/// before it was, by the project's whole path, is still its folder.
pub fn chats_dir(project: &Path) -> PathBuf {
    use nuzky_session::hash::{FNV_OFFSET, hash_bytes};
    let data = nuzky_session::store::data_dir();
    let named = |by: &str| {
        let mut hash = FNV_OFFSET;
        hash_bytes(&mut hash, by.as_bytes());
        data.join("chats").join(format!("{hash:016x}"))
    };
    let whole = crate::library::key(project);
    let by_path = named(&whole);
    match Path::new(&whole).strip_prefix(crate::library::key(&data)) {
        Ok(place) if !by_path.exists() => named(&place.to_string_lossy()),
        _ => by_path,
    }
}

/// Pictures stay in the live conversation, but never in its saved copy: ChatGPT's and Claude's each become a line in
/// their own shape.
fn strip_images(value: &mut Value) {
    const GONE: &str = "[A picture you saw earlier; it is not kept.]";
    let text = match value.get("type").and_then(Value::as_str) {
        Some("input_image") => Some("input_text"),
        Some("image") if value["source"].is_object() => Some("text"),
        _ => None,
    };
    if let Some(kind) = text {
        *value = serde_json::json!({"type": kind, "text": GONE});
        return;
    }
    match value {
        Value::Array(values) => values.iter_mut().for_each(strip_images),
        Value::Object(values) => values.values_mut().for_each(strip_images),
        _ => {}
    }
}

/// Tells the AI whose answer never ended to look at the project first: as it opened again, the user could go back to how
/// it was before the AI's edits. It follows what was said, so the prompt cache still has all before it.
fn say_cut_off(history: &mut Vec<Value>) {
    const CUT_OFF: &str = "[Nuzky] Nuzky closed before you finished, and your last edits may be gone from the project. Read get_state before changing anything.";
    let Some(last) = history.last_mut() else { return };
    if last["role"] != "user" && last["type"] != "function_call_output" {
        return;
    }
    // Claude's messages have no type of their own, and ChatGPT's items each stay as they were sent.
    let claudes = last.get("type").is_none();
    match last.get_mut("content").and_then(Value::as_array_mut).filter(|_| claudes) {
        Some(parts) => parts.push(json!({"type": "text", "text": CUT_OFF})),
        None => history
            .push(json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": CUT_OFF}]})),
    }
}

/// Empties what the saved chats with `agent` in `folders`, each the chats of one project, sent and heard, so none of it
/// is sent on under another account. What they show stays to read.
pub fn forget_saved(folders: impl IntoIterator<Item = PathBuf>, agent: AgentId) -> anyhow::Result<()> {
    for folder in folders {
        for path in std::fs::read_dir(folder)?.flatten().map(|entry| entry.path()) {
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Ok(mut saved) = serde_json::from_slice::<SavedChat>(&std::fs::read(&path)?) else { continue };
            if saved.agent == agent && !saved.history.is_empty() {
                saved.history.clear();
                nuzky_session::write_json_atomic(&path, &saved)?;
            }
        }
    }
    Ok(())
}

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

/// The project's saved chats, newest first.
pub fn list_chats(project: &Path) -> Result<Vec<ChatSummary>, String> {
    let entries = match std::fs::read_dir(chats_dir(project)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(err(error)),
    };
    let mut chats = Vec::new();
    for entry in entries {
        let path = entry.map_err(err)?.path();
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if path.extension().is_none_or(|s| s != "json") || validate_chat_id(id).is_err() {
            continue;
        }
        let summary = std::fs::File::open(&path)
            .map_err(err)
            .and_then(|file| serde_json::from_reader::<_, ChatSummary>(std::io::BufReader::new(file)).map_err(err));
        match summary {
            Ok(mut summary) => {
                summary.id = id.to_owned();
                chats.push(summary);
            }
            Err(error) => log::warn!("Skipping saved chat {}: {error}", path.display()),
        }
    }
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.updated_ms));
    Ok(chats)
}

/// Nuzky's tools for an agent that runs in the app: a client of the project's session like a client of the MCP
/// bridge, with the same rules, runs and jobs, without the socket.
struct InApp(Backend);

impl Tools for InApp {
    fn call(&self, name: &str, arguments: Value) -> Value {
        serde_json::to_value(self.0.answer(name, arguments)).unwrap_or_default()
    }

    fn end(&self) -> anyhow::Result<()> {
        self.0.disconnect()
    }
}

/// Nuzky's tools on the project at `path` for an agent that runs in the app, its jobs under `owner`; `phone` says what
/// is otherwise on one.
pub fn in_app_tools(
    host: Arc<Host>,
    path: &Path,
    owner: String,
    phone: Option<Phone>,
) -> anyhow::Result<Arc<dyn Tools>> {
    let client = Client { id: owner, access: Access::Write };
    let backend = Backend::shared(host, path, client)?
        .answering_jobs()
        .waiting(Some(nuzky_agent::LONGEST_WAIT_S))
        .with_small_frames();
    Ok(Arc::new(InApp(match phone {
        Some(phone) => backend.on_a_phone(phone),
        None => backend,
    })))
}

/// The longest side Claude sees of a picture; it scales a larger one down to this itself.
const CLAUDE_SIDE: u32 = 2576;
/// Under the 10 MB in base64 Anthropic takes of a picture.
const CLAUDE_CHARS: usize = 9_500_000;

struct ForClaude(Arc<dyn Tools>);

impl Tools for ForClaude {
    fn call(&self, name: &str, arguments: Value) -> Value {
        let mut answer = self.0.call(name, arguments);
        for part in answer["content"].as_array_mut().into_iter().flatten().filter(|part| part["type"] == "image") {
            let Some(data) = part["data"].as_str() else { continue };
            match smaller_picture(data) {
                Ok(Some((mime, data))) => (part["mimeType"], part["data"]) = (json!(mime), json!(data)),
                Ok(None) => {}
                Err(error) => log::warn!("A picture goes to Claude at its full size: {error:#}"),
            }
        }
        answer
    }

    fn end(&self) -> anyhow::Result<()> {
        self.0.end()
    }
}

/// `run` for a turn that sends its answers to Anthropic itself: Anthropic refuses a whole request
/// over one picture of more than 10 MB, or of more than 3000 px a side among more than 20 pictures
/// (https://platform.claude.com/docs/en/build-with-claude/vision#request-limits). Claude Code scales pictures itself.
pub fn for_claude(run: Arc<dyn Tools>) -> Arc<dyn Tools> {
    Arc::new(ForClaude(run))
}

/// The base64 PNG `data` as Anthropic takes it, with its type, or `None` when it is small enough as it is.
fn smaller_picture(data: &str) -> anyhow::Result<Option<(&'static str, String)>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(BASE64_STANDARD.decode(data)?)).read_info()?;
    let (width, height) = (reader.info().width, reader.info().height);
    if width.max(height) <= CLAUDE_SIDE && data.len() <= CLAUDE_CHARS {
        return Ok(None);
    }
    let mut rgba = vec![0; reader.output_buffer_size().context("The picture is too large")?];
    let shown = reader.next_frame(&mut rgba)?;
    anyhow::ensure!((shown.color_type, shown.bit_depth) == (png::ColorType::Rgba, png::BitDepth::Eight), "Not RGBA");
    let small = nuzky_vision::frame::Frame { width, height, rgba }.fit(CLAUDE_SIDE);
    let made = BASE64_STANDARD.encode(nuzky_engine::enhance::png(&small.rgba, small.width, small.height)?);
    if made.len() <= CLAUDE_CHARS {
        return Ok(Some(("image/png", made)));
    }
    for quality in [2, 4, 8, 16, 31] {
        let made =
            BASE64_STANDARD.encode(nuzky_engine::thumbnail::jpeg(&small.rgba, small.width, small.height, quality)?);
        if made.len() <= CLAUDE_CHARS {
            return Ok(Some(("image/jpeg", made)));
        }
    }
    anyhow::bail!("The picture stays over 10 MB")
}

/// The project an agent may edit now: refused while another agent's run is open, saying the user can stop it
/// `where_to_stop`, e.g. " in the top bar".
pub fn project_to_edit(host: &Host, where_to_stop: &str) -> Result<nuzky_engine::Project, String> {
    let session = host.session.state().map_err(err)?;
    if let Some(run) = session.open_run {
        return Err(format!(
            "AGENT_BUSY: Another agent is editing ({}). Wait for it, or stop it{where_to_stop}.",
            run.label
        ));
    }
    Ok(session.project)
}

/// Whether an agent's command line can only take `name` for a model's: up to 100 letters, digits and the marks providers
/// put in such names, led by a letter or digit, so never by the dash of an option.
fn is_model_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric();
    let mark = |c: char| matches!(c, '-' | '_' | '.' | ':' | '/' | '@' | '[' | ']');
    name.len() <= 100 && name.starts_with(plain) && name.chars().all(|c| plain(c) || mark(c))
}

/// Refuses a model name an agent's command line could take for an option, and an effort no agent knows.
pub fn validate_model_effort(model: Option<&str>, effort: Option<&str>) -> Result<(), String> {
    if !model.is_none_or(is_model_name) {
        return Err("Choose a valid model name, starting with a letter or digit.".into());
    }
    if effort.is_some_and(|effort| !nuzky_chatgpt::EFFORTS.contains(&effort)) {
        return Err("Choose low, medium, high, xhigh or max reasoning effort.".into());
    }
    Ok(())
}

/// What a message needs to start in a chat: the owner its jobs run under and the conversation it goes on.
pub struct Conversation {
    pub owner: String,
    pub session: String,
    pub resumable: bool,
    pub history: Arc<Mutex<Vec<Value>>>,
}

/// The AI panel of one app: its chats and the message the agent is working on.
#[derive(Default)]
pub struct AgentPanel {
    chats: Mutex<HashMap<String, Chat>>,
    /// Serialize snapshots and writes so an earlier save cannot replace a later one.
    save: Mutex<()>,
    /// The message the agent is working on, by the id the UI gave it.
    active: Mutex<Option<(String, Turn)>>,
    /// A message the user stopped while it was still starting; written under the `active` lock.
    cancelled: Mutex<Option<String>>,
    /// Counts stops, so a message still starting when one comes is stopped as soon as it runs.
    stops: AtomicU64,
    /// The owner the conversation's jobs run under, and the project's host they run in: they outlive
    /// each turn, so the agent can ask the user and read them in its next turn. Weak, as the host
    /// holds its project's lock.
    jobs: Mutex<Option<(String, Weak<Host>)>>,
    /// The several agents on the message, when the user asked for more than one.
    team: Mutex<Option<Arc<Team>>>,
    /// What the agents that run in Nuzky said on their copies, by their conversations' ids, until another chat opens.
    forks: Mutex<HashMap<String, Arc<Mutex<Vec<Value>>>>>,
}

impl AgentPanel {
    fn team(&self) -> Option<Arc<Team>> {
        self.team.lock().unwrap().clone().filter(|team| team.running())
    }

    /// Has `team` work on the message about to start.
    pub fn set_team(&self, team: Option<Arc<Team>>) {
        self.forks.lock().unwrap().clear();
        *self.team.lock().unwrap() = team;
    }

    /// Stops one of the agents that work on copies.
    pub fn stop_member(&self, member: usize) {
        if let Some(team) = self.team() {
            team.stop_member(member);
        }
    }

    /// The project as one of the agents that work on copies has made it so far.
    pub fn member_project(&self, member: usize) -> Option<nuzky_engine::Project> {
        self.team()?.project(member)
    }

    /// Stops what the panel's agents do and waits until nothing of a team is left, for an app that quits.
    pub fn quit(&self) {
        let team = self.team.lock().unwrap().clone();
        if let Some(team) = team {
            team.quit();
        }
        self.stop();
    }

    /// The conversation of the chat as it is now: an agent on a copy goes on from it, and so does the first agent once
    /// the others are done, as part of the same message. None when the agent kept none.
    pub fn conversation_now(&self, chat: &str, owner: &str) -> Option<Conversation> {
        let chats = self.chats.lock().unwrap();
        let chat = chats.get(chat)?;
        Some(Conversation {
            owner: owner.to_owned(),
            session: chat.session.clone(),
            resumable: chat.resumable,
            history: chat.history.clone(),
        })
    }

    /// A conversation `session` of an agent that runs in Nuzky, which goes on from the chat's and leaves that as it is.
    pub fn fork(&self, chat: &str, session: &str) -> Arc<Mutex<Vec<Value>>> {
        let said = self.chats.lock().unwrap().get(chat).map(|chat| chat.history.lock().unwrap().clone());
        let fork = Arc::new(Mutex::new(said.unwrap_or_default()));
        self.forks.lock().unwrap().insert(session.to_owned(), fork.clone());
        fork
    }

    /// The chat goes on with the agent whose version the user picked, which knows what it made. An agent in Nuzky that
    /// this run of the app no longer remembers leaves the chat with the first one.
    pub fn follow(&self, chat: &str, session: &str) {
        let mut chats = self.chats.lock().unwrap();
        let Some(chat) = chats.get_mut(chat) else { return };
        if let Some(fork) = self.forks.lock().unwrap().get(session) {
            chat.history = Arc::new(Mutex::new(fork.lock().unwrap().clone()));
        } else if chat.resumable {
            chat.session = session.to_owned();
        }
    }

    /// Stops the panel's agent, e.g. for Stop and edit in the top bar or when another project opens,
    /// also one whose message is still starting.
    pub fn stop(&self) {
        self.stops.fetch_add(1, Ordering::AcqRel);
        if let Some(team) = self.team() {
            team.stop();
        }
        if let Some((_, turn)) = self.active.lock().unwrap().as_ref().filter(|(_, turn)| turn.running()) {
            turn.stop();
            // Between turns Stop and edit is about another agent, so what the panel's agent left running stays.
            self.stop_jobs();
        }
    }

    /// Whether several agents work on the message, in the open project or on copies of it.
    pub fn team_works(&self) -> bool {
        self.team().is_some()
    }

    /// Whether the agent is working on a message.
    pub fn working(&self) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|(_, turn)| turn.running()) || self.team().is_some()
    }

    /// Stops the jobs the conversation started; its next turn starts them under a new owner.
    pub fn stop_jobs(&self) {
        if let Some((owner, host)) = self.jobs.lock().unwrap().take()
            && let Some(host) = host.upgrade()
        {
            host.jobs.end_conversation(&owner);
        }
    }

    /// The owner of the conversation's jobs, whose runs for one message are one undo step.
    pub fn job_owner(&self, host: &Arc<Host>) -> String {
        let mut jobs = self.jobs.lock().unwrap();
        if let Some((owner, on)) = jobs.as_ref()
            && on.ptr_eq(&Arc::downgrade(host))
        {
            return owner.clone();
        }
        let owner = new_id();
        host.jobs.begin_conversation(&owner);
        *jobs = Some((owner.clone(), Arc::downgrade(host)));
        owner
    }

    /// The conversation's jobs, for the panel to show between turns.
    pub fn jobs(&self) -> Vec<Value> {
        let jobs = self.jobs.lock().unwrap();
        jobs.as_ref().and_then(|(owner, host)| Some(host.upgrade()?.jobs.owned_by(owner))).unwrap_or_default()
    }

    /// Stops the jobs of `kind` in the conversation's project.
    pub fn stop_kind(&self, kind: &str) {
        if let Some(host) = self.jobs.lock().unwrap().as_ref().and_then(|(_, host)| host.upgrade()) {
            host.jobs.cancel_kind(kind);
        }
    }

    /// Refuses a message while the agent answers one; otherwise the count of stops so far, for `started`.
    pub fn begin(&self) -> Result<u64, String> {
        // Another project opening, or Stop, while this starts must stop it once it runs.
        let stops = self.stops.load(Ordering::Acquire);
        if self.working() {
            return Err(BUSY.into());
        }
        Ok(stops)
    }

    /// The chat `chat` with `agent` on the project at `path` for the user's next message, new when it was with another
    /// agent. `in_app` says
    /// Nuzky keeps the conversation, whose reasoning goes back only to the model that wrote it.
    pub fn conversation(
        &self,
        host: &Arc<Host>,
        path: &Path,
        chat: &str,
        agent: AgentId,
        model: Option<&str>,
        in_app: bool,
    ) -> Conversation {
        host.session.new_message();
        let owner = self.job_owner(host);
        let mut chats = self.chats.lock().unwrap();
        if chats.get(chat).is_some_and(|c| c.agent != agent) {
            chats.remove(chat);
        }
        let chat = chats.entry(chat.to_owned()).or_insert_with(|| Chat {
            agent,
            session: new_id(),
            resumable: false,
            history: Arc::default(),
            model: None,
            guide: None,
            project: path.to_owned(),
            shown: None,
            unfinished: false,
        });
        if in_app && chat.model.as_deref() != model {
            let mut history = chat.history.lock().unwrap();
            history.retain(|item| item["type"] != "reasoning");
            // Models of different companies cannot read each other's.
            if agent == AgentId::OpenRouter {
                forget_thinking(&mut history);
            }
            drop(history);
            chat.model = model.map(str::to_owned);
        }
        Conversation { owner, session: chat.session.clone(), resumable: chat.resumable, history: chat.history.clone() }
    }

    /// Says what the next turn of `chat` goes out with before the conversation. When that changed, as after a change of
    /// the creator's style, Claude's reasoning in the conversation is forgotten: Anthropic signed it for the old one.
    pub fn guided(&self, chat: &str, guide: &str) {
        use nuzky_session::hash::{FNV_OFFSET, hash_bytes};
        let mut hash = FNV_OFFSET;
        hash_bytes(&mut hash, guide.as_bytes());
        if let Some(chat) = self.chats.lock().unwrap().get_mut(chat)
            && chat.guide.replace(hash).is_some_and(|before| before != hash)
        {
            forget_thinking(&mut chat.history.lock().unwrap());
        }
    }

    /// Whether the user stopped the message `turn` while it was still starting.
    pub fn cancelled(&self, turn: &str) -> bool {
        self.cancelled.lock().unwrap().as_deref() == Some(turn)
    }

    /// Notes what the event of a turn in `chat` says about its conversation; false for an event only the panel
    /// keeps, which the shell does not pass on.
    pub fn on_event(&self, chat: &str, event: &AgentEvent) -> bool {
        if let AgentEvent::Step | AgentEvent::Done { .. } | AgentEvent::Error { .. } = event
            && let Some(chat) = self.chats.lock().unwrap().get_mut(chat)
        {
            chat.unfinished = *event == AgentEvent::Step;
        }
        match event {
            AgentEvent::Session { id } => {
                if let Some(chat) = self.chats.lock().unwrap().get_mut(chat) {
                    chat.session = id.clone();
                    chat.resumable = true;
                }
                false
            }
            AgentEvent::Step => {
                if let Err(error) = self.save_step(chat) {
                    log::warn!("saving a chat after a step: {error}");
                }
                false
            }
            AgentEvent::Error { .. } => {
                if let Some(chat) = self.chats.lock().unwrap().get_mut(chat)
                    && !chat.resumable
                {
                    // A turn that never got going leaves no conversation to resume, so the next one starts it afresh.
                    chat.session = new_id();
                }
                true
            }
            _ => true,
        }
    }

    /// The turn the agent now works on, stopped at once when a stop came while it started.
    pub fn started(&self, turn: String, started: Turn, stops: u64) {
        let mut active = self.active.lock().unwrap();
        if self.stops.load(Ordering::Acquire) != stops || self.cancelled(&turn) {
            started.stop();
        }
        *active = Some((turn, started));
    }

    /// A message the user sends while the agent works on `turn`: "taken" in this turn, or "next" when the panel
    /// sends it as the next message once this turn ends. Codex reads one message per turn, so once it has kept
    /// this turn's it is "stopped" for it: its run ends first, as when its bridge disconnects, so the jobs it
    /// started go on.
    pub fn steer(&self, host: &Host, turn: &str, prompt: &Message) -> Result<&'static str, String> {
        if let Some(team) = self.team().filter(|team| team.on_copies()) {
            return Ok(if team.steer(prompt) { "taken" } else { "next" });
        }
        let this = |(id, started): &&(String, Turn)| id == turn && started.running();
        let resumable = match self.active.lock().unwrap().as_ref().filter(this) {
            None => return Ok("next"),
            Some((_, started)) => {
                if started.steer(prompt) {
                    host.session.new_message();
                    // The agent reads it once the call it is on answers, which a wait for a job else does minutes later.
                    host.jobs.message();
                    return Ok("taken");
                }
                started.resumable()
            }
        };
        if !resumable {
            return Ok("next");
        }
        let ended = host.session.stop_run();
        if let Some((_, started)) = self.active.lock().unwrap().as_ref().filter(this) {
            started.stop();
        }
        match ended {
            Err(error) if !error.to_string().starts_with("INVALID_RUN") => Err(err(error)),
            _ => Ok("stopped"),
        }
    }

    /// Stops the agent: Nuzky ends the run first, so the editor unlocks at once whatever the agent does.
    /// A message still starting is stopped as soon as it runs. Its jobs stop too, also between turns,
    /// which is how a new conversation ends the old one's.
    pub fn stop_turn(&self, host: impl FnOnce() -> Arc<Host>, turn: Option<&str>) -> Result<(), String> {
        self.stop_jobs();
        if self.team().is_some_and(|team| team.stop()) {
            return Ok(());
        }
        {
            let active = self.active.lock().unwrap();
            if !active.as_ref().is_some_and(|(id, started)| Some(id.as_str()) == turn && started.running()) {
                *self.cancelled.lock().unwrap() = turn.map(str::to_owned);
                return Ok(());
            }
        }
        let ended = host().stop_run();
        // The agent stops even when ending the run failed, e.g. on a full disk.
        self.stop();
        match ended {
            // The agent may end its run itself at this very moment; then there was nothing left to stop.
            Err(error) if !error.to_string().starts_with("INVALID_RUN") => Err(err(error)),
            _ => Ok(()),
        }
    }

    /// Ends the chats with an agent `which` takes, with the agent's message and the conversation's jobs; says
    /// whether there was one.
    pub fn end(&self, which: impl Fn(AgentId) -> bool) -> bool {
        let ended = {
            // A save on its way would put back what the caller makes the saved chats forget.
            let _save = self.save.lock().unwrap();
            let mut chats = self.chats.lock().unwrap();
            let before = chats.len();
            chats.retain(|_, chat| !which(chat.agent));
            chats.len() != before
        };
        if ended {
            self.stop();
            self.stop_jobs();
        }
        ended
    }

    /// Opens a saved chat of the project at `project`; a chat this run of the app already talked in is newer in
    /// memory.
    pub fn open_chat(&self, project: PathBuf, chat: String) -> Result<OpenedChat, String> {
        validate_chat_id(&chat)?;
        if self.working() {
            return Err(BUSY.into());
        }
        let file = std::fs::File::open(chats_dir(&project).join(format!("{chat}.json"))).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                "CHAT_GONE: This chat is no longer saved.".to_owned()
            } else {
                err(error)
            }
        })?;
        let mut saved: SavedChat = serde_json::from_reader(std::io::BufReader::new(file)).map_err(err)?;
        if saved.unfinished {
            say_cut_off(&mut saved.history);
        }
        // Its file may predate a turn another project's opening cut short.
        let mut chats = self.chats.lock().unwrap();
        let live = chats.entry(chat.clone()).or_insert_with(|| Chat {
            agent: saved.agent,
            session: saved.session,
            resumable: saved.resumable,
            history: Arc::new(Mutex::new(saved.history)),
            model: saved.model,
            guide: None,
            project,
            shown: None,
            unfinished: false,
        });
        let remembered = live.resumable || !live.history.lock().unwrap().is_empty();
        Ok(OpenedChat { id: chat, agent: live.agent, items: saved.items, remembered })
    }

    /// Saves the chat with its title and what the panel shows, without the pictures it saw and the reasoning Claude
    /// signed for them. A project that is gone, such as one deleted meanwhile, keeps none.
    pub fn save_chat(&self, chat: &str, title: String, items: Value) -> Result<(), String> {
        validate_chat_id(chat)?;
        let _save = self.save.lock().unwrap();
        if let Some(chat) = self.chats.lock().unwrap().get_mut(chat) {
            chat.shown = Some((title, items));
        }
        self.write(chat)
    }

    /// Saves what the chat said since, with what the panel showed as it last saved it. One it never saved, such as a
    /// talk about the style, stays unsaved.
    fn save_step(&self, chat: &str) -> Result<(), String> {
        let _save = self.save.lock().unwrap();
        self.write(chat)
    }

    /// Writes the chat's file; the caller holds `save`.
    fn write(&self, chat: &str) -> Result<(), String> {
        let (project, mut saved) = {
            let chats = self.chats.lock().unwrap();
            let Some(chat) = chats.get(chat).filter(|chat| chat.project.exists()) else { return Ok(()) };
            let Some((title, items)) = chat.shown.clone() else { return Ok(()) };
            (
                chat.project.clone(),
                SavedChat {
                    agent: chat.agent,
                    session: chat.session.clone(),
                    resumable: chat.resumable,
                    model: chat.model.clone(),
                    history: chat.history.lock().unwrap().clone(),
                    unfinished: chat.unfinished,
                    title,
                    updated_ms: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(err)?.as_millis()
                        as u64,
                    items,
                },
            )
        };
        saved.history.iter_mut().for_each(strip_images);
        forget_thinking(&mut saved.history);
        let dir = chats_dir(&project);
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir).map_err(err)?;
        nuzky_session::write_json_atomic(&dir.join(format!("{chat}.json")), &saved).map_err(err)
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// What went with the message, frozen when it was sent.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromptContext {
    pub selection: Option<Vec<String>>,
    pub playhead_us: Option<i64>,
    #[serde(default)]
    pub frame: bool,
    /// Sent from the Your style page: the message is about the creator's style.
    #[serde(default)]
    pub style: bool,
    /// Make a thumbnail in the AI panel: the agent gets the MCP prompt `thumbnail` instead of the label.
    #[serde(default)]
    pub thumbnail: bool,
    /// What a button of Nuzky's asks for, so what the agent needs for it goes with the message.
    #[serde(default)]
    pub task: Option<Task>,
    /// The pauses the message asks to cut, as Nuzky draws them on the timeline, which the agent cannot see.
    #[serde(default)]
    pub pauses: Vec<nuzky_engine::edit::TimeRange>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

fn timecode(us: i64) -> String {
    let s = us.max(0) as f64 / 1e6;
    format!("{:02}:{:05.2}", (s / 60.0).floor() as i64, s % 60.0)
}

/// What the agent that gets a message has already, and what the message can bring it.
#[derive(Default)]
pub struct Reader {
    pub known: Option<Known>,
    /// The agent has all of `nuzky_mcp::instructions`, the creator's style among them.
    pub styled: bool,
}

/// The message as the agent gets it: the user's words, then what they had selected.
fn prompt(text: &str, context: &PromptContext, project: &nuzky_engine::Project, reader: &Reader) -> String {
    use nuzky_engine::model::{ClipContent, TrackKind};
    let whose = Whose::of(project);
    let thumbnail;
    let text = if context.thumbnail {
        // What the user typed beside Make a thumbnail are their wishes.
        thumbnail =
            nuzky_mcp::thumbnail_prompt(if text.trim().is_empty() { "none" } else { text }, reader.styled, &whose);
        thumbnail.as_str()
    } else {
        text
    };
    let mut lines = Vec::new();
    if let Some(team) = whose.team().filter(|_| context.style) {
        lines.push(format!(
            "[Nuzky] The user writes from the page about the style, with a video of the team {} open: this is about how the team's videos are edited, not only this one. Read the guide's topic style and get_style. Agree on the exact change with them first, then propose it with change_style, changing the rule of the team about it rather than adding another, and say that it holds once they confirm it on that page. Their own style changes from there too, or from a personal video.",
            team.name
        ));
    } else if context.style {
        lines.push(
            "[Nuzky] The user writes from the Your style page: this is about how you edit all their videos, not the open project. Read the guide's topic style and their style with get_style. Agree on the exact change with them first, then make it with change_style, changing the rule they have about it rather than adding another, and say in a sentence what changed; the page shows it at once.".to_owned(),
        );
    }
    if let Some(template) = project.template.as_ref().filter(|_| !context.style) {
        let order = match whose {
            Whose::Personal => "where it gives a rule or a number, over the creator's style",
            Whose::Team(_) => "where the team's style says nothing, over the creator's own style",
        };
        lines.push(format!(
            "[Nuzky] This project is cut like {:?}, a finished video the user chose: follow get_state's template {order}, and take nothing of that video itself.",
            template.name
        ));
    }
    if project.has_timelines() && !context.style {
        let list: Vec<String> = project
            .list_timelines()
            .iter()
            .map(|t| {
                let open = if t.open { ", open now" } else { "" };
                format!("{:?} ({}, {}x{}, {}{open})", t.name, t.id, t.width, t.height, timecode(t.duration_us))
            })
            .collect();
        lines.push(format!(
            "[Nuzky] This project has several timelines, each a video of its own from the same media: {}. The user sees the open one and means it unless they name another; the tools work on it. Read the guide's timelines topic before you open, add or copy to another.",
            list.join("; ")
        ));
    }
    let empty = project.empty_shots().len();
    if empty > 0 && !context.style {
        lines.push(format!(
            "[Nuzky] This project was made from a template and {empty} of its shots are empty (get_state's empty_shots): use_template with shots and no template fills them with the user's footage. Read the guide's template topic first."
        ));
    }
    if let Some(ids) = context.selection.as_ref().filter(|ids| !ids.is_empty()) {
        let clips: Vec<_> = project
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
            .filter(|(_, c)| ids.contains(&c.id))
            .collect();
        let range = clips.iter().map(|(_, c)| c.start_us).min().zip(clips.iter().map(|(_, c)| c.end_us()).max());
        let range = range.map_or(String::new(), |(a, b)| {
            let (a, b) = (a.min(project.duration_us()), b.min(project.duration_us()));
            format!(" covering {}–{} ({a}–{b} µs)", timecode(a), timecode(b))
        });
        let names: Vec<_> = clips
            .iter()
            .map(|(track, clip)| match &clip.content {
                ClipContent::Text { text, .. } => {
                    let kind = if track.is_captions() { "caption" } else { "text" };
                    let text: String = text.chars().take(40).collect();
                    format!("{} ({kind} {text:?})", clip.id)
                }
                ClipContent::Media { asset_id, .. } => {
                    let kind = match track.kind {
                        TrackKind::Audio => "audio track",
                        _ if track.id == nuzky_engine::edit::MAIN_TRACK => "main-track video",
                        _ => "video track",
                    };
                    let name = project.asset(asset_id).map_or(asset_id.as_str(), |a| a.name.as_str());
                    format!("{} ({name:?}, {kind})", clip.id)
                }
                ClipContent::Adjustment { .. } => format!("{} (adjustment layer)", clip.id),
                ClipContent::Shape { kind, .. } => format!("{} ({} shape)", clip.id, kind.name().to_lowercase()),
                ClipContent::Graphic { scene, .. } => {
                    format!("{} (graphic \"{}\")", clip.id, nuzky_engine::graphics::name(scene))
                }
            })
            .collect();
        lines.push(format!("[Nuzky] Selected clips: {}{range}.", names.join(", ")));
    }
    if let Some(at) = context.playhead_us {
        lines.push(format!("[Nuzky] Playhead: {} ({at} µs).", timecode(at)));
        if context.frame {
            lines.push(format!(
                "[Nuzky] The user points at the frame at the playhead: look at it with inspect_frames at {at} µs."
            ));
        }
    }
    if !context.pauses.is_empty() {
        let ranges: Vec<_> = context.pauses.iter().map(|r| format!("{}-{}", r.start_us, r.end_us)).collect();
        lines.push(format!(
            "[Nuzky] The {} pauses the user means, in µs on the timeline as it is now: {}. Nuzky heard them in the sound and left the room the user likes around the words, so transcribe nothing and cut exactly these ranges with rippleDeleteRanges, in one run and in at most five apply_edits calls, from the last pause to the first, so the ranges stay right and the user sees them go. Cut nothing else.",
            ranges.len(),
            ranges.join(", ")
        ));
    }
    if context.thumbnail {
        // A frame the user chose stays: the prompt would otherwise pick one anew.
        for cover in &project.thumbnails {
            let name = match cover.format {
                nuzky_engine::model::ThumbnailFormat::Cover9x16 => "cover_9x16",
                nuzky_engine::model::ThumbnailFormat::Youtube16x9 => "youtube_16x9",
            };
            lines.push(match cover.image.as_deref().and_then(|id| project.asset(id)) {
                Some(image) => format!(
                    "[Nuzky] The project's {name} is made from the image {} ({}): keep that image unless the user's wishes say otherwise.",
                    image.name, image.id
                ),
                None => format!(
                    "[Nuzky] The project's {name} already uses the frame at {} ({} µs): keep that frame unless the user's wishes say otherwise.",
                    timecode(cover.time_us),
                    cover.time_us
                ),
            });
            let overlays: Vec<_> = cover
                .overlays
                .iter()
                .filter_map(|o| project.asset(&o.asset_id))
                .map(|a| format!("{} ({})", a.name, a.id))
                .collect();
            if !overlays.is_empty() {
                lines.push(format!(
                    "[Nuzky] The project's {name} has the images {} over it: keep them unless the user's wishes say otherwise.",
                    overlays.join(", ")
                ));
            }
        }
    }
    for attached in &context.attachments {
        lines.push(match attached.kind {
            AttachmentKind::Image => {
                format!(
                    "[Nuzky] The user attached the picture {}; you see it with this message. To put it in the video or on a cover, add it to the project with import_media.",
                    attached.path
                )
            }
            AttachmentKind::Video => format!(
                "[Nuzky] The user attached the video {}. To see or use it, add it to the project with import_media.",
                attached.path
            ),
        });
    }
    let task = if context.thumbnail { Some(&Task::Thumbnail) } else { context.task.as_ref() };
    let known = task.zip(reader.known.as_ref()).map(|(task, known)| known.for_task(task));
    lines.extend(known.filter(|known| !known.is_empty()));
    if lines.is_empty() { text.to_owned() } else { format!("{text}\n\n{}", lines.join("\n")) }
}

/// The message as the agent gets it, with the pictures attached to it, made for the model in `cache`.
pub fn message(
    cache: &Path,
    text: &str,
    context: &PromptContext,
    project: &nuzky_engine::Project,
    reader: &Reader,
) -> Result<Message, String> {
    let images = context
        .attachments
        .iter()
        .filter(|a| a.kind == AttachmentKind::Image)
        .map(|a| {
            model_image(cache, Path::new(&a.path)).map_err(|error| {
                log::warn!("Attaching {}: {error:#}", a.path);
                format!("Nuzky couldn't read the picture {}. Attach it again.", a.name)
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Message { text: prompt(text, context, project, reader), images })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::Project;

    #[test]
    fn saved_chat_ids_cannot_escape_their_directory() {
        for id in ["a", "Chat-123", &"a".repeat(64)] {
            assert!(validate_chat_id(id).is_ok(), "{id}");
        }
        for id in ["", "../chat", "a/b", "a\\b", "a.json", "é", &"a".repeat(65)] {
            assert!(validate_chat_id(id).unwrap_err().starts_with("INVALID_CHAT:"), "{id}");
        }
    }

    #[test]
    fn a_picture_anthropic_would_refuse_reaches_claude_smaller() {
        let picture = |w: u32, h: u32, value: fn(usize) -> u8| {
            let rgba: Vec<u8> = (0..(w * h * 4) as usize).map(value).collect();
            BASE64_STANDARD.encode(nuzky_engine::enhance::png(&rgba, w, h).unwrap())
        };
        assert_eq!(smaller_picture(&picture(1280, 2372, |_| 255)).unwrap(), None);
        let (mime, data) = smaller_picture(&picture(5120, 1488, |_| 255)).unwrap().unwrap();
        let bytes = BASE64_STANDARD.decode(data).unwrap();
        let made = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        assert_eq!((mime, made.info().width, made.info().height), ("image/png", 2576, 749));
        let noise = picture(2560, 1488, |i| match i % 4 {
            3 => 255,
            _ => ((i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32).pow(2).to_le_bytes()[3],
        });
        assert!(noise.len() > CLAUDE_CHARS, "{}", noise.len());
        let (mime, data) = smaller_picture(&noise).unwrap().unwrap();
        assert!(mime == "image/jpeg" && data.len() <= CLAUDE_CHARS, "{mime} {}", data.len());
    }

    #[test]
    fn saved_chat_history_keeps_text_without_frames() {
        let history = serde_json::json!([{"output": [{"type": "input_text", "text": "Look"},
            {"type": "input_image", "image_url": "data:image/png;base64,private"}]}]);
        let mut saved = history.clone();
        strip_images(&mut saved);
        assert_eq!(saved[0]["output"][0], history[0]["output"][0]);
        assert_eq!(
            saved[0]["output"][1],
            serde_json::json!({"type": "input_text",
            "text": "[A picture you saw earlier; it is not kept.]"})
        );
        assert_eq!(history[0]["output"][1]["type"], "input_image");
        let mut claude = serde_json::json!([{"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1",
            "content": [{"type": "image", "source": {"type": "base64", "data": "private"}}]}]}]);
        strip_images(&mut claude);
        assert_eq!(
            claude[0]["content"][0]["content"][0],
            serde_json::json!({"type": "text", "text": "[A picture you saw earlier; it is not kept.]"})
        );
        let defaults: SavedChat = serde_json::from_str("{}").unwrap();
        assert!(defaults.history.is_empty() && !defaults.resumable && defaults.items.is_null());
        let mut summary: ChatSummary =
            serde_json::from_value(serde_json::json!({"history": history, "items": []})).unwrap();
        summary.id = "chat-1".into();
        assert_eq!(serde_json::to_value(summary).unwrap()["id"], "chat-1");
    }

    #[test]
    fn the_prompt_carries_what_was_selected_when_sent() {
        let project = Project::new("t");
        let context = PromptContext {
            selection: None,
            playhead_us: Some(7_200_000),
            frame: true,
            style: false,
            thumbnail: false,
            task: None,
            pauses: Vec::new(),
            attachments: Vec::new(),
        };
        let text = prompt("Zkrať to", &context, &project, &Reader::default());
        assert!(text.starts_with("Zkrať to\n\n[Nuzky] Playhead: 00:07.20 (7200000 µs)."), "{text}");
        assert!(text.contains("inspect_frames at 7200000 µs"));
        let none = PromptContext {
            selection: Some(Vec::new()),
            playhead_us: None,
            frame: true,
            style: false,
            thumbnail: false,
            task: None,
            pauses: Vec::new(),
            attachments: Vec::new(),
        };
        assert_eq!(prompt("Ahoj", &none, &project, &Reader::default()), "Ahoj");
        let mut templated = project.clone();
        templated.template = Some(nuzky_engine::model::ProjectTemplate {
            name: "reel.mp4".into(),
            summaries: vec!["A new shot every 1.6 s".into()],
            text: "# Template: reel.mp4\n".into(),
        });
        let text = prompt("Sestříhej to", &none, &templated, &Reader::default());
        assert!(text.contains("cut like \"reel.mp4\"") && text.contains("get_state's template"), "{text}");
        use serde_json::{from_value, json};
        let mut selected = Project::new("selection");
        selected.assets = from_value(json!([{
            "id":"song", "name":"My song", "path":"/song.wav", "kind":"audio",
            "durationUs":281_258_145, "width":0, "height":0, "fps":0.0, "hasAudio":true
        }]))
        .unwrap();
        selected.tracks = from_value(json!([
            {"id":"main", "kind":"video", "clips":[{"id":"take", "startUs":0, "durationUs":84_100_000,
                "content":{"type":"media", "assetId":"video", "sourceInUs":0}}]},
            {"id":"music", "kind":"audio", "clips":[{"id":"song-clip", "startUs":0, "durationUs":281_258_145,
                "content":{"type":"media", "assetId":"song", "sourceInUs":0}}]}
        ]))
        .unwrap();
        let selection: PromptContext = from_value(json!({"selection":["song-clip"]})).unwrap();
        let text = prompt("Zkrať to", &selection, &selected, &Reader::default());
        assert!(text.contains("covering 00:00.00–01:24.10 (0–84100000 µs)"), "{text}");
        assert!(text.contains("song-clip (\"My song\", audio track)"), "{text}");
        let attachment = |path: &str, kind| Attachment {
            path: path.into(),
            kind,
            name: String::new(),
            preview: None,
            duration_us: None,
        };
        let attached = PromptContext {
            attachments: vec![
                attachment("/a/shot.png", AttachmentKind::Image),
                attachment("/a/clip.mov", AttachmentKind::Video),
            ],
            ..none
        };
        let text = prompt("", &attached, &project, &Reader::default());
        assert!(
            text.contains("picture /a/shot.png; you see it with this message. To put it in the video or on a cover")
                && text.contains("video /a/clip.mov. To see or use it, add it to the project with import_media"),
            "{text}"
        );
        let style = PromptContext {
            selection: None,
            playhead_us: None,
            frame: false,
            style: true,
            thumbnail: false,
            task: None,
            pauses: Vec::new(),
            attachments: Vec::new(),
        };
        let text = prompt("Nestříhej mi rozloučení", &style, &project, &Reader::default());
        assert!(
            text.starts_with("Nestříhej mi rozloučení\n\n[Nuzky] The user writes from the Your style page")
                && text.contains("change_style"),
            "{text}"
        );
        let thumbnail = PromptContext { thumbnail: true, playhead_us: Some(0), style: false, ..style };
        let text = prompt("", &thumbnail, &project, &Reader::default());
        assert!(text.starts_with("Make a 9:16 cover") && text.contains("export_thumbnail"), "{text}");
        assert!(
            text.contains("wishes, which win over the steps: none") && text.contains("[Nuzky] Playhead: 00:00.00"),
            "{text}"
        );
        let text = prompt("Hook: I QUIT SUGAR", &thumbnail, &project, &Reader::default());
        assert!(text.contains("wishes, which win over the steps: Hook: I QUIT SUGAR"), "{text}");
        let mut covered = Project::new("t");
        covered
            .thumbnails
            .push(serde_json::from_value(serde_json::json!({"format": "cover_9x16", "timeUs": 10_620_000})).unwrap());
        let text = prompt("", &thumbnail, &covered, &Reader::default());
        assert!(
            text.contains("[Nuzky] The project's cover_9x16 already uses the frame at 00:10.62 (10620000 µs)"),
            "{text}"
        );
        covered.assets.push(
            serde_json::from_value(serde_json::json!({"id": "logo", "kind": "image", "path": "/a/logo.png",
            "name": "logo.png", "durationUs": 0, "width": 400, "height": 400, "fps": 0.0, "hasAudio": false}))
            .unwrap(),
        );
        covered.thumbnails[0].overlays = vec![nuzky_engine::model::ThumbnailOverlay {
            asset_id: "logo".into(),
            transform: nuzky_engine::model::Transform::default(),
        }];
        let text = prompt("", &thumbnail, &covered, &Reader::default());
        assert!(
            text.contains("[Nuzky] The project's cover_9x16 has the images logo.png (logo) over it: keep them"),
            "{text}"
        );
    }
}

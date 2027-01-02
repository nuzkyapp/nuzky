//! The AI panel on the phone: Claude on the user's Anthropic API key, a model of OpenRouter on the user's key there, or
//! ChatGPT on the user's plan, signed in with `crates/chatgpt`, editing the open project with Nuzky's tools in the engine through the desktop's AI panel
//! (`nuzky_core::agent_panel`). Its turns stream to the shell as `agent` events; the shell gets the status, never a
//! token or the key once it is kept in the keychain.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use anyhow::{Context, Result};
use nuzky_agent::{AgentEvent, AgentId, Asked, ChatGptRequest, ClaudeRequest, Message, Service, Tools, Turn};
use nuzky_chatgpt::ChatGpt;
use nuzky_core::agent_panel::{
    AgentPanel, PromptContext, Reader, for_claude, forget_saved, in_app_tools, message, project_to_edit,
    validate_chat_id, validate_model_effort,
};
use nuzky_core::key_check::{self, KeyCheck, State};
use nuzky_core::team::{self, Team, TeamEvent};
use nuzky_core::telemetry::AiTurn;
use nuzky_mcp::known::Known;
use nuzky_mcp::sounds::Maker;
use nuzky_oauth::{Entry, Vault};
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::args::Args;
use crate::{assistant, emit, jobs, trash};

/// Tools that cannot work on the phone: plugins are compiled out, there is no yt-dlp, and a timeline for another editor
/// names media by paths no other app can open.
const LEFT_OUT: [&str; 6] =
    ["list_plugins", "plugin_gallery", "save_plugin", "run_plugin", "add_youtube_video", "export_timeline"];

/// `generate_sound` as the phone has it: on a computer the user's Codex makes the sound instead.
fn sound_tool(labs: bool) -> String {
    let both = if labs {
        " ElevenLabs makes sounds too, on the user's account there, for about 1 cent for 5 s of an effect (at most 30 s) and \
15 cents a minute of music. Leave maker out unless the user named one or chose one earlier in this chat; WHICH_MAKER: ask \
them once per chat with suggest_options. PRICE_UNCONFIRMED: ask first."
    } else {
        ""
    };
    let cents = |music, seconds| (nuzky_agent::sound_dollars(music, seconds) * 100.0).round();
    format!(
        "Have an AI of OpenRouter make an effect, ambience or instrumental music, never singing, speech or a named \
artist's style, on the user's OpenRouter API key. Every sound costs them real money: about {effect} cents for 10 s of an \
effect (at most {longest} s), {short} cents for music up to 30 s, which is always 30 s long, and {long} cents for longer \
music (45 s or more). Call it only when the user asked for a made sound, or agreed in this chat after you told them that \
it uses their OpenRouter credit and about how much; else take one from search_sounds. Once per sound, never as takes to \
choose from. OpenRouter gets only description and seconds; the sound can come out longer or shorter than seconds. Runs as \
a job, which can take a minute or more: the result or the job to wait for with job action wait. Result: sound, whose id \
goes to add_sound or mix_sound; it stays in the library and needs no credit. Ask the user to listen. SOUND_REFUSED: \
never ask for it in other words. KEY_MISSING: tell the user to add their OpenRouter key in Settings, AI for editing. CONSENT_MISSING: tell them what it asks. After \
any other failure tell the user why and do not call it again unless they ask.{both}",
        effect = cents(false, 10.0),
        longest = nuzky_agent::LONGEST_EFFECT_SECONDS,
        short = cents(true, 30.0),
        long = cents(true, 60.0),
    )
}

/// Whether the user agreed that descriptions of sounds go to OpenRouter, as the shell last said with a message. A key can
/// be there without it: an iPhone keeps the keychain when the app is deleted.
static SOUNDS_AGREED: AtomicBool = AtomicBool::new(false);

pub fn keep_agreed(args: &Args) {
    SOUNDS_AGREED.store(args.flag("soundsAgreed"), Ordering::Relaxed);
}

/// Who can make the sounds the AI asks for, whichever company runs that AI; why nobody can when none is set up.
pub fn sounds_for_ai() -> Result<Vec<Maker>> {
    let labs = nuzky_mcp::elevenlabs::connected().then_some(Maker::ElevenLabs);
    match (openrouter_for_ai(), labs) {
        (Ok(maker), labs) => Ok([maker].into_iter().chain(labs).collect()),
        (Err(_), Some(labs)) => Ok(vec![labs]),
        (Err(why), None) => Err(why),
    }
}

fn openrouter_for_ai() -> Result<Maker> {
    let maker = sounds()?;
    anyhow::ensure!(
        SOUNDS_AGREED.load(Ordering::Relaxed),
        "CONSENT_MISSING: The user has not agreed yet that OpenRouter gets the descriptions of sounds. Ask them to open \
Audio, Sound effects, Make a sound and describe one: Make asks them to agree, then makes and charges that sound. After \
that they can ask you too."
    );
    Ok(maker)
}

/// The user's account at OpenRouter, which makes sounds whatever AI edits with them.
pub fn sounds() -> Result<Maker> {
    let key = key(Service::OpenRouter)?
        .context("KEY_MISSING: Making a sound needs your OpenRouter API key. Add it in Settings, AI for editing.")?;
    Ok(Maker::OpenRouter(nuzky_agent::OpenRouter { api: reach(Service::OpenRouter).0, key }))
}

/// What the guide, written for a computer, does not know.
const HERE: &str = "This Nuzky is the app on the user's phone. There is no terminal, no desktop window and no folder \
the user can open. Give export_video and export_thumbnail only a file name as path: when the file is done, Nuzky shows it \
under your answer with Save and Share, so say that it is there and never name a path. A preset sets the size, the frame \
rate and the loudness, and the phone's encoder writes HEVC, or H.264 when you give export_video codec h264 with encoder hardware. Leave chapters out of an export: the user shares \
them from Transcript, Chapters. Where the guide sends the user to Get set up or the Transcript tab for a model, say \
Settings. Settings downloads only the face models, which reframe and analyze kind thumbnail_frames read; the larger person \
model comes from the cover editor or when you ask again after the user's next message, so without it leave out only what \
cuts out a person. generate_sound works and costs as its own description says, not on the user's ChatGPT plan as the \
guide does.";

pub static PANEL: LazyLock<AgentPanel> = LazyLock::new(AgentPanel::default);

fn chatgpt() -> ChatGpt {
    ChatGpt::new(nuzky_session::store::data_dir())
}

pub fn status(renew: bool) -> Result<Value> {
    Ok(serde_json::to_value(chatgpt().status(renew)?)?)
}

/// Signs in as a job: the shell opens the `signIn` address in the app and closes it on `signInDone`.
pub fn sign_in(another_account: bool) -> Result<Value> {
    jobs::spawn("signIn", move |cancel, _| {
        let result = chatgpt().sign_in(another_account, cancel, |url| {
            emit("signIn", &json!({ "url": url }), &[]);
            Ok(())
        });
        emit("signInDone", &Value::Null, &[]);
        Ok(serde_json::to_value(result?)?)
    })
}

/// The chats stay to read and go on with once someone is signed in again.
pub fn sign_out() -> Result<Value> {
    leave();
    Ok(serde_json::to_value(chatgpt().sign_out()?)?)
}

/// Claude's models the panel offers, each with the efforts it takes; medium suits editing with many tool calls.
const CLAUDE_MODELS: [(&str, &str); 2] =
    [("claude-opus-5-5", "Claude Opus 5.5"), ("claude-sonnet-5-5", "Claude Sonnet 5.5")];
const CLAUDE_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh"];

/// OpenRouter's models the panel offers, each with the efforts it takes: ones that call tools, look at pictures and
/// answer the Messages API there (https://openrouter.ai/api/v1/models).
const OPENROUTER_MODELS: [(&str, &str, &[&str]); 8] = [
    ("anthropic/claude-opus-5.6", "Claude Opus 5.6", CLAUDE_EFFORTS),
    ("anthropic/claude-sonnet-5.6", "Claude Sonnet 5.6", CLAUDE_EFFORTS),
    ("anthropic/claude-haiku-5.5", "Claude Haiku 5.5", CLAUDE_EFFORTS),
    ("openai/gpt-6.3-astra", "GPT-6.3 Astra", CLAUDE_EFFORTS),
    ("openai/gpt-6.2-sol", "GPT-6.2 Sol", CLAUDE_EFFORTS),
    ("google/gemini-4-neon", "Gemini 4 Neon", CLAUDE_EFFORTS),
    ("moonshotai/kimi-k3.2-flash", "Kimi K3.2 Flash", CLAUDE_EFFORTS),
    ("z-ai/glm-5.4", "GLM 5.4", &["low", "high"]),
];

/// The services the user can add an API key for.
const SERVICES: [Service; 2] = [Service::Anthropic, Service::OpenRouter];

/// The service the shell names as it does the AI of a chat.
pub fn service(provider: AgentId) -> Result<Service> {
    SERVICES.into_iter().find(|service| service.agent() == provider).context("This AI has no API key")
}

/// A service's key in the keychain.
fn entry(service: Service) -> Entry<'static> {
    Entry { name: service.name(), host_id: "api key" }
}

/// Where a service answers and where its key is kept. Debug builds can talk to a test server on 127.0.0.1
/// (`NUZKY_ANTHROPIC_API`, `NUZKY_OPENROUTER_API`) with each key in a file beside `NUZKY_TEST_KEYCHAIN`, as the desktop's can
/// to one for ChatGPT.
fn reach(service: Service) -> (String, Vault) {
    #[cfg(debug_assertions)]
    {
        let api = match service {
            Service::Anthropic => "NUZKY_ANTHROPIC_API",
            Service::OpenRouter => "NUZKY_OPENROUTER_API",
        };
        if let Some(mut keys) = std::env::var_os("NUZKY_TEST_KEYCHAIN") {
            keys.push(format!(".{}", service.name().to_lowercase()));
            let api = std::env::var(api).ok().filter(|api| api.starts_with("http://127.0.0.1:"));
            return (api.unwrap_or_else(|| service.api().to_owned()), Vault::File(keys.into()));
        }
    }
    (service.api().to_owned(), Vault::Keychain)
}

fn key(service: Service) -> Result<Option<String>> {
    reach(service).1.load(entry(service))
}

/// Whether a key is kept for each service, with its last characters so the user can tell which one.
pub fn keys() -> Result<Value> {
    let mut all = json!({});
    for service in SERVICES {
        let key = key(service)?;
        let hint = key.as_deref().map(|key| format!("…{}", &key[key.len().saturating_sub(4)..]));
        all[json!(service.agent()).as_str().unwrap_or_default()] = json!({ "key": key.is_some(), "hint": hint });
    }
    Ok(all)
}

/// Keeps a key unless its service rejects it, and says what the check came to: one that can't be checked now is kept too.
pub fn set_key(service: Service, key: &str) -> Result<Value> {
    let key = key.trim();
    let (what, start) = match service {
        Service::Anthropic => ("an Anthropic", "sk-ant-"),
        Service::OpenRouter => ("an OpenRouter", "sk-or-"),
    };
    anyhow::ensure!(key.starts_with(start) && key.is_ascii(), "That isn't {what} API key. It starts with {start}.");
    let (api, vault) = reach(service);
    let check = key_check::ai(service, &api, key);
    anyhow::ensure!(check.state != State::Rejected, check.detail.unwrap_or_default());
    let ended = end_chats(service)?;
    vault.save(entry(service), &key)?;
    Ok(json!({ "keys": keys()?, "ended": ended, "check": check }))
}

/// Checks a kept key again: an AI's by the name the shell has for it, ElevenLabs' or Freesound's.
pub fn check_kept(whose: &str) -> Result<KeyCheck> {
    Ok(match whose {
        "elevenlabs" => key_check::connected_elevenlabs(),
        "freesound" => key_check::freesound(),
        provider => {
            let service = service(serde_json::from_value(json!(provider))?)?;
            let (api, vault) = reach(service);
            let key: String = vault.load(entry(service))?.context("KEY_MISSING: There is no API key any more.")?;
            key_check::ai(service, &api, &key)
        }
    })
}

pub fn forget_key(service: Service) -> Result<Value> {
    let ended = end_chats(service)?;
    reach(service).1.delete(entry(service))?;
    Ok(json!({ "keys": keys()?, "ended": ended }))
}

/// Ends the service's conversations, the saved ones too, as one begun under a key is never sent on under another or
/// none; says whether one was going on. What they show stays to read, and the other AIs' go on.
fn end_chats(service: Service) -> Result<bool> {
    let ended = PANEL.end(|agent| agent == service.agent());
    forget_saved(trash::chats(&nuzky_session::store::data_dir()), service.agent())?;
    Ok(ended)
}

/// Claude's models and OpenRouter's when their key is kept, then ChatGPT's when signed in.
pub fn models() -> Result<Value> {
    let model = |slug: &str, name: &str, efforts: &[&str]| {
        let default = if efforts.contains(&"medium") { "medium" } else { efforts[0] };
        json!({ "slug": slug, "displayName": name, "efforts": efforts, "defaultEffort": default })
    };
    let mut list: Vec<Value> = Vec::new();
    if key(Service::Anthropic)?.is_some() {
        list.extend(CLAUDE_MODELS.iter().map(|(slug, name)| model(slug, name, CLAUDE_EFFORTS)));
    }
    if key(Service::OpenRouter)?.is_some() {
        list.extend(OPENROUTER_MODELS.iter().map(|(slug, name, efforts)| model(slug, name, efforts)));
    }
    match chatgpt().models() {
        Ok(models) => list.extend(serde_json::to_value(models)?.as_array().cloned().unwrap_or_default()),
        Err(error) if list.is_empty() => return Err(error),
        Err(_) => {}
    }
    Ok(Value::from(list))
}

/// The service that runs `model` on the user's key; none for ChatGPT's. OpenRouter names a model by its company too.
fn service_of(model: &str) -> Option<Service> {
    if model.contains('/') {
        return Some(Service::OpenRouter);
    }
    model.starts_with("claude-").then_some(Service::Anthropic)
}

/// The AI behind `model` for a question outside the panel; none when it has no key or is signed out.
pub fn asked(model: String) -> Option<Asked> {
    if let Some(service) = service_of(&model) {
        let key = key(service).ok()??;
        return Some(Asked::ClaudeApi { service, api: reach(service).0, key, model });
    }
    chatgpt().access_token(false).ok()?;
    let token = Arc::new(|renew| chatgpt().access_token(renew));
    Some(Asked::ChatGpt { api: chatgpt().api().to_owned(), model, token })
}

pub struct Send {
    pub turn: String,
    pub chat: String,
    pub text: String,
    pub model: String,
    pub effort: Option<String>,
    pub context: PromptContext,
    /// Several agents on the message, when the user chose more than one.
    pub team: Option<team::Ask>,
}

/// How many agents of a team work at once on a phone; the others start as those end. Each holds its conversation with
/// the pictures it looked at, and what they render takes turns anyway.
const AT_ONCE: usize = 2;

/// Sends a message about the open project in the chat and under the id the shell gave it; the answer arrives as `agent`
/// events with that id.
pub fn send(host: &Arc<Host>, path: &Path, cache: &Path, send: Send) -> Result<Value> {
    validate_model_effort(Some(&send.model), send.effort.as_deref()).map_err(anyhow::Error::msg)?;
    validate_chat_id(&send.chat).map_err(anyhow::Error::msg)?;
    let stops = PANEL.begin().map_err(anyhow::Error::msg)?;
    let project = project_to_edit(host, "").map_err(anyhow::Error::msg)?;
    // What was said to one of them is not sent to another company, so another AI starts the conversation afresh.
    let service = service_of(&send.model);
    let agent = service.map_or(AgentId::ChatGpt, Service::agent);
    let conversation = PANEL.conversation(host, path, &send.chat, agent, Some(&send.model), true);
    let guide = format!("{}\n\n{HERE}", nuzky_mcp::instructions(&nuzky_mcp::team_style::Whose::of(&project)));
    PANEL.guided(&send.chat, &guide);
    if PANEL.cancelled(&send.turn) {
        emit("agent", &json!({ "turn": send.turn, "type": "done", "stopped": true }), &[]);
        return Ok(Value::Null);
    }
    let mut tools = nuzky_mcp::tool_list()?;
    if let Some(list) = tools.as_array_mut() {
        let labs = nuzky_mcp::elevenlabs::connected();
        list.retain(|tool| {
            let name = tool["name"].as_str().unwrap_or_default();
            !LEFT_OUT.contains(&name) && (labs || name != "dub_video")
        });
        for tool in list.iter_mut().filter(|tool| tool["name"] == "generate_sound") {
            tool["description"] = json!(sound_tool(labs));
        }
    }
    let reader = Reader { known: Known::new(host, path, &conversation.owner).ok(), styled: true };
    let mut prompt = message(cache, &send.text, &send.context, &project, &reader).map_err(anyhow::Error::msg)?;
    let run = in_app_tools(host.clone(), path, conversation.owner.clone(), Some(assistant::phone(cache)))?;
    let session = Some(conversation.session.clone());
    let using = Using { service, model: send.model.clone(), effort: send.effort, guide, tools, session };
    let team = match send.team {
        Some(ask) => {
            anyhow::ensure!(
                agent == AgentId::Claude,
                "Several agents work only with Claude, not with {}.",
                agent.name()
            );
            prompt.text.push_str(&format!("\n\n{}", team::plan::first_prompt(ask)));
            let pocket = Pocket {
                host: Arc::downgrade(host),
                path: path.to_owned(),
                cache: cache.to_owned(),
                chat: send.chat.clone(),
                turn: send.turn.clone(),
                owner: conversation.owner.clone(),
                using: using.clone(),
                stops,
            };
            Some(Team::new(ask, Box::new(pocket)).map_err(anyhow::Error::msg)?)
        }
        None => None,
    };
    PANEL.set_team(team.clone());
    let turn = send.turn.clone();
    let (chat, events) = (send.chat, turn.clone());
    // Claude on the user's key, which is not Claude Code as on the computer.
    let name = service.map_or(agent.name(), Service::name);
    let mut telemetry = AiTurn::new(name, Some(&send.model), &chat, &send.text);
    let not_started = telemetry.clone();
    let (working, host, owner) = (team.clone(), Arc::downgrade(host), conversation.owner);
    let emit = move |event: AgentEvent| {
        if let Some(turn) = &mut telemetry {
            turn.see(&event);
        }
        let Some(team) = &working else { return show(&chat, &events, event) };
        let copies = |plan| work_on_copies(team, &host, &chat, &owner, plan);
        for event in team.see(event, copies) {
            show(&chat, &events, event);
        }
    };
    jobs::ai_started(&turn);
    let started = using.start(prompt, conversation.history, run, emit);
    let started = started.inspect_err(|error| {
        jobs::ai_ended(&turn, false);
        if let Some(team) = &team {
            team.over();
        }
        if let Some(turn) = &not_started {
            turn.not_started(&format!("{error:#}"));
        }
    })?;
    PANEL.started(send.turn, started, stops);
    Ok(Value::Null)
}

/// The AI the user chose, for each agent on a message.
#[derive(Clone)]
struct Using {
    /// None for ChatGPT.
    service: Option<Service>,
    model: String,
    effort: Option<String>,
    guide: String,
    tools: Value,
    session: Option<String>,
}

impl Using {
    fn start(
        &self,
        prompt: Message,
        history: Arc<Mutex<Vec<Value>>>,
        run: Arc<dyn Tools>,
        emit: impl FnMut(AgentEvent) + std::marker::Send + 'static,
    ) -> Result<Turn> {
        let Using { service, model, effort, guide, tools, session } = self.clone();
        if let Some(service) = service {
            let key = key(service)?.with_context(|| {
                format!("NOT_SIGNED_IN: Add your {} API key in Settings, AI for editing.", service.company())
            })?;
            let (api, run) = (reach(service).0, for_claude(run));
            return Turn::claude_api(
                ClaudeRequest { service, api, key, model, effort, guide, tools, prompt, session, history, run },
                emit,
            );
        }
        let api = chatgpt().api().to_owned();
        let token = Arc::new(|renew| chatgpt().access_token(renew));
        Turn::chatgpt(ChatGptRequest { api, model, effort, guide, tools, prompt, history, token, run }, emit)
    }
}

/// Shows an event of the message `turn`, once its chat has noted it.
fn show(chat: &str, turn: &str, event: AgentEvent) {
    if PANEL.on_event(chat, &event) {
        let mut value = serde_json::to_value(&event).unwrap_or_default();
        value["turn"] = json!(turn);
        emit("agent", &value, &[]);
    }
    match event {
        AgentEvent::Done { stopped } => ended(turn.to_owned(), stopped),
        AgentEvent::Error { .. } => ended(turn.to_owned(), false),
        _ => {}
    }
}

fn work_on_copies(team: &Arc<Team>, host: &Weak<Host>, chat: &str, owner: &str, plan: Option<String>) {
    // Its project closed as the first agent ended, which stopped the team.
    let Some(host) = host.upgrade() else { return team.over() };
    let (team, chat, owner) = (team.clone(), chat.to_owned(), owner.to_owned());
    std::thread::spawn(move || team.work(host, owner, chat, plan));
}

/// The phone's app for several agents on one message.
struct Pocket {
    host: Weak<Host>,
    path: PathBuf,
    cache: PathBuf,
    chat: String,
    turn: String,
    owner: String,
    using: Using,
    /// The stops before the message: one that came at any time since stops the first agent as it goes on.
    stops: u64,
}

impl team::Shell for Pocket {
    fn at_once(&self) -> usize {
        AT_ONCE
    }

    fn start(
        &self,
        start: team::Start,
        emit: Box<dyn FnMut(AgentEvent) + std::marker::Send>,
    ) -> Result<team::Started, String> {
        let run = in_app_tools(start.host, &start.project, start.owner, Some(assistant::phone(&self.cache)));
        let history = PANEL.fork(&self.chat, &start.session);
        let turn = run.and_then(|run| self.using.start(start.prompt, history, run, emit));
        Ok(team::Started { turn: turn.map_err(|error| format!("{error:#}"))?, with: None })
    }

    fn go_on(&self, prompt: Message) -> Result<(), String> {
        let host = self.host.upgrade().filter(crate::is_open).ok_or("Another project is open.")?;
        let now = PANEL.conversation_now(&self.chat, &self.owner).ok_or("The chat is gone.")?;
        let (chat, turn) = (self.chat.clone(), self.turn.clone());
        let emit = move |event: AgentEvent| {
            if matches!(event, AgentEvent::Done { .. } | AgentEvent::Error { .. }) {
                PANEL.set_team(None);
            }
            show(&chat, &turn, event);
        };
        let run = in_app_tools(host, &self.path, now.owner, Some(assistant::phone(&self.cache)));
        let started = run.and_then(|run| self.using.start(prompt, now.history, run, emit));
        PANEL.started(self.turn.clone(), started.map_err(|error| format!("{error:#}"))?, self.stops);
        Ok(())
    }

    fn emit(&self, event: TeamEvent) {
        let mut value = serde_json::to_value(&event).unwrap_or_default();
        value["turn"] = json!(self.turn);
        emit("agent", &value, &[]);
    }

    fn end(&self, event: AgentEvent) {
        show(&self.chat, &self.turn, event);
    }
}

/// Puts a version an agent made in place of the project; the chat goes on with that agent.
pub fn use_look(host: &Arc<Host>, chat: &str, version: u64, session: Option<&str>) -> Result<()> {
    validate_chat_id(chat).map_err(anyhow::Error::msg)?;
    anyhow::ensure!(!PANEL.working(), "Wait for the answer, or stop it");
    team::use_look(host, &PANEL, version)?;
    if let Some(session) = session {
        PANEL.follow(chat, session);
    }
    Ok(())
}

/// The answer to the message `turn` ended. A job it left running, such as an export, goes on, and to the system the AI's
/// work ends with the last of those, as the user may leave the phone to it too.
fn ended(turn: String, stopped: bool) {
    // Looking at the videos helps only an answer; what it saw is kept, and the next message goes on from there.
    PANEL.stop_kind(nuzky_session::jobs::MAP);
    let left = || {
        PANEL
            .jobs()
            .into_iter()
            .find(|job| job["status"] == "running" && job["kind"] != nuzky_session::jobs::MAP)
            .filter(|_| !PANEL.working())
    };
    if stopped || left().is_none() {
        return jobs::ai_ended(&turn, stopped);
    }
    std::thread::spawn(move || {
        while let Some(job) = left() {
            jobs::ai_left(&turn, job["kind"].as_str().unwrap_or_default(), &job["progress"]);
            std::thread::sleep(Duration::from_millis(500));
        }
        jobs::ai_ended(&turn, false);
    });
}

/// Stops the AI, also a message still starting, which then stops as soon as it runs: Nuzky ends the open run first,
/// so the editor unlocks at once whatever the AI does, and the jobs it started stop.
pub fn stop(host: &Arc<Host>, turn: Option<&str>) -> Result<Value> {
    PANEL.stop_turn(|| host.clone(), turn).map_err(anyhow::Error::msg)?;
    if turn.is_none()
        && let Err(error) = host.stop_run()
        && !error.to_string().starts_with("INVALID_RUN")
    {
        return Err(error);
    }
    Ok(Value::Null)
}

/// `stop` for the open project, as the system asks while Nuzky is in the background.
pub fn stop_open(turn: &str) -> Result<Value> {
    crate::with_open(|open, _| open.host.clone()).map_or(Ok(Value::Null), |host| stop(&host, Some(turn)))
}

/// Stops the message the AI works on and the jobs it started, as when its project closes; its chats stay.
pub fn leave() {
    PANEL.stop();
    PANEL.stop_jobs();
}

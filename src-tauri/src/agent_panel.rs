//! The AI panel: runs the user's own agent for one message at a time, with Nuzky's MCP bridge
//! as its only tools, or ChatGPT on the user's plan with Nuzky's tools run in the app, and streams
//! what it does to the UI as `agent` events. The conversations themselves are `nuzky_core::agent_panel`'s.

use crate::{AppState, CmdResult, chatgpt, connect, err, store};
use nuzky_agent::{AgentEvent, AgentId, AgentInfo, ChatGptRequest, McpServer, Message, Turn, TurnRequest};
use nuzky_chatgpt::Model as AgentModel;
use nuzky_core::agent_panel::{
    self as shared, ChatSummary, OpenedChat, PromptContext, project_to_edit, validate_chat_id, validate_model_effort,
};
use nuzky_core::team::{self, Team, TeamEvent};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};

pub use nuzky_core::agent_panel::AgentPanel;
pub(crate) use nuzky_core::agent_panel::chats_dir;

enum Start {
    Cli(TurnRequest),
    ChatGpt(ChatGptRequest),
}

#[derive(Serialize, Clone)]
struct PanelEvent<'a> {
    chat: &'a str,
    #[serde(flatten)]
    event: &'a AgentEvent,
}

/// An empty folder of Nuzky's own outside the home folder, so no CLAUDE.md, AGENTS.md or
/// project settings above it load into the agent.
fn work_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("nuzky-agent")
}

#[tauri::command]
pub async fn agent_list() -> CmdResult<Vec<AgentInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        [AgentId::Claude, AgentId::Codex, AgentId::Opencode, AgentId::Antigravity].map(nuzky_agent::find).to_vec()
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn agent_chats(app: AppHandle) -> CmdResult<Vec<ChatSummary>> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = app.state::<AppState>().session.lock().unwrap().path.clone();
        shared::list_chats(&path)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn agent_chat_open(app: AppHandle, chat: String) -> CmdResult<OpenedChat> {
    validate_chat_id(&chat)?;
    tauri::async_runtime::spawn_blocking(move || {
        let project = app.state::<AppState>().session.lock().unwrap().path.clone();
        app.state::<AgentPanel>().open_chat(project, chat)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn agent_chat_save(app: AppHandle, chat: String, title: String, items: Value) -> CmdResult<()> {
    validate_chat_id(&chat)?;
    tauri::async_runtime::spawn_blocking(move || app.state::<AgentPanel>().save_chat(&chat, title, items))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn agent_models(agent: AgentId) -> CmdResult<Vec<AgentModel>> {
    tauri::async_runtime::spawn_blocking(move || match agent {
        // An older Claude Code that does not name its models still takes these aliases.
        AgentId::Claude => {
            Ok(nuzky_agent::find(agent).path.and_then(|path| claude_listed(&path)).unwrap_or_else(|| {
                [("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")]
                    .map(|(slug, name)| AgentModel {
                        slug: slug.into(),
                        display_name: name.into(),
                        efforts: nuzky_chatgpt::EFFORTS.map(str::to_owned).into(),
                        default_effort: None,
                    })
                    .into()
            }))
        }
        AgentId::Codex => {
            let failed = "MODELS_FAILED: Couldn't list Codex's models. Try again.";
            let path = nuzky_agent::find(agent).path.ok_or(failed)?;
            let output = nuzky_agent::run(&path, &["debug", "models"], &[], None, std::time::Duration::from_secs(15))
                .map_err(|_| failed)?
                .ok_or(failed)?;
            if !output.status.success() {
                return Err(failed.into());
            }
            codex_models(&output.stdout).map_err(|_| failed.into())
        }
        // Run on the panel's own config, as a turn is, so providers only the user's config adds are not offered. `run`
        // cannot remove a variable, and OpenCode takes an empty one as unset.
        AgentId::Opencode => {
            let failed = "MODELS_FAILED: Couldn't list OpenCode's models. Try again.";
            let path = nuzky_agent::find(agent).path.ok_or(failed)?;
            let config = work_dir().to_string_lossy().into_owned();
            let output = nuzky_agent::run(
                &path,
                &["models", "--pure"],
                &[
                    ("XDG_CONFIG_HOME", &config),
                    ("PWD", &config),
                    ("OPENCODE_DISABLE_PROJECT_CONFIG", "true"),
                    ("OPENCODE_TEST_HOME", &config),
                    ("OPENCODE_CONFIG", ""),
                    ("OPENCODE_CONFIG_DIR", ""),
                    ("OPENCODE_CONFIG_CONTENT", ""),
                ],
                None,
                std::time::Duration::from_secs(15),
            )
            .map_err(|_| failed)?
            .ok_or(failed)?;
            let models: Vec<AgentModel> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .filter(|slug| slug.contains('/'))
                .map(|slug| AgentModel {
                    slug: slug.into(),
                    display_name: slug.into(),
                    efforts: Vec::new(),
                    default_effort: None,
                })
                .collect();
            if !output.status.success() || models.is_empty() {
                return Err(failed.into());
            }
            Ok(models)
        }
        AgentId::ChatGpt => chatgpt::chatgpt().models().map_err(err),
        // Without a PATH, as in a turn: signed out, agy would open the browser at Google's sign-in and wait.
        AgentId::Antigravity => {
            let failed = "MODELS_FAILED: Couldn't list Gemini's models. Sign in to Antigravity CLI in a terminal, then try again.";
            let path = nuzky_agent::find(agent).path.ok_or(failed)?;
            let output = nuzky_agent::run_without_path(&path, &["models"], std::time::Duration::from_secs(15))
                .map_err(|_| failed)?
                .ok_or(failed)?;
            let models: Vec<AgentModel> = nuzky_agent::antigravity_models(&output.stdout)
                .into_iter()
                .map(|(slug, display_name)| AgentModel { slug, display_name, efforts: Vec::new(), default_effort: None })
                .collect();
            if !output.status.success() || models.is_empty() {
                return Err(failed.into());
            }
            Ok(models)
        }
    })
    .await
    .map_err(err)?
}

/// Claude Code names its models only to a client that starts a session, so this starts one and sends
/// nothing to the model. The user's settings stay, as they pick what each alias runs.
fn claude_listed(path: &Path) -> Option<Vec<AgentModel>> {
    let args = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources",
        "user",
        "--settings",
        r#"{"disableAllHooks":true}"#,
        "--strict-mcp-config",
        "--tools",
        "",
        "--disable-slash-commands",
        "--no-session-persistence",
    ];
    let request = br#"{"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}
"#;
    let output = nuzky_agent::run_with_input(path, &args, &[], None, Some(request), std::time::Duration::from_secs(15))
        .ok()??;
    claude_models(&output.stdout).filter(|models| !models.is_empty())
}

/// The models from Claude Code's answer to `initialize`, without its Default, which the menu has
/// already, and once per model, since the user's settings can point two aliases at the same one.
fn claude_models(stdout: &[u8]) -> Option<Vec<AgentModel>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        value: String,
        resolved_model: Option<String>,
        display_name: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        supports_effort: bool,
        #[serde(default)]
        supported_effort_levels: Vec<String>,
    }
    let answer = String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|v| v["type"] == "control_response" && v["response"]["request_id"] == "models")?;
    let entries: Vec<Entry> = serde_json::from_value(answer["response"]["response"]["models"].clone()).ok()?;
    let mut seen = std::collections::HashSet::new();
    Some(
        entries
            .into_iter()
            .filter(|m| {
                m.value != "default" && seen.insert(m.resolved_model.clone().unwrap_or_else(|| m.value.clone()))
            })
            .map(|m| {
                // "Sonnet" says which version only in its description, "Sonnet 5.5 · Efficient for…".
                let versioned = m.description.split(" · ").next().filter(|first| {
                    first.starts_with(&m.display_name) && !m.display_name.chars().any(|c| c.is_ascii_digit())
                });
                let efforts = if m.supports_effort {
                    m.supported_effort_levels
                        .into_iter()
                        .filter(|effort| nuzky_chatgpt::EFFORTS.contains(&effort.as_str()))
                        .collect()
                } else {
                    Vec::new()
                };
                AgentModel {
                    display_name: versioned.map_or(m.display_name.clone(), str::to_owned),
                    slug: m.value,
                    efforts,
                    default_effort: None,
                }
            })
            .collect(),
    )
}

fn codex_models(bytes: &[u8]) -> serde_json::Result<Vec<AgentModel>> {
    #[derive(Deserialize)]
    struct Level {
        effort: String,
    }
    #[derive(Deserialize)]
    struct Entry {
        slug: String,
        display_name: String,
        visibility: String,
        priority: i64,
        #[serde(default)]
        supported_reasoning_levels: Vec<Level>,
        default_reasoning_level: Option<String>,
    }
    #[derive(Deserialize)]
    struct Catalog {
        models: Vec<Entry>,
    }
    let mut models = serde_json::from_slice::<Catalog>(bytes)?.models;
    models.retain(|m| m.visibility == "list");
    models.sort_by_key(|m| m.priority);
    Ok(models
        .into_iter()
        .map(|m| {
            let efforts: Vec<String> = m
                .supported_reasoning_levels
                .into_iter()
                .map(|level| level.effort)
                .filter(|effort| nuzky_chatgpt::EFFORTS.contains(&effort.as_str()))
                .collect();
            let default_effort = m.default_reasoning_level.filter(|effort| efforts.contains(effort));
            AgentModel { slug: m.slug, display_name: m.display_name, efforts, default_effort }
        })
        .collect())
}

/// Sends a message in the chat the UI named, under the id it gave the message; the answer arrives
/// as `agent` events for the chat. The UI names both before sending, so even an agent that fails
/// at once reaches it, and Stop works while the message is still starting.
#[tauri::command]
#[allow(clippy::too_many_arguments, reason = "one argument per field the panel sends")]
pub async fn agent_send(
    app: AppHandle,
    agent: AgentId,
    chat: String,
    turn: String,
    text: String,
    context: PromptContext,
    model: Option<String>,
    effort: Option<String>,
    team: Option<team::Ask>,
) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || send(&app, agent, chat, turn, &text, &context, model, effort, team))
        .await
        .map_err(err)?
}

/// Why a turn could not start, in Nuzky's words: the error's code and the system's cause, without the agent's path,
/// which would hide the cause in what is sent.
fn start_reason(error: &anyhow::Error) -> String {
    let top = error.to_string();
    let cause = error.root_cause().to_string();
    let code = top.split_once(':').map(|(code, _)| code);
    match code.filter(|code| !code.is_empty() && code.bytes().all(|c| c.is_ascii_uppercase() || c == b'_')) {
        Some(code) if cause != top => format!("{code}: {cause}"),
        _ => cause,
    }
}

#[allow(clippy::too_many_arguments, reason = "one argument per field the panel sends")]
fn send(
    app: &AppHandle,
    agent: AgentId,
    chat: String,
    turn: String,
    text: &str,
    context: &PromptContext,
    model: Option<String>,
    effort: Option<String>,
    team: Option<team::Ask>,
) -> CmdResult<()> {
    validate_model_effort(model.as_deref(), effort.as_deref())?;
    validate_chat_id(&chat)?;
    let telemetry_model = model.clone();
    let panel = app.state::<AgentPanel>();
    // The panel's lock and the session's are never held together, so Stop and edit cannot deadlock with this.
    let stops = panel.begin()?;
    let state = app.state::<AppState>();
    let (project, path, host) = {
        let current = state.session.lock().unwrap();
        (project_to_edit(&current.host, " in the top bar")?, current.path.clone(), current.host.clone())
    };
    let opened = host.clone();
    let conversation = panel.conversation(&host, &path, &chat, agent, model.as_deref(), agent == AgentId::ChatGpt);
    let mut prompt = shared::message(&store::cache_dir(), text, context, &project)?;
    let team = match team {
        Some(ask) if agent == AgentId::Claude => {
            prompt.text.push_str(&format!("\n\n{}", team::plan::first_prompt(ask)));
            let desk = Desk {
                app: app.clone(),
                host: std::sync::Arc::downgrade(&host),
                path: path.clone(),
                chat: chat.clone(),
                turn: turn.clone(),
                owner: conversation.owner.clone(),
                model: model.clone(),
                effort: effort.clone(),
                stops,
            };
            Some(Team::new(ask, Box::new(desk))?)
        }
        Some(_) => return Err(format!("Several agents work only with Claude Code, not with {}.", agent.name())),
        None => None,
    };
    panel.set_team(team.clone());
    let id = chat;
    let request = if agent == AgentId::ChatGpt {
        Start::ChatGpt(ChatGptRequest {
            api: chatgpt::chatgpt().api().to_owned(),
            model: model.ok_or("Choose a ChatGPT model first.")?,
            effort,
            guide: nuzky_mcp::instructions(),
            tools: nuzky_mcp::tool_list().map_err(err)?,
            prompt,
            history: conversation.history,
            token: std::sync::Arc::new(|renew| chatgpt::chatgpt().access_token(renew)),
            run: shared::in_app_tools(host, &path, conversation.owner.clone(), None).map_err(err)?,
        })
    } else {
        Start::Cli(cli_request(
            agent,
            &path,
            conversation.owner.clone(),
            (conversation.session, conversation.resumable, None),
            (model, effort),
            prompt,
        )?)
    };
    if panel.cancelled(&turn) {
        if let Some(team) = &team {
            team.over();
        }
        app.emit("agent", PanelEvent { chat: &id, event: &AgentEvent::Done { stopped: true } }).ok();
        return Ok(());
    }
    let (handle, chat_id) = (app.clone(), id.clone());
    let (working, owner, project) = (team.clone(), conversation.owner, std::sync::Arc::downgrade(&opened));
    let mut telemetry = crate::telemetry::AiTurn::new(agent.name(), telemetry_model.as_deref(), &id, text);
    let not_started = telemetry.clone();
    // Kept by the turn's reader, which ends with the turn.
    let awake = crate::awake::hold();
    let emit = move |event| {
        let _ = &awake;
        if let AgentEvent::Error { code, .. } = &event {
            log::warn!(target: "agent", "{} failed ({code:?})", agent.name());
        }
        if let Some(turn) = &mut telemetry {
            turn.see(&event);
        }
        let Some(team) = &working else { return show(&handle, &chat_id, &event) };
        let copies = |plan| work_on_copies(&handle, team, &project, (&chat_id, &owner), plan);
        for event in team.see(event, copies) {
            show(&handle, &chat_id, &event);
        }
    };
    let started = match request {
        Start::Cli(request) => Turn::start(request, emit),
        Start::ChatGpt(request) => Turn::chatgpt(request, emit),
    }
    .map_err(|error| {
        if let Some(team) = &team {
            team.over();
        }
        let reason = start_reason(&error);
        log::warn!(target: "agent", "{} could not start: {reason}", agent.name());
        if let Some(turn) = &not_started {
            turn.not_started(&reason);
        }
        err(error)
    })?;
    panel.started(turn, started, stops);
    Ok(())
}

/// Shows an event of the panel's agent, once its chat has noted it.
fn show(app: &AppHandle, chat: &str, event: &AgentEvent) {
    if app.state::<AgentPanel>().on_event(chat, event) {
        app.emit("agent", PanelEvent { chat, event }).ok();
    }
}

/// How `agent` runs as a program on the project at `path`: in the conversation `(id, whether it goes on, the one it
/// forks)`, with the model and effort the user chose.
fn cli_request(
    agent: AgentId,
    path: &Path,
    owner: String,
    (session, resume, fork_of): (String, bool, Option<String>),
    (model, effort): (Option<String>, Option<String>),
    prompt: Message,
) -> CmdResult<TurnRequest> {
    let info = nuzky_agent::find(agent);
    let exe = info.path.ok_or_else(|| format!("NOT_INSTALLED: {} is not installed.", agent.name()))?;
    // The bridge attaches to this window's project by its path: `--current` names whatever project
    // the window opened last made current, which may be another Nuzky window's.
    let bridge = connect::Command::this_app().map_err(err)?;
    let args = vec!["mcp".into(), "--project".into(), path.to_string_lossy().into_owned(), "--allow-write".into()];
    // The agent's own `nuzky mcp` reads the creator's style itself, so it needs the same data folder.
    let mut env: Vec<_> = ["XDG_RUNTIME_DIR", "NUZKY_DATA_DIR"]
        .into_iter()
        .filter_map(|var| std::env::var(var).ok().map(|value| (var.to_owned(), value)))
        .collect();
    env.push((nuzky_mcp::bridge::CONVERSATION_VAR.to_owned(), owner));
    let tools = if agent == AgentId::Antigravity { nuzky_mcp::tool_list().map_err(err)? } else { Value::Null };
    let instructions = if agent == AgentId::Antigravity { nuzky_mcp::instructions() } else { String::new() };
    Ok(TurnRequest {
        agent,
        exe,
        session,
        resume,
        fork_of,
        model,
        effort,
        prompt,
        cwd: work_dir(),
        mcp: McpServer { command: bridge.program.into(), args, env, tools, instructions },
    })
}

/// Sends the other agents off once the first one is done, on a thread of their own: this one is its reader, which ends.
fn work_on_copies(
    app: &AppHandle,
    team: &std::sync::Arc<Team>,
    project: &std::sync::Weak<nuzky_session::host::Host>,
    (chat, owner): (&str, &str),
    plan: Option<String>,
) {
    // Its project closed as the first agent ended, which stopped the team.
    let Some(host) = project.upgrade() else { return team.over() };
    let (app, team, chat, owner) = (app.clone(), team.clone(), chat.to_owned(), owner.to_owned());
    std::thread::spawn(move || {
        let first = app.state::<AgentPanel>().conversation_now(&chat, &owner).map(|c| c.session).unwrap_or_default();
        let _awake = crate::awake::hold();
        team.work(host, owner, first, plan);
    });
}

/// The app for several agents on one message.
struct Desk {
    app: AppHandle,
    host: std::sync::Weak<nuzky_session::host::Host>,
    path: PathBuf,
    chat: String,
    turn: String,
    owner: String,
    model: Option<String>,
    effort: Option<String>,
    /// The stops before the message: one that came at any time since stops the first agent as it goes on.
    stops: u64,
}

#[derive(Serialize, Clone)]
struct DeskEvent<'a> {
    chat: &'a str,
    #[serde(flatten)]
    event: &'a TeamEvent,
}

impl team::Shell for Desk {
    fn start(&self, start: team::Start, emit: Box<dyn FnMut(AgentEvent) + Send>) -> Result<team::Started, String> {
        let listener = nuzky_mcp::ipc::Listener::for_copy(start.host).map_err(err)?;
        let conversation = (start.session, false, Some(start.fork_of));
        let model = (self.model.clone(), self.effort.clone());
        let request = cli_request(AgentId::Claude, &start.project, start.owner, conversation, model, start.prompt)?;
        let turn = Turn::start(request, emit).map_err(|error| start_reason(&error))?;
        Ok(team::Started { turn, with: Some(Box::new(listener)) })
    }

    fn go_on(&self, prompt: Message) -> Result<(), String> {
        let panel = self.app.state::<AgentPanel>();
        let host = self.app.state::<AppState>().session.lock().unwrap().host.clone();
        if !self.host.ptr_eq(&std::sync::Arc::downgrade(&host)) {
            return Err("Another project is open.".into());
        }
        let now = panel.conversation_now(&self.chat, &self.owner).ok_or("The chat is gone.")?;
        let model = (self.model.clone(), self.effort.clone());
        let conversation = (now.session, now.resumable, None);
        let request = cli_request(AgentId::Claude, &self.path, now.owner, conversation, model, prompt)?;
        let (app, chat, awake) = (self.app.clone(), self.chat.clone(), crate::awake::hold());
        let emit = move |event| {
            let _ = &awake;
            if matches!(event, AgentEvent::Done { .. } | AgentEvent::Error { .. }) {
                app.state::<AgentPanel>().set_team(None);
            }
            show(&app, &chat, &event);
        };
        let turn = Turn::start(request, emit).map_err(|error| start_reason(&error))?;
        panel.started(self.turn.clone(), turn, self.stops);
        Ok(())
    }

    fn emit(&self, event: TeamEvent) {
        self.app.emit("agent", DeskEvent { chat: &self.chat, event: &event }).ok();
    }

    fn end(&self, event: AgentEvent) {
        show(&self.app, &self.chat, &event);
    }
}

/// Stops one of the agents that work on copies; the others go on.
#[tauri::command]
pub fn agent_stop_member(panel: State<'_, AgentPanel>, member: usize) {
    panel.stop_member(member);
}

/// Shows a kept version in the preview in place of the project, which stays as it is; None shows the project again.
/// Answers how long the version is.
#[tauri::command]
pub fn agent_show_look(state: State<'_, AppState>, version: Option<u64>, expected_epoch: String) -> CmdResult<i64> {
    let current = crate::lock_session(&state.session, Some(&expected_epoch))?;
    let session = &current.host.session;
    let project = match version {
        Some(version) => session.kept(&nuzky_session::Target::Index(version)).map_err(err)?,
        None => session.state().map_err(err)?.project,
    };
    let duration = project.duration_us();
    // Its music and effects are not in the project, so their sound may not be prepared yet.
    crate::jobs::prepare_media(&state, &project);
    state.engine.send(crate::engine::Msg::Project(std::sync::Arc::new(project)));
    Ok(duration)
}

#[tauri::command]
pub async fn agent_look_still(app: AppHandle, version: u64, expected_epoch: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = crate::lock_session(&state.session, Some(&expected_epoch))?.host.clone();
        team::look_still(&host, version, None).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Puts a version an agent made in place of the project, as one undo step with what the first agent did for the same
/// message when nothing came between. The chat goes on with the agent that made it.
#[tauri::command]
pub async fn agent_use_look(
    app: AppHandle,
    chat: String,
    version: u64,
    session: Option<String>,
    expected_epoch: String,
) -> CmdResult<crate::Snapshot> {
    validate_chat_id(&chat)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let panel = app.state::<AgentPanel>();
        if panel.working() {
            return Err("Wait for the answer, or stop it".into());
        }
        let host = crate::lock_session(&state.session, Some(&expected_epoch))?.host.clone();
        team::use_look(&host, &panel, version).map_err(err)?;
        if let Some(session) = session {
            validate_chat_id(&session)?;
            panel.follow(&chat, &session);
        }
        crate::lock_session(&state.session, Some(&expected_epoch))?.snapshot(Vec::new())
    })
    .await
    .map_err(err)?
}

/// A message the user sends while the agent works on `turn`: "taken" in this turn, or "next" when the panel
/// sends it as the next message once this turn ends. Codex reads one message per turn, so once it has kept
/// this turn's it is "stopped" for it: its run ends first, as when its bridge disconnects, so the jobs it
/// started go on.
#[tauri::command]
pub async fn agent_steer(
    app: AppHandle,
    turn: String,
    text: String,
    context: PromptContext,
) -> CmdResult<&'static str> {
    tauri::async_runtime::spawn_blocking(move || steer(&app, &turn, &text, &context)).await.map_err(err)?
}

fn steer(app: &AppHandle, turn: &str, text: &str, context: &PromptContext) -> CmdResult<&'static str> {
    let host = app.state::<AppState>().session.lock().unwrap().host.clone();
    let project = host.session.state().map_err(err)?.project;
    let prompt = shared::message(&store::cache_dir(), text, context, &project)?;
    app.state::<AgentPanel>().steer(&host, turn, &prompt)
}

/// Stops the agent: Nuzky ends the run first, so the editor unlocks at once whatever the agent does.
/// A message still starting is stopped as soon as it runs. Its jobs stop too, also between turns,
/// which is how a new conversation ends the old one's.
#[tauri::command]
pub fn agent_stop(state: State<'_, AppState>, panel: State<'_, AgentPanel>, turn: String) -> CmdResult<()> {
    panel.stop_turn(|| state.session.lock().unwrap().host.clone(), Some(&turn))
}

/// The conversation's jobs, for the panel to show between turns.
#[tauri::command]
pub fn agent_jobs(panel: State<'_, AgentPanel>) -> Vec<serde_json::Value> {
    panel.jobs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_models_skip_default_and_aliases_of_the_same_model() {
        let model = |value: &str, resolved: Option<&str>, name: &str, description: &str, efforts: &[&str]| {
            serde_json::json!({"value": value, "resolvedModel": resolved, "displayName": name, "description": description,
                "supportsEffort": value != "gateway", "supportedEffortLevels": efforts})
        };
        let models = [
            model("default", Some("claude-opus-5-5"), "Default (recommended)", "", &["low", "high"]),
            model(
                "opus",
                Some("claude-opus-5-5"),
                "Opus 5.5",
                "Custom Opus model (claude-opus-5-5)",
                &["low", "medium", "high", "xhigh", "max", "ultra"],
            ),
            model(
                "sonnet",
                Some("claude-sonnet-5-5"),
                "Sonnet",
                "Sonnet 5.5 · Efficient for routine tasks",
                &["low", "high"],
            ),
            model("haiku", Some("claude-opus-5-5"), "Opus 5.5", "Custom Haiku model (claude-opus-5-5)", &["low"]),
            model("gateway", None, "Gateway", "Their model · fast", &["low"]),
        ];
        let answer = serde_json::json!({"type": "control_response",
            "response": {"subtype": "success", "request_id": "models", "response": {"models": models}}});
        let stdout = format!("{}\n{answer}\n", serde_json::json!({"type": "system", "subtype": "hook_started"}));
        let models = claude_models(stdout.as_bytes()).unwrap();
        let names: Vec<_> = models.iter().map(|m| (m.slug.as_str(), m.display_name.as_str())).collect();
        assert_eq!(names, [("opus", "Opus 5.5"), ("sonnet", "Sonnet 5.5"), ("gateway", "Gateway")]);
        assert_eq!(models[0].efforts, ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(models[1].efforts, ["low", "high"]);
        assert!(models[2].efforts.is_empty());
        assert!(models.iter().all(|m| m.default_effort.is_none()));
        assert!(claude_models(b"{\"type\":\"result\"}\n").is_none());
    }

    #[test]
    fn codex_models_filter_order_and_supported_default() {
        let models = codex_models(br#"{"models": [
            {"slug":"later","display_name":"Later","visibility":"list","priority":2,
             "supported_reasoning_levels":[{"effort":"low"},{"effort":"high"},{"effort":"ultra"}],"default_reasoning_level":"high"},
            {"slug":"hidden","display_name":"Hidden","visibility":"hidden","priority":0},
            {"slug":"first","display_name":"First","visibility":"list","priority":1,
             "supported_reasoning_levels":[{"effort":"medium"},{"effort":"ultra"}],"default_reasoning_level":"ultra"},
            {"slug":"missing","display_name":"Missing","visibility":"list","priority":3}
        ]}"#).unwrap();
        assert_eq!(models.iter().map(|m| m.slug.as_str()).collect::<Vec<_>>(), ["first", "later", "missing"]);
        assert_eq!(models[0].efforts, ["medium"]);
        assert_eq!(models[0].default_effort, None);
        assert_eq!(models[1].efforts, ["low", "high"]);
        assert_eq!(models[1].default_effort.as_deref(), Some("high"));
        assert!(models[2].efforts.is_empty());
        assert_eq!(models[2].default_effort, None);
        assert_eq!(
            serde_json::to_value(&models[1]).unwrap(),
            serde_json::json!({
                "slug": "later", "displayName": "Later", "efforts": ["low", "high"], "defaultEffort": "high"
            })
        );
        assert!(codex_models(b"not JSON").is_err());
        assert!(codex_models(br#"{}"#).is_err());
    }
}

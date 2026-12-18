//! The AI panel on the phone: Claude on the user's Anthropic API key, or ChatGPT on the user's plan, signed in with
//! `crates/chatgpt`, editing the open project with Nuzky's tools in the engine, as the desktop's AI panel runs it
//! (`src-tauri/src/agent_panel.rs`). Its turns stream to the shell as `agent` events; the shell gets the status, never a
//! token or the key once it is kept in the keychain.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use anyhow::{Context, Result};
use nuzky_agent::{ANTHROPIC_API, AgentEvent, ChatGptRequest, ClaudeRequest, Message, Tools, Turn, check_claude_key};
use nuzky_chatgpt::ChatGpt;
use nuzky_engine::edit::new_id;
use nuzky_mcp::{Access, Backend, Client};
use nuzky_oauth::{Entry, Vault};
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::{emit, jobs};

/// Tools that cannot work on the phone: plugins are compiled out and there is no yt-dlp.
const LEFT_OUT: [&str; 4] = ["list_plugins", "save_plugin", "run_plugin", "add_youtube_video"];

/// As the desktop's AI panel says it beside Your style (`src-tauri/src/agent_panel.rs`).
const STYLE: &str = "[Nuzky] The user writes from the Your style page: this is about how you edit all their videos, not the open project. Read their style with get_style. Agree on the exact change with them first, then make it with change_style (their words as setOwn) and say in a sentence what changed; the page shows it at once.";

/// The conversation with the open project, the message ChatGPT works on, and the owner its jobs run under.
struct Panel {
    project: PathBuf,
    host: Weak<Host>,
    owner: String,
    history: Arc<Mutex<Vec<Value>>>,
    model: Option<String>,
    active: Option<(String, Turn)>,
    /// A message the user stopped while it was still starting.
    cancelled: Option<String>,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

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

pub fn sign_out() -> Result<Value> {
    stop_all();
    Ok(serde_json::to_value(chatgpt().sign_out()?)?)
}

/// The user's Anthropic API key in the keychain.
const CLAUDE_KEY: Entry = Entry { name: "Claude", host_id: "api key" };

/// Claude's models the panel offers, each with the efforts it takes; medium suits editing with many tool calls.
const CLAUDE_MODELS: [(&str, &str); 2] =
    [("claude-opus-5-5", "Claude Opus 5.5"), ("claude-sonnet-5-5", "Claude Sonnet 5.5")];

fn claude_key() -> Result<Option<String>> {
    Vault::Keychain.load(CLAUDE_KEY)
}

/// Whether a key is kept, with its last characters so the user can tell which one.
pub fn claude_status() -> Result<Value> {
    let key = claude_key()?;
    let hint = key.as_deref().map(|key| format!("…{}", &key[key.len().saturating_sub(4)..]));
    Ok(json!({ "key": key.is_some(), "hint": hint }))
}

/// Keeps a key once Anthropic accepts it.
pub fn claude_set_key(key: &str) -> Result<Value> {
    let key = key.trim();
    anyhow::ensure!(
        key.starts_with("sk-ant-") && key.is_ascii(),
        "That isn't an Anthropic API key. It starts with sk-ant-."
    );
    check_claude_key(ANTHROPIC_API, key).map_err(anyhow::Error::msg)?;
    let ended = end_claude();
    Vault::Keychain.save(CLAUDE_KEY, &key)?;
    Ok(json!({ "status": claude_status()?, "ended": ended }))
}

pub fn claude_forget() -> Result<Value> {
    let ended = end_claude();
    Vault::Keychain.delete(CLAUDE_KEY)?;
    Ok(json!({ "status": claude_status()?, "ended": ended }))
}

/// Ends the conversation when it is Claude's, as one begun under a key is never sent on under another or none;
/// says whether it did. A ChatGPT conversation goes on.
fn end_claude() -> bool {
    let mut panel = PANEL.lock().unwrap();
    let claude = panel.as_ref().is_some_and(|p| p.model.as_deref().is_some_and(is_claude));
    if claude {
        end_conversation(panel.take());
    }
    claude
}

/// Claude's models when a key is kept, then ChatGPT's when signed in.
pub fn models() -> Result<Value> {
    let mut list: Vec<Value> = Vec::new();
    if claude_key()?.is_some() {
        list.extend(CLAUDE_MODELS.iter().map(|(slug, name)| {
            json!({ "slug": slug, "displayName": name, "efforts": ["low", "medium", "high", "xhigh"], "defaultEffort": "medium" })
        }));
    }
    match chatgpt().models() {
        Ok(models) => list.extend(serde_json::to_value(models)?.as_array().cloned().unwrap_or_default()),
        Err(error) if list.is_empty() => return Err(error),
        Err(_) => {}
    }
    Ok(Value::from(list))
}

fn is_claude(model: &str) -> bool {
    model.starts_with("claude-")
}

/// Nuzky's tools for ChatGPT: a client of the project's session like a client of the MCP bridge.
struct InApp(Backend);

impl Tools for InApp {
    fn call(&self, name: &str, arguments: Value) -> Value {
        serde_json::to_value(self.0.answer(name, arguments)).unwrap_or_default()
    }

    fn end(&self) -> Result<()> {
        self.0.disconnect()
    }
}

pub struct Send {
    pub turn: String,
    pub text: String,
    pub model: String,
    pub effort: Option<String>,
    pub playhead_us: Option<i64>,
    pub selection: Vec<String>,
    /// Sent from Your style: the message is about how the AI edits every video, not the open project.
    pub style: bool,
}

/// Sends a message about the open project under the id the shell gave it; the answer arrives as `agent` events
/// with that id.
pub fn send(host: &Arc<Host>, path: &Path, send: Send) -> Result<Value> {
    if let Some(run) = host.session.state()?.open_run {
        anyhow::bail!("AGENT_BUSY: Another agent is editing ({}). Wait for it, or stop it.", run.label);
    }
    let mut panel = PANEL.lock().unwrap();
    if panel.as_ref().is_some_and(|p| p.active.as_ref().is_some_and(|(_, turn)| turn.running())) {
        anyhow::bail!("AGENT_BUSY: The AI is still answering. Wait for it, or stop it.");
    }
    if panel.as_ref().is_none_or(|p| p.project != path || !p.host.ptr_eq(&Arc::downgrade(host))) {
        end_conversation(panel.take());
        let owner = new_id();
        host.jobs.begin_conversation(&owner);
        *panel = Some(Panel {
            project: path.to_owned(),
            host: Arc::downgrade(host),
            owner,
            history: Arc::default(),
            model: None,
            active: None,
            cancelled: None,
        });
    }
    let panel = panel.as_mut().context("No conversation")?;
    if panel.cancelled.as_deref() == Some(send.turn.as_str()) {
        emit("agent", &json!({ "turn": send.turn, "type": "done", "stopped": true }), &[]);
        return Ok(Value::Null);
    }
    if panel.model.as_deref() != Some(send.model.as_str()) {
        let mut history = panel.history.lock().unwrap();
        if panel.model.as_deref().is_some_and(|model| is_claude(model) != is_claude(&send.model)) {
            // Claude and ChatGPT keep a conversation in different shapes.
            history.clear();
        } else {
            // ChatGPT's reasoning goes back only to the model that wrote it; the Messages API drops what a model
            // cannot read by itself.
            history.retain(|item| item["type"] != "reasoning");
        }
        drop(history);
        panel.model = Some(send.model.clone());
    }
    let mut tools = nuzky_mcp::tool_list()?;
    if let Some(list) = tools.as_array_mut() {
        list.retain(|tool| !LEFT_OUT.contains(&tool["name"].as_str().unwrap_or_default()));
    }
    let client = Client { id: panel.owner.clone(), access: Access::Write };
    let turn = send.turn.clone();
    let emit = move |event: AgentEvent| {
        if matches!(event, AgentEvent::Session { .. }) {
            return;
        }
        let mut value = serde_json::to_value(&event).unwrap_or_default();
        value["turn"] = json!(turn);
        emit("agent", &value, &[]);
    };
    let prompt =
        Message { text: prompt(&send.text, send.playhead_us, &send.selection, send.style), images: Vec::new() };
    let run: Arc<dyn Tools> = Arc::new(InApp(Backend::shared(host.clone(), path, client)?.answering_jobs()));
    if is_claude(&send.model) {
        let key = claude_key()?.context("NOT_SIGNED_IN: Add your Anthropic API key in Settings, AI for editing.")?;
        let request = ClaudeRequest {
            api: ANTHROPIC_API.to_owned(),
            key,
            model: send.model,
            effort: send.effort,
            guide: nuzky_mcp::instructions(),
            tools,
            prompt,
            history: panel.history.clone(),
            run,
        };
        panel.active = Some((send.turn, Turn::claude_api(request, emit)?));
        return Ok(Value::Null);
    }
    let request = ChatGptRequest {
        api: chatgpt().api().to_owned(),
        model: send.model,
        effort: send.effort,
        guide: nuzky_mcp::instructions(),
        tools,
        prompt,
        history: panel.history.clone(),
        token: Arc::new(|renew| chatgpt().access_token(renew)),
        run,
    };
    panel.active = Some((send.turn, Turn::chatgpt(request, emit)?));
    Ok(Value::Null)
}

/// The message as the AI gets it: the user's words, then where the playhead was and what was selected.
fn prompt(text: &str, playhead_us: Option<i64>, selection: &[String], style: bool) -> String {
    let mut lines = Vec::new();
    if style {
        lines.push(STYLE.to_owned());
    }
    if !selection.is_empty() {
        lines.push(format!("[Nuzky] Selected clips: {}.", selection.join(", ")));
    }
    if let Some(at) = playhead_us {
        let s = at.max(0) as f64 / 1e6;
        lines.push(format!("[Nuzky] Playhead: {:02}:{:05.2} ({at} µs).", (s / 60.0).floor() as i64, s % 60.0));
    }
    if lines.is_empty() { text.to_owned() } else { format!("{text}\n\n{}", lines.join("\n")) }
}

/// Stops ChatGPT, also a message still starting, which then stops as soon as it runs: Nuzky ends the open run first,
/// so the editor unlocks at once whatever ChatGPT does, and the jobs it started stop.
pub fn stop(host: &Host, turn: Option<&str>) -> Result<Value> {
    let mut panel = PANEL.lock().unwrap();
    let ended = host.stop_run();
    if let Some(panel) = panel.as_mut() {
        host.jobs.end_conversation(&panel.owner);
        panel.owner = new_id();
        host.jobs.begin_conversation(&panel.owner);
        match &panel.active {
            Some((id, started)) if started.running() => {
                started.stop();
                panel.cancelled = turn.filter(|turn| turn != id).map(str::to_owned);
            }
            _ => panel.cancelled = turn.map(str::to_owned),
        }
    }
    match ended {
        Err(error) if !error.to_string().starts_with("INVALID_RUN") => Err(error),
        _ => Ok(Value::Null),
    }
}

/// Ends the conversation, e.g. when its project closes: its message and its jobs stop.
pub fn stop_all() {
    end_conversation(PANEL.lock().unwrap().take());
}

fn end_conversation(panel: Option<Panel>) {
    let Some(panel) = panel else { return };
    if let Some((_, turn)) = panel.active.as_ref().filter(|(_, turn)| turn.running()) {
        turn.stop();
    }
    if let Some(host) = panel.host.upgrade() {
        host.jobs.end_conversation(&panel.owner);
    }
}

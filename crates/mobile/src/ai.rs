//! The AI panel on the phone: Claude on the user's Anthropic API key, or ChatGPT on the user's plan, signed in with
//! `crates/chatgpt`, editing the open project with Nuzky's tools in the engine through the desktop's AI panel
//! (`nuzky_core::agent_panel`). Its turns stream to the shell as `agent` events; the shell gets the status, never a
//! token or the key once it is kept in the keychain.

use std::path::Path;
use std::sync::{Arc, LazyLock};

use anyhow::{Context, Result};
use nuzky_agent::{ANTHROPIC_API, AgentEvent, AgentId, ChatGptRequest, ClaudeRequest, Turn, check_claude_key};
use nuzky_chatgpt::ChatGpt;
use nuzky_core::agent_panel::{AgentPanel, PromptContext, in_app_tools, message, project_to_edit};
use nuzky_core::telemetry::AiTurn;
use nuzky_oauth::{Entry, Vault};
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::{emit, jobs};

/// Tools that cannot work on the phone: plugins are compiled out and there is no yt-dlp.
const LEFT_OUT: [&str; 4] = ["list_plugins", "save_plugin", "run_plugin", "add_youtube_video"];

static PANEL: LazyLock<AgentPanel> = LazyLock::new(AgentPanel::default);

/// The phone's one conversation, about the open project; closing the project ends it.
const CHAT: &str = "phone";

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
    PANEL.end(|agent| agent == AgentId::Claude)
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
pub fn send(host: &Arc<Host>, path: &Path, cache: &Path, send: Send) -> Result<Value> {
    let stops = PANEL.begin().map_err(anyhow::Error::msg)?;
    let project = project_to_edit(host, "").map_err(anyhow::Error::msg)?;
    // Claude and ChatGPT keep a conversation in different shapes, so another of the two starts it afresh.
    let agent = if is_claude(&send.model) { AgentId::Claude } else { AgentId::ChatGpt };
    let conversation = PANEL.conversation(host, path, CHAT, agent, Some(&send.model), true);
    if PANEL.cancelled(&send.turn) {
        emit("agent", &json!({ "turn": send.turn, "type": "done", "stopped": true }), &[]);
        return Ok(Value::Null);
    }
    let mut tools = nuzky_mcp::tool_list()?;
    if let Some(list) = tools.as_array_mut() {
        list.retain(|tool| !LEFT_OUT.contains(&tool["name"].as_str().unwrap_or_default()));
    }
    let context = PromptContext {
        selection: Some(send.selection),
        playhead_us: send.playhead_us,
        style: send.style,
        ..PromptContext::default()
    };
    let prompt = message(cache, &send.text, &context, &project).map_err(anyhow::Error::msg)?;
    let run = in_app_tools(host.clone(), path, conversation.owner)?;
    let turn = send.turn.clone();
    let events = turn.clone();
    let chat = host.session.stamp().session_epoch;
    // Claude on the user's key, which is not Claude Code as on the computer.
    let name = if agent == AgentId::Claude { "Claude" } else { agent.name() };
    let mut telemetry = AiTurn::new(name, Some(&send.model), &chat, &send.text);
    let not_started = telemetry.clone();
    let emit = move |event: AgentEvent| {
        if let Some(turn) = &mut telemetry {
            turn.see(&event);
        }
        if PANEL.on_event(CHAT, &event) {
            let mut value = serde_json::to_value(&event).unwrap_or_default();
            value["turn"] = json!(events);
            emit("agent", &value, &[]);
        }
        match event {
            AgentEvent::Done { stopped } => jobs::ai_ended(&events, stopped),
            AgentEvent::Error { .. } => jobs::ai_ended(&events, false),
            _ => {}
        }
    };
    jobs::ai_started(&turn);
    let started = if agent == AgentId::Claude {
        let key = claude_key()
            .and_then(|key| key.context("NOT_SIGNED_IN: Add your Anthropic API key in Settings, AI for editing."));
        key.and_then(|key| {
            Turn::claude_api(
                ClaudeRequest {
                    api: ANTHROPIC_API.to_owned(),
                    key,
                    model: send.model,
                    effort: send.effort,
                    guide: nuzky_mcp::instructions(),
                    tools,
                    prompt,
                    history: conversation.history,
                    run,
                },
                emit,
            )
        })
    } else {
        Turn::chatgpt(
            ChatGptRequest {
                api: chatgpt().api().to_owned(),
                model: send.model,
                effort: send.effort,
                guide: nuzky_mcp::instructions(),
                tools,
                prompt,
                history: conversation.history,
                token: Arc::new(|renew| chatgpt().access_token(renew)),
                run,
            },
            emit,
        )
    };
    let started = started.inspect_err(|error| {
        jobs::ai_ended(&turn, false);
        if let Some(turn) = &not_started {
            turn.not_started(&format!("{error:#}"));
        }
    })?;
    PANEL.started(send.turn, started, stops);
    Ok(Value::Null)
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

/// Whether the AI works on a message.
pub fn working() -> bool {
    PANEL.working()
}

/// `stop` for the open project, as the system asks while Nuzky is in the background.
pub fn stop_open(turn: &str) -> Result<Value> {
    crate::with_open(|open, _| open.host.clone()).map_or(Ok(Value::Null), |host| stop(&host, Some(turn)))
}

/// Ends the conversation, e.g. when its project closes: its message and its jobs stop.
pub fn stop_all() {
    PANEL.end(|_| true);
}

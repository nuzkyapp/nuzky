//! Claude with the user's own Anthropic API key, without an installed agent: the turn talks to Anthropic's Messages
//! API itself (https://platform.claude.com/docs/en/api/messages) and runs Nuzky's tools in the app, as the ChatGPT turn
//! does. Anthropic has no official Rust SDK, so this is plain HTTP with server-sent events.

use crate::chatgpt::{IDLE, MAX_ERROR_BYTES, MAX_ROUNDS, POLL, STOPPED, Tools, call_tool, pause, tool_error};
use crate::event::{AgentEvent, ErrorCode, ToolStatus};
use crate::offer::offered;
use crate::turn::{Inbox, Message, SYSTEM, Turn};
use anyhow::Result;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const API: &str = "https://api.anthropic.com/v1";
const VERSION: &str = "2023-06-01";
/// Server-side fallback on a safety refusal, routed by the refusal's category, and tools added in the middle of a
/// conversation by a system message (Claude Opus 5.5 and Sonnet 5.5, the models the panel offers).
const BETAS: &str = "server-side-fallback-2026-07-01,mid-conversation-tool-changes-2026-07-01";
const MAX_TOKENS: u32 = 32_000;
/// Anthropic asks to retry an overloaded (529) or briefly failing (500) request after a pause.
const BACKOFF: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];
const HERE: &str = "Nuzky's tools are your functions. MCP resources and prompts are not available here: the guide's rules and the creator's style are below, get_guide gives the guide's topics, the parameters of apply_edits list every edit's fields and get_guide(edits) what they mean. You start with the tools every request needs; any other tool is yours from the step after a topic, a message or an answer names it, so read the guide's topic before you work on it, as the guide says.";
const KEY_REFUSED: &str = "Anthropic didn't accept the API key. Check it in Settings, AI for editing.";
const TOO_LONG: &str =
    "This chat is longer than Claude can read. Start a new chat with your message; your edits stay in the project.";

pub struct ClaudeRequest {
    /// `https://api.anthropic.com/v1`, or a test server.
    pub api: String,
    pub key: String,
    pub model: String,
    pub effort: Option<String>,
    pub guide: String,
    /// Nuzky's tools as MCP's `tools/list` lists them.
    pub tools: Value,
    pub prompt: Message,
    /// The conversation as the Messages API takes it. The turn adds what it keeps once it ends.
    pub history: Arc<Mutex<Vec<Value>>>,
    pub run: Arc<dyn Tools>,
}

impl Turn {
    /// Starts a Claude turn; `emit` gets its events from the turn's thread, ending with `Done` or `Error`.
    pub fn claude_api(req: ClaudeRequest, mut emit: impl FnMut(AgentEvent) + Send + 'static) -> Result<Turn> {
        let (stopping, finished) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let inbox = Arc::new(Mutex::new(Some(Vec::new())));
        let (stop, done, waiting) = (stopping.clone(), finished.clone(), inbox.clone());
        std::thread::spawn(move || {
            let end = run(&req, &stop, &waiting, &mut emit);
            waiting.lock().unwrap().take();
            done.store(true, Ordering::Release);
            emit(end);
        });
        Ok(Turn { pid: None, agent: crate::AgentId::Claude, stopping, finished, inbox: Inbox::ChatGpt(inbox) })
    }
}

/// Checks a key with the free model list; Err says why it does not work.
pub fn check_key(api: &str, key: &str) -> Result<(), String> {
    let response = http()
        .get(format!("{api}/models?limit=1"))
        .header("x-api-key", key)
        .header("anthropic-version", VERSION)
        .call()
        .map_err(|error| format!("Couldn't reach Anthropic. Check the internet connection.\n{error}"))?;
    match response.status().as_u16() {
        200 => Ok(()),
        401 | 403 => Err("Anthropic didn't accept this key. Copy it again from the Claude Console.".to_owned()),
        status => Err(format!("Anthropic couldn't check the key just now (HTTP {status}). Try again in a minute.")),
    }
}

type Waiting = Arc<Mutex<Option<Vec<Message>>>>;

fn run(req: &ClaudeRequest, stop: &Arc<AtomicBool>, inbox: &Waiting, emit: &mut dyn FnMut(AgentEvent)) -> AgentEvent {
    let before = req.history.lock().unwrap().clone();
    let mut messages = before.clone();
    let (mut end, answered) = match user(&req.prompt) {
        Ok(first) => {
            messages.push(first);
            converse(req, &mut messages, stop, inbox, emit)
        }
        Err(error) => (failure(ErrorCode::AgentFailed, &format!("{error:#}")), false),
    };
    if let Err(error) = req.run.end()
        && !matches!(end, AgentEvent::Error { .. })
    {
        end = failure(
            ErrorCode::AgentFailed,
            &format!("Nuzky couldn't finish Claude's edits. Press Stop to edit yourself.\n{error:#}"),
        );
    }
    let kept = if answered {
        answer_missing(&mut messages);
        messages
    } else if matches!(end, AgentEvent::Done { .. }) {
        messages
    } else {
        before
    };
    *req.history.lock().unwrap() = kept;
    end
}

fn user(message: &Message) -> Result<Value> {
    let mut content = Vec::new();
    for data in message.base64_images()? {
        content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}}));
    }
    content.push(json!({"type": "text", "text": message.text}));
    Ok(json!({"role": "user", "content": content}))
}

fn converse(
    req: &ClaudeRequest,
    messages: &mut Vec<Value>,
    stop: &Arc<AtomicBool>,
    inbox: &Waiting,
    emit: &mut dyn FnMut(AgentEvent),
) -> (AgentEvent, bool) {
    let http = http();
    let system = format!("{SYSTEM}\n\n{HERE}\n\n{}", req.guide);
    let mut tools = deferred(&req.tools);
    // The basic search, not the one that filters pages with code execution: that one adds about 5,900 tokens to every
    // request, this one 2,700, and a deferred search cannot be added later.
    tools.push(json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 5}));
    let mut answered = false;
    for _ in 0..MAX_ROUNDS {
        let addition = addition(&req.tools, messages);
        let mut sent = messages.clone();
        sent.extend(addition.clone());
        let mut body = json!({
            "model": req.model,
            "max_tokens": MAX_TOKENS,
            "system": system,
            "tools": tools,
            "messages": sent,
            "stream": true,
            "cache_control": {"type": "ephemeral"},
            "fallbacks": "default",
        });
        if let Some(effort) = &req.effort {
            body["output_config"] = json!({"effort": effort});
        }
        let (content, reason) = match respond(&http, req, &body.to_string(), stop, emit) {
            Ok(answer) => answer,
            Err(end) => return (end, answered),
        };
        answered = true;
        let calls: Vec<Value> = content.iter().filter(|block| block["type"] == "tool_use").cloned().collect();
        match reason.as_str() {
            "refusal" => {
                return (
                    failure(ErrorCode::AgentFailed, "Claude declined this request. Try putting it another way."),
                    true,
                );
            }
            "max_tokens" => {
                return (
                    failure(ErrorCode::AgentFailed, "Claude's answer grew too long and was cut off. Send \"go on\"."),
                    true,
                );
            }
            _ => {}
        }
        messages.extend(addition);
        messages.push(json!({"role": "assistant", "content": echoed(content)}));
        if reason == "pause_turn" {
            continue;
        }
        if calls.is_empty() {
            let mut waiting = inbox.lock().unwrap();
            if waiting.as_ref().is_none_or(Vec::is_empty) {
                *waiting = None;
                return (AgentEvent::Done { stopped: false }, true);
            }
        }
        let mut results = Vec::new();
        for call in &calls {
            let Some(result) = run_call(req, call, stop, emit) else {
                return (AgentEvent::Done { stopped: true }, true);
            };
            results.push(result);
        }
        let waiting = inbox.lock().unwrap().as_mut().map(std::mem::take).unwrap_or_default();
        for message in &waiting {
            match user(message) {
                Ok(message) => results.extend(message["content"].as_array().cloned().unwrap_or_default()),
                Err(error) => return (failure(ErrorCode::AgentFailed, &format!("{error:#}")), answered),
            }
        }
        messages.push(json!({"role": "user", "content": results}));
    }
    let message = format!(
        "Claude stopped after {MAX_ROUNDS} rounds of tools in one message, so a model going in circles can't use up your credit. Send \"go on\" to let it continue."
    );
    (failure(ErrorCode::AgentFailed, &message), answered)
}

/// An answer as the next request sends it back. After a server-side fallback mid-answer, the blocks before the last
/// `fallback` block that only the declining model could read stay out; the `fallback` block itself stays in place.
fn echoed(content: Vec<Value>) -> Vec<Value> {
    let Some(boundary) = content.iter().rposition(|block| block["type"] == "fallback") else { return content };
    let results: HashSet<String> =
        content.iter().filter_map(|block| block["tool_use_id"].as_str().map(str::to_owned)).collect();
    content
        .into_iter()
        .enumerate()
        .filter(|(i, block)| {
            *i >= boundary
                || match block["type"].as_str().unwrap_or_default() {
                    "text" | "fallback" => true,
                    "server_tool_use" => block["id"].as_str().is_some_and(|id| results.contains(id)),
                    kind => kind.ends_with("_tool_result"),
                }
        })
        .map(|(_, block)| block)
        .collect()
}

/// Takes Claude's reasoning out of a conversation. Anthropic signs each block for the system prompt and the messages it
/// followed and can refuse a conversation where any of them changed since, as when a picture is left out of the saved
/// copy or the guide carries another style; the words and the tool calls stay.
pub fn forget_thinking(history: &mut [Value]) {
    for message in history.iter_mut().filter(|message| message["role"] == "assistant") {
        let Some(blocks) = message["content"].as_array_mut() else { continue };
        blocks.retain(|block| !matches!(block["type"].as_str(), Some("thinking" | "redacted_thinking")));
        // A message needs some content, and one gone from between two others would leave them out of order.
        if blocks.is_empty() {
            blocks.push(json!({"type": "text", "text": "(no words)"}));
        }
    }
}

/// What one request's thread reports.
enum Wire {
    Open,
    Refused { status: u16, body: String, retry_after: Option<u64> },
    Event(Value),
    End,
    Broken(String),
}

/// One answer of Claude's, streamed: its words go to the panel as they come, its content blocks and why it stopped
/// come back once the message is complete.
fn respond(
    http: &ureq::Agent,
    req: &ClaudeRequest,
    body: &str,
    stop: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(AgentEvent),
) -> Result<(Vec<Value>, String), AgentEvent> {
    let mut pauses = BACKOFF.iter().copied();
    let events = loop {
        let wire = post(http.clone(), format!("{}/messages", req.api), req.key.clone(), body.to_owned(), stop.clone());
        match next(&wire, stop)? {
            Wire::Open => break wire,
            Wire::Refused { status: status @ (429 | 500 | 529), body, retry_after } => match pauses.next() {
                Some(time) => pause(retry_after.map_or(time, |s| Duration::from_secs(s.min(30))), stop)?,
                None => return Err(refused(status, &body)),
            },
            Wire::Refused { status, body, .. } => return Err(refused(status, &body)),
            Wire::Broken(error) => {
                return Err(failure(
                    ErrorCode::AgentFailed,
                    &format!("Couldn't reach Claude. Check the internet connection.\n{error}"),
                ));
            }
            _ => return Err(interrupted("Claude answered without a stream")),
        }
    };
    let mut blocks: Vec<Value> = Vec::new();
    let mut inputs: Vec<String> = Vec::new();
    let mut reason = String::new();
    // The searches the panel shows; the code the web search runs to filter its results on Anthropic's side is not one.
    let mut searches: Vec<String> = Vec::new();
    loop {
        let event = match next(&events, stop)? {
            Wire::Event(event) => event,
            Wire::Broken(error) => return Err(interrupted(&error)),
            _ => return Err(interrupted("The stream ended before message_stop")),
        };
        let index = event["index"].as_u64().unwrap_or_default() as usize;
        match event["type"].as_str().unwrap_or_default() {
            "content_block_start" => {
                let block = event["content_block"].clone();
                if block["type"] == "server_tool_use" {
                    log::info!("Claude used its server tool {}", block["name"]);
                }
                if block["type"] == "server_tool_use" && shown(&block) {
                    emit(search(&block, ToolStatus::Running));
                    searches.push(block["id"].as_str().unwrap_or_default().to_owned());
                } else if let Some(id) = block["tool_use_id"].as_str().filter(|id| searches.iter().any(|s| s == id)) {
                    let failed = block["content"]["type"].as_str().is_some_and(|kind| kind.ends_with("_error"));
                    emit(AgentEvent::Tool {
                        id: id.to_owned(),
                        name: "web_search".into(),
                        status: if failed { ToolStatus::Failed } else { ToolStatus::Done },
                        input: None,
                    });
                }
                blocks.resize(index + 1, Value::Null);
                inputs.resize(index + 1, String::new());
                blocks[index] = block;
            }
            "content_block_delta" => {
                let (Some(block), delta) = (blocks.get_mut(index), &event["delta"]) else { continue };
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        let text = delta["text"].as_str().unwrap_or_default();
                        if !text.is_empty() {
                            emit(AgentEvent::Text { text: text.to_owned() });
                        }
                        append(block, "text", text);
                    }
                    "thinking_delta" => append(block, "thinking", delta["thinking"].as_str().unwrap_or_default()),
                    "signature_delta" => block["signature"] = delta["signature"].clone(),
                    "input_json_delta" => inputs[index].push_str(delta["partial_json"].as_str().unwrap_or_default()),
                    "citations_delta" => {
                        if let Some(list) =
                            block.as_object_mut().and_then(|b| b.entry("citations").or_insert(json!([])).as_array_mut())
                        {
                            list.push(delta["citation"].clone());
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let Some(block) = blocks.get_mut(index) else { continue };
                if matches!(block["type"].as_str(), Some("tool_use" | "server_tool_use")) && !inputs[index].is_empty() {
                    block["input"] = serde_json::from_str(&inputs[index]).unwrap_or(Value::Null);
                }
                if block["type"] == "server_tool_use" && shown(block) {
                    emit(search(block, ToolStatus::Running));
                }
            }
            "message_start" => {
                log::info!("Claude {} usage at start: {}", event["message"]["model"], event["message"]["usage"])
            }
            "message_delta" => {
                log::info!("Claude usage at end: {}", event["usage"]);
                if let Some(stop_reason) = event["delta"]["stop_reason"].as_str() {
                    reason = stop_reason.to_owned();
                }
            }
            "message_stop" => return Ok((blocks.into_iter().filter(|block| !block.is_null()).collect(), reason)),
            "error" => return Err(problem(None, &event["error"])),
            _ => {}
        }
    }
}

fn append(block: &mut Value, field: &str, text: &str) {
    let now = block[field].as_str().unwrap_or_default();
    block[field] = Value::from(format!("{now}{text}"));
}

fn shown(block: &Value) -> bool {
    matches!(block["name"].as_str(), Some("web_search" | "web_fetch"))
}

fn search(block: &Value, status: ToolStatus) -> AgentEvent {
    let input = block["input"]["query"].as_str().map(|query| json!({"query": query}));
    AgentEvent::Tool {
        id: block["id"].as_str().unwrap_or_default().to_owned(),
        name: "web_search".into(),
        status,
        input,
    }
}

/// Sends one request on its own thread, so the turn can stop without waiting for the network.
fn post(http: ureq::Agent, url: String, key: String, body: String, stop: Arc<AtomicBool>) -> Receiver<Wire> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let response = http
            .post(&url)
            .header("x-api-key", key)
            .header("anthropic-version", VERSION)
            .header("anthropic-beta", BETAS)
            .header("content-type", "application/json")
            .send(body);
        let mut response = match response {
            Ok(response) => response,
            Err(error) => return drop(tx.send(Wire::Broken(error.to_string()))),
        };
        let status = response.status().as_u16();
        if status != 200 {
            let retry_after =
                response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
            let body = response.body_mut().with_config().limit(MAX_ERROR_BYTES).read_to_string().unwrap_or_default();
            return drop(tx.send(Wire::Refused { status, body, retry_after }));
        }
        if tx.send(Wire::Open).is_err() {
            return;
        }
        let mut data = String::new();
        for line in BufReader::new(response.into_body().into_reader()).lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => return drop(tx.send(Wire::Broken(error.to_string()))),
            };
            if let Some(part) = line.strip_prefix("data:") {
                data.push_str(part.strip_prefix(' ').unwrap_or(part));
            } else if line.is_empty() && !data.is_empty() {
                let wire = match serde_json::from_str(&std::mem::take(&mut data)) {
                    Ok(event) => Wire::Event(event),
                    Err(error) => Wire::Broken(format!("Reading Claude's answer: {error}")),
                };
                if tx.send(wire).is_err() {
                    return;
                }
            }
        }
        let _ = tx.send(Wire::End);
    });
    rx
}

fn next(wire: &Receiver<Wire>, stop: &AtomicBool) -> Result<Wire, AgentEvent> {
    let since = Instant::now();
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(AgentEvent::Done { stopped: true });
        }
        match wire.recv_timeout(POLL) {
            Ok(wire) => return Ok(wire),
            Err(RecvTimeoutError::Timeout) if since.elapsed() < IDLE => {}
            Err(RecvTimeoutError::Timeout) => return Err(interrupted("Claude sent nothing for 5 minutes")),
            Err(RecvTimeoutError::Disconnected) => return Ok(Wire::End),
        }
    }
}

/// Runs one tool Claude called and gives back its `tool_result` block; None when the turn was stopped meanwhile.
fn run_call(req: &ClaudeRequest, call: &Value, stop: &AtomicBool, emit: &mut dyn FnMut(AgentEvent)) -> Option<Value> {
    let id = call["id"].as_str().unwrap_or_default().to_owned();
    let name = call["name"].as_str().unwrap_or_default().to_owned();
    let input = call["input"].clone();
    emit(AgentEvent::Tool {
        id: id.clone(),
        name: name.clone(),
        status: ToolStatus::Running,
        input: Some(input.clone()),
    });
    let result = if input.is_object() {
        call_tool(&req.run, &name, input, stop)?
    } else {
        tool_error("INVALID_ARGUMENTS: the arguments are not a JSON object")
    };
    let failed = result["isError"] == true;
    emit(AgentEvent::Tool {
        id: id.clone(),
        name,
        status: if failed { ToolStatus::Failed } else { ToolStatus::Done },
        input: None,
    });
    Some(json!({"type": "tool_result", "tool_use_id": id, "content": content(&result), "is_error": failed}))
}

/// An MCP tool result as a `tool_result`'s content: its text and its images.
fn content(result: &Value) -> Vec<Value> {
    let mut parts: Vec<Value> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| match part["type"].as_str()? {
            "text" => Some(json!({"type": "text", "text": part["text"]})),
            "image" => Some(json!({
                "type": "image",
                "source": {"type": "base64", "media_type": part["mimeType"], "data": part["data"]},
            })),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        parts.push(json!({"type": "text", "text": result["structuredContent"].to_string()}));
    }
    parts
}

/// Every tool goes in every request, the same from the first, so the prompt cache and preserved thinking's check of
/// the history hold; the ones not offered from the start wait with `defer_loading` until `addition` adds them.
fn deferred(tools: &Value) -> Vec<Value> {
    let tools = tools.as_array().cloned().unwrap_or_default();
    let mut functions = functions(&tools);
    for (function, tool) in functions.iter_mut().zip(&tools) {
        if tool["_meta"]["nuzky/always"] != true {
            function["defer_loading"] = json!(true);
        }
    }
    functions
}

/// A system message whose `tool_addition` blocks add the tools the conversation has named since the last one, or
/// None. It follows only a user message, never an answer paused in a web search, and goes into the history only with
/// the answer to its request, as a system message must come last or before an answer.
fn addition(tools: &Value, messages: &[Value]) -> Option<Value> {
    if messages.last().is_none_or(|last| last["role"] != "user") {
        return None;
    }
    let added: HashSet<&str> = messages
        .iter()
        .filter(|message| message["role"] == "system")
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .filter(|block| block["type"] == "tool_addition")
        .filter_map(|block| block["tool"]["name"].as_str())
        .collect();
    let blocks: Vec<Value> = offered(tools, messages)
        .iter()
        .filter(|tool| tool["_meta"]["nuzky/always"] != true)
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| !added.contains(name))
        .map(|name| json!({"type": "tool_addition", "tool": {"type": "tool_reference", "name": name}}))
        .collect();
    (!blocks.is_empty()).then(|| json!({"role": "system", "content": blocks}))
}

/// Nuzky's MCP tools as Claude's tools.
fn functions(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            let mut schema = tool["inputSchema"].clone();
            if let Some(schema) = schema.as_object_mut() {
                schema.remove("$schema");
            }
            if !schema.is_object() {
                schema = Value::Object(Map::new());
            }
            schema["type"] = json!("object");
            json!({"name": tool["name"], "description": tool["description"], "input_schema": schema})
        })
        .collect()
}

/// Every tool_use needs a tool_result in the next message; the calls a stop or a failure left get one.
fn answer_missing(messages: &mut Vec<Value>) {
    let Some(last) = messages.last() else { return };
    if last["role"] != "assistant" {
        return;
    }
    let calls: Vec<Value> = last["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "tool_use")
        .map(|block| json!({"type": "tool_result", "tool_use_id": block["id"], "content": STOPPED, "is_error": true}))
        .collect();
    if !calls.is_empty() {
        messages.push(json!({"role": "user", "content": calls}));
    }
}

fn failure(code: ErrorCode, message: &str) -> AgentEvent {
    AgentEvent::Error { code, message: message.to_owned() }
}

fn interrupted(detail: &str) -> AgentEvent {
    failure(
        ErrorCode::AgentFailed,
        &format!("The connection to Claude broke off before the answer was complete.\n{detail}"),
    )
}

fn refused(status: u16, body: &str) -> AgentEvent {
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    problem(Some(status), &body["error"])
}

/// What an error means for the user, by Anthropic's documented error types
/// (https://platform.claude.com/docs/en/api/errors).
fn problem(status: Option<u16>, error: &Value) -> AgentEvent {
    let kind = error["type"].as_str().unwrap_or_default();
    let message = error["message"].as_str().unwrap_or_default();
    log::warn!("Claude refused a request: status {status:?}, type {kind}");
    match (kind, status) {
        ("authentication_error" | "permission_error", _) | (_, Some(401 | 403)) => {
            failure(ErrorCode::NotSignedIn, KEY_REFUSED)
        }
        ("rate_limit_error", _) | (_, Some(429)) => {
            failure(ErrorCode::UsageLimit, "Your Anthropic account reached its rate limit. Try again in a minute.")
        }
        ("overloaded_error", _) | ("api_error", _) | (_, Some(500..)) => {
            failure(ErrorCode::AgentFailed, "Claude isn't available just now. Try again in a few minutes.")
        }
        _ if message.contains("prompt is too long") => failure(ErrorCode::SessionGone, TOO_LONG),
        _ if message.contains("credit balance") => failure(
            ErrorCode::UsageLimit,
            "Your Anthropic credit has run out. Add credit in the Claude Console, then try again.",
        ),
        _ if message.is_empty() => failure(ErrorCode::AgentFailed, "Claude refused the request without saying why."),
        _ => failure(ErrorCode::AgentFailed, &format!("{message}\nHTTP {}", status.unwrap_or_default())),
    }
}

fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fallback_mid_answer_leaves_out_what_only_the_declining_model_reads() {
        let content = vec![
            json!({"type": "thinking", "thinking": "", "signature": "a"}),
            json!({"type": "text", "text": "Cutting"}),
            json!({"type": "tool_use", "id": "t1", "name": "get_state", "input": {}}),
            json!({"type": "fallback", "from": {"model": "x"}, "to": {"model": "y"}}),
            json!({"type": "thinking", "thinking": "", "signature": "b"}),
            json!({"type": "tool_use", "id": "t2", "name": "get_state", "input": {}}),
        ];
        let kept: Vec<String> = echoed(content).iter().map(|b| b["type"].as_str().unwrap().to_owned()).collect();
        assert_eq!(kept, ["text", "fallback", "thinking", "tool_use"]);
    }

    #[test]
    fn a_tool_the_conversation_names_is_added_once_without_changing_the_tools() {
        let catalog = json!([
            {"name": "get_guide", "_meta": {"nuzky/always": true}, "inputSchema": {"type": "object"}},
            {"name": "reframe", "inputSchema": {"type": "object"}},
            {"name": "export_video", "inputSchema": {"type": "object"}},
        ]);
        let tools = deferred(&catalog);
        assert_eq!(tools[0].get("defer_loading"), None);
        assert_eq!((&tools[1]["defer_loading"], &tools[2]["defer_loading"]), (&json!(true), &json!(true)));
        let mut messages = vec![json!({"role": "user", "content": [{"type": "text", "text": "Cut it"}]})];
        assert_eq!(addition(&catalog, &messages), None);
        messages.push(json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "get_guide", "input": {}}]}));
        messages.push(json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "Use `reframe`."}]}));
        let added = addition(&catalog, &messages).unwrap();
        assert_eq!(
            added,
            json!({"role": "system", "content": [{"type": "tool_addition", "tool": {"type": "tool_reference", "name": "reframe"}}]})
        );
        messages.push(added);
        messages.push(json!({"role": "assistant", "content": [{"type": "text", "text": "Now `export_video`"}]}));
        // Not after an answer, such as one paused in a web search: after the next user message.
        assert_eq!(addition(&catalog, &messages), None);
        messages.push(json!({"role": "user", "content": [{"type": "text", "text": "Go on"}]}));
        assert_eq!(addition(&catalog, &messages).unwrap()["content"][0]["tool"]["name"], "export_video");
    }

    #[test]
    fn forgetting_the_thinking_keeps_every_message_and_call() {
        let mut history = vec![
            json!({"role": "user", "content": [{"type": "text", "text": "cut"}]}),
            json!({"role": "assistant", "content": [
                {"type": "thinking", "thinking": "", "signature": "a"},
                {"type": "tool_use", "id": "t1", "name": "get_state", "input": {}},
            ]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}),
            json!({"role": "assistant", "content": [{"type": "redacted_thinking", "data": "b"}]}),
        ];
        forget_thinking(&mut history);
        assert_eq!(history[1]["content"], json!([{"type": "tool_use", "id": "t1", "name": "get_state", "input": {}}]));
        assert_eq!(history[3]["content"], json!([{"type": "text", "text": "(no words)"}]));
        assert_eq!(history.len(), 4);
    }

    #[test]
    fn a_stopped_turn_answers_every_call_it_left() {
        let mut messages = vec![
            json!({"role": "user", "content": "cut"}),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "get_state", "input": {}}]}),
        ];
        answer_missing(&mut messages);
        assert_eq!(messages[2]["content"][0]["tool_use_id"], "t1");
        assert_eq!(messages[2]["content"][0]["is_error"], true);
    }
}

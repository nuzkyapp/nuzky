//! Claude with the user's own Anthropic API key, without an installed agent: the turn talks to Anthropic's Messages
//! API itself (https://platform.claude.com/docs/en/api/messages) and runs Nuzky's tools in the app, as the ChatGPT turn
//! does. Anthropic has no official Rust SDK, so this is plain HTTP with server-sent events. OpenRouter answers the same
//! API for the models of many companies (https://openrouter.ai/docs/api/api-reference/anthropic-messages/create-a-message).

use crate::AgentId;
use crate::chatgpt::{CUT_OFF, IDLE, MAX_ERROR_BYTES, MAX_ROUNDS, POLL, STOPPED, Tools, call_tool, pause, tool_error};
use crate::event::{AgentEvent, ErrorCode, ToolStatus};
use crate::offer::{MORE, WEB, always, given, more, needed, searches};
use crate::turn::{IN_ORDER, Message, SYSTEM, Turn};
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Who answers the Messages API on the user's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Anthropic,
    OpenRouter,
}

impl Service {
    pub fn api(self) -> &'static str {
        match self {
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
        }
    }

    pub fn agent(self) -> AgentId {
        match self {
            Self::Anthropic => AgentId::Claude,
            Self::OpenRouter => AgentId::OpenRouter,
        }
    }

    /// Who answers, as the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Anthropic => "Claude",
            Self::OpenRouter => "OpenRouter",
        }
    }

    /// Who bills the key.
    pub fn company(self) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic",
            Self::OpenRouter => "OpenRouter",
        }
    }

    /// Where the user manages the key.
    fn site(self) -> &'static str {
        match self {
            Self::Anthropic => "the Claude Console",
            Self::OpenRouter => "OpenRouter's website",
        }
    }

    fn sign<B>(self, request: ureq::RequestBuilder<B>, key: &str) -> ureq::RequestBuilder<B> {
        match self {
            Self::Anthropic => request.header("x-api-key", key).header("anthropic-version", VERSION),
            Self::OpenRouter => request.header("authorization", format!("Bearer {key}")),
        }
    }
}

const VERSION: &str = "2023-06-01";
/// Server-side fallback on a safety refusal, routed by the refusal's category, and tools added in the middle of a
/// conversation by a system message, Anthropic's web search too (Claude Opus 5.5 and Sonnet 5.5, the models the panel
/// offers). OpenRouter turns on what a request needs by itself.
const BETAS: &str = "server-side-fallback-2026-07-01,inline-tools-2026-09-15";
/// OpenRouter's web search, for any model.
const OPENROUTER_SEARCH: &str = "openrouter:web_search";
const MAX_TOKENS: u32 = 32_000;
/// Anthropic asks to retry an overloaded (529) or briefly failing (500) request after a pause.
const BACKOFF: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];
/// How long a key's check may take.
const KEY_CHECK: Duration = Duration::from_secs(15);
const HERE: &str = "Nuzky's tools are your functions. MCP resources and prompts are not available here: the guide's rules and the creator's style are below, get_guide gives the guide's topics, the parameters of apply_edits list every edit's fields and get_guide(edits) what they mean. You start with the tools every request needs, and reading a topic gives you the ones its work needs from your next step, so read the guide's topic before you work on it, as the guide says, and no topic of work the user did not ask for. Get any other tool a topic, a message or an answer names, and your web search, with use_tools.";

pub struct ClaudeRequest {
    pub service: Service,
    /// The service's own address, or a test server.
    pub api: String,
    pub key: String,
    pub model: String,
    pub effort: Option<String>,
    pub guide: String,
    /// Nuzky's tools as MCP's `tools/list` lists them; null for a question without any.
    pub tools: Value,
    pub prompt: Message,
    /// Names the chat to OpenRouter, which then keeps it at the one provider whose cache holds it
    /// (https://openrouter.ai/docs/guides/best-practices/prompt-caching).
    pub session: Option<String>,
    /// The conversation as the Messages API takes it. The turn adds to it with every `AgentEvent::Step`.
    pub history: Arc<Mutex<Vec<Value>>>,
    pub run: Arc<dyn Tools>,
}

impl ClaudeRequest {
    /// Whether the model takes tools added in the middle of a conversation, which only Claude does.
    fn takes_additions(&self) -> bool {
        self.service == Service::Anthropic || self.model.starts_with("anthropic/")
    }
}

impl Turn {
    /// Starts a turn on the Messages API; `emit` gets its events from the turn's thread, ending with `Done` or `Error`.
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
        Ok(Turn::in_nuzky(stopping, finished, inbox))
    }
}

/// Checks a key with a request that costs nothing. It proves that the service takes the key, and for OpenRouter that the
/// key's own limit is not used up; whether the account has credit no such request tells.
pub fn check_key(service: Service, api: &str, key: &str) -> Result<()> {
    let (company, site) = (service.company(), service.site());
    let url = match service {
        Service::Anthropic => format!("{api}/models?limit=1"),
        // Its model list answers without a key too.
        Service::OpenRouter => format!("{api}/key"),
    };
    let request = service.sign(http().get(url), key).config().timeout_global(Some(KEY_CHECK)).build();
    let mut response = request.call().map_err(|error| match error {
        ureq::Error::Timeout(_) => anyhow!(
            "SOURCE_FAILED: {company} didn't answer in time. Check your internet connection, then check the key again."
        ),
        error => anyhow!("OFFLINE: Can't reach {company}. Check your internet connection. ({error})"),
    })?;
    match response.status().as_u16() {
        200 if service == Service::OpenRouter => {
            let said = response.body_mut().with_config().limit(MAX_ERROR_BYTES).read_to_string().unwrap_or_default();
            let said: Value = serde_json::from_str(&said).unwrap_or_default();
            let left = [&said["data"]["limit_remaining"], &said["data"]["effective_budget"]["remaining_usd"]];
            ensure!(
                left.iter().all(|left| left.as_f64().is_none_or(|left| left > 0.0)),
                "OUT_OF_CREDITS: This key has used up its limit. Raise the limit on {site}."
            );
            Ok(())
        }
        200 => Ok(()),
        401 => bail!("KEY_REJECTED: {company} didn't accept this key. Copy it again from {site}, or make a new one."),
        402 => bail!("OUT_OF_CREDITS: Your {company} credit has run out. Add credit on {site}."),
        403 => bail!(
            "KEY_NOT_ALLOWED: {company} refused the check. The key may be limited, or {company} isn't offered in your country."
        ),
        429 => bail!("RATE_LIMITED: Your {company} account reached its rate limit. Check again in a minute."),
        status => {
            bail!("SOURCE_FAILED: {company} isn't available just now (HTTP {status}). Check again in a few minutes.")
        }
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
            &format!("Nuzky couldn't finish {}'s edits. Press Stop to edit yourself.\n{error:#}", req.service.name()),
        );
    }
    let kept = if answered {
        answer_missing(&mut messages, STOPPED);
        messages
    } else if matches!(end, AgentEvent::Done { .. }) {
        messages
    } else {
        before
    };
    *req.history.lock().unwrap() = kept;
    if !stop.load(Ordering::Acquire) {
        emit(AgentEvent::Step);
    }
    end
}

/// Has Nuzky save the conversation with the `results` the calls of its last answer have so far, in case the app ends
/// before the turn does. A call about to run counts as cut off, so its edit is never made twice. A stopped turn saves
/// nothing more, as its project may be closing.
fn keep(
    req: &ClaudeRequest,
    messages: &[Value],
    results: &[Value],
    stop: &AtomicBool,
    emit: &mut dyn FnMut(AgentEvent),
) {
    if stop.load(Ordering::Acquire) {
        return;
    }
    let mut kept = messages.to_vec();
    if !results.is_empty() {
        kept.push(json!({"role": "user", "content": results}));
    }
    answer_missing(&mut kept, CUT_OFF);
    *req.history.lock().unwrap() = kept;
    emit(AgentEvent::Step);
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
    let name = req.service.name();
    // Without tools it is a question outside the panel, whose guide is all the model is told.
    let question = req.tools.is_null();
    let cache = json!({"type": "ephemeral"});
    // The mark after the tools and the instructions lets a new chat read them from the cache of the one before.
    let system = if question {
        json!(req.guide)
    } else {
        let text = format!("{SYSTEM}\n\n{HERE} {IN_ORDER}\n\n{}", req.guide);
        json!([{"type": "text", "text": text, "cache_control": cache}])
    };
    let additions = req.takes_additions();
    let whole = if question || !additions { Vec::new() } else { deferred(&req.tools, req.service) };
    let mut answered = false;
    for _ in 0..MAX_ROUNDS {
        // An answer paused in a web search cannot be followed by a message, so it is saved with the rest of it.
        if messages.last().is_some_and(|last| last["role"] == "user") {
            keep(req, messages, &[], stop, emit);
        }
        let addition = if additions { addition(&req.tools, messages) } else { None };
        let tools = if question || additions { whole.clone() } else { so_far(&req.tools, messages, req.service) };
        let mut sent = messages.clone();
        // What added tools for Claude earlier in the chat, before the user chose another company's model.
        if !additions {
            sent.retain(|message| message["role"] != "system");
        }
        // Marked here only: the mark on the whole request ends before a system message, so the added tools would be read in
        // full once more.
        sent.extend(addition.clone().map(|mut addition| {
            if let Some(last) = addition["content"].as_array_mut().and_then(|blocks| blocks.last_mut()) {
                last["cache_control"] = cache.clone();
            }
            addition
        }));
        let mut body = json!({
            "model": req.model,
            "max_tokens": MAX_TOKENS,
            "system": system,
            "tools": tools,
            "messages": sent,
            "stream": true,
        });
        if req.service == Service::Anthropic {
            body["fallbacks"] = json!("default");
        }
        // Nothing reads a question's request again, and writing to the cache costs more than plain input.
        if !question {
            body["cache_control"] = cache.clone();
        }
        if let Some(session) = req.session.as_ref().filter(|_| req.service == Service::OpenRouter) {
            body["session_id"] = json!(session);
        }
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
                    failure(
                        ErrorCode::AgentFailed,
                        &format!("{name} declined this request. Try putting it another way."),
                    ),
                    true,
                );
            }
            "max_tokens" => {
                return (
                    failure(
                        ErrorCode::AgentFailed,
                        &format!("{name}'s answer grew too long and was cut off. Send \"go on\"."),
                    ),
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
            keep(req, messages, &results, stop, emit);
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
        "{name} stopped after {MAX_ROUNDS} rounds of tools in one message, so a model going in circles can't use up your credit. Send \"go on\" to let it continue."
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
/// copy or the guide carries another style; the words and the tool calls stay. OpenRouter's searches go too: what one
/// found is in such a block, and without it, or with another model, the search is a call nothing answers. So do the empty
/// words some models leave around one, which they refuse without it.
pub fn forget_thinking(history: &mut [Value]) {
    for message in history.iter_mut().filter(|message| message["role"] == "assistant") {
        let Some(blocks) = message["content"].as_array_mut() else { continue };
        blocks.retain(|block| {
            !matches!(block["type"].as_str(), Some("thinking" | "redacted_thinking"))
                && block["name"] != OPENROUTER_SEARCH
                && block["text"] != ""
        });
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
    let (service, name) = (req.service, req.service.name());
    let interrupted = |detail: &str| interrupted(service, detail);
    let mut pauses = BACKOFF.iter().copied();
    let events = loop {
        let url = format!("{}/messages", req.api);
        let wire = post(http.clone(), service, url, req.key.clone(), body.to_owned(), stop.clone());
        match next(service, &wire, stop)? {
            Wire::Open => break wire,
            Wire::Refused { status: status @ (429 | 500 | 503 | 529), body, retry_after } => match pauses.next() {
                Some(time) => pause(retry_after.map_or(time, |s| Duration::from_secs(s.min(30))), stop)?,
                None => return Err(refused(service, status, &body)),
            },
            Wire::Refused { status, body, .. } => return Err(refused(service, status, &body)),
            Wire::Broken(error) => {
                return Err(failure(
                    ErrorCode::AgentFailed,
                    &format!("Couldn't reach {name}. Check the internet connection.\n{error}"),
                ));
            }
            _ => return Err(interrupted(&format!("{name} answered without a stream"))),
        }
    };
    let mut blocks: Vec<Value> = Vec::new();
    let mut inputs: Vec<String> = Vec::new();
    let mut reason = String::new();
    // The searches the panel shows; the code the web search runs to filter its results on Anthropic's side is not one.
    let mut searches: Vec<String> = Vec::new();
    // OpenRouter's search sends no result: it is over once the answer goes on.
    let mut searching: Option<Value> = None;
    loop {
        let event = match next(service, &events, stop)? {
            Wire::Event(event) => event,
            Wire::Broken(error) => return Err(interrupted(&error)),
            _ => return Err(interrupted("The stream ended before message_stop")),
        };
        let index = event["index"].as_u64().unwrap_or_default() as usize;
        if matches!(event["type"].as_str(), Some("content_block_start" | "message_delta"))
            && let Some(block) = searching.take()
        {
            emit(search(&block, ToolStatus::Done));
        }
        match event["type"].as_str().unwrap_or_default() {
            "content_block_start" => {
                let block = event["content_block"].clone();
                if block["type"] == "server_tool_use" {
                    log::info!("{name} used its server tool {}", block["name"]);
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
                    if block["name"] == OPENROUTER_SEARCH {
                        searching = Some(block.clone());
                    }
                }
            }
            "message_start" => {
                log::info!("{name} {} usage at start: {}", event["message"]["model"], event["message"]["usage"])
            }
            "message_delta" => {
                log::info!("{name} usage at end: {}", event["usage"]);
                if let Some(stop_reason) = event["delta"]["stop_reason"].as_str() {
                    reason = stop_reason.to_owned();
                }
            }
            "message_stop" => return Ok((blocks.into_iter().filter(|block| !block.is_null()).collect(), reason)),
            "error" => return Err(problem(service, None, &event["error"])),
            _ => {}
        }
    }
}

fn append(block: &mut Value, field: &str, text: &str) {
    let now = block[field].as_str().unwrap_or_default();
    block[field] = Value::from(format!("{now}{text}"));
}

fn shown(block: &Value) -> bool {
    matches!(block["name"].as_str(), Some("web_search" | "web_fetch" | OPENROUTER_SEARCH))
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
fn post(
    http: ureq::Agent,
    service: Service,
    url: String,
    key: String,
    body: String,
    stop: Arc<AtomicBool>,
) -> Receiver<Wire> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let mut request = service.sign(http.post(&url), &key).header("content-type", "application/json");
        if service == Service::Anthropic {
            request = request.header("anthropic-beta", BETAS);
        }
        let response = request.send(body);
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
                    Err(error) => Wire::Broken(format!("Reading {}'s answer: {error}", service.name())),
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

fn next(service: Service, wire: &Receiver<Wire>, stop: &AtomicBool) -> Result<Wire, AgentEvent> {
    let since = Instant::now();
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(AgentEvent::Done { stopped: true });
        }
        match wire.recv_timeout(POLL) {
            Ok(wire) => return Ok(wire),
            Err(RecvTimeoutError::Timeout) if since.elapsed() < IDLE => {}
            Err(RecvTimeoutError::Timeout) => {
                return Err(interrupted(service, &format!("{} sent nothing for 5 minutes", service.name())));
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(Wire::End),
        }
    }
}

/// Runs one tool Claude called and gives back its `tool_result` block; None when the turn was stopped meanwhile.
fn run_call(req: &ClaudeRequest, call: &Value, stop: &AtomicBool, emit: &mut dyn FnMut(AgentEvent)) -> Option<Value> {
    let id = call["id"].as_str().unwrap_or_default().to_owned();
    let name = call["name"].as_str().unwrap_or_default().to_owned();
    let input = call["input"].clone();
    // Getting tools is no step the panel shows; using them is.
    if name == MORE {
        let text = given(&req.tools, &input);
        return Some(json!({"type": "tool_result", "tool_use_id": id, "content": [{"type": "text", "text": text}]}));
    }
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
fn deferred(tools: &Value, service: Service) -> Vec<Value> {
    let tools = tools.as_array().cloned().unwrap_or_default();
    let mut functions = functions(&tools);
    for (function, tool) in functions.iter_mut().zip(&tools) {
        if !always(tool) {
            function["defer_loading"] = json!(true);
        }
    }
    functions.extend(self::functions(&[more(service.company())]));
    functions
}

/// The tools the conversation has come to need by now, for a model that takes them only from the request's own list.
fn so_far(tools: &Value, messages: &[Value], service: Service) -> Vec<Value> {
    let needed = needed(tools, messages);
    let offered = |tool: &&Value| always(tool) || needed.iter().any(|name| tool["name"] == *name);
    let mut offered: Vec<Value> = tools.as_array().into_iter().flatten().filter(offered).cloned().collect();
    offered.push(more(service.company()));
    let mut functions = functions(&offered);
    if searches(messages) {
        functions.push(json!({"type": OPENROUTER_SEARCH, "parameters": {"max_results": 5}}));
    }
    functions
}

/// A system message whose `tool_addition` blocks add the tools the conversation has come to need since the last one, the
/// web search among them, or None. It follows only a user message, never an answer paused in a web search, and goes into
/// the history only with the answer to its request, as a system message must come last or before an answer.
fn addition(tools: &Value, messages: &[Value]) -> Option<Value> {
    if messages.last().is_none_or(|last| last["role"] != "user") {
        return None;
    }
    let added: Vec<&Value> = messages
        .iter()
        .filter(|message| message["role"] == "system")
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .filter(|block| block["type"] == "tool_addition")
        .map(|block| &block["tool"])
        .collect();
    let mut blocks: Vec<Value> = needed(tools, messages)
        .into_iter()
        .filter(|name| !added.iter().any(|tool| tool["name"] == *name))
        .map(|name| json!({"type": "tool_addition", "tool": {"type": "tool_reference", "name": name}}))
        .collect();
    if searches(messages) && !added.iter().any(|tool| tool["definition"]["name"] == WEB) {
        // The basic search: the one that filters pages with code execution takes about 5,900 tokens, this one 2,700.
        // Anthropic refuses its own tools with `defer_loading`, so it comes whole when it is asked for.
        let search = json!({"type": "web_search_20250305", "name": WEB, "max_uses": 5});
        blocks.push(json!({"type": "tool_addition", "tool": {"type": "tool_definition", "definition": search}}));
    }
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
fn answer_missing(messages: &mut Vec<Value>, why: &str) {
    let Some(at) = messages.iter().rposition(|message| message["role"] == "assistant") else { return };
    let blocks = |message: &Value| message["content"].as_array().cloned().unwrap_or_default();
    let results = messages.get(at + 1).map(blocks).unwrap_or_default();
    let missing: Vec<Value> = blocks(&messages[at])
        .iter()
        .filter(|block| block["type"] == "tool_use")
        .filter(|block| !results.iter().any(|result| result["tool_use_id"] == block["id"]))
        .map(|block| json!({"type": "tool_result", "tool_use_id": block["id"], "content": why, "is_error": true}))
        .collect();
    if missing.is_empty() {
        return;
    }
    match messages.get_mut(at + 1).and_then(|next| next["content"].as_array_mut()) {
        Some(results) => results.extend(missing),
        None => messages.push(json!({"role": "user", "content": missing})),
    }
}

fn failure(code: ErrorCode, message: &str) -> AgentEvent {
    AgentEvent::Error { code, message: message.to_owned() }
}

fn interrupted(service: Service, detail: &str) -> AgentEvent {
    failure(
        ErrorCode::AgentFailed,
        &format!("The connection to {} broke off before the answer was complete.\n{detail}", service.name()),
    )
}

fn refused(service: Service, status: u16, body: &str) -> AgentEvent {
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    problem(service, Some(status), &body["error"])
}

/// What an error means for the user, by Anthropic's documented error types
/// (https://platform.claude.com/docs/en/api/errors), which OpenRouter answers with too.
fn problem(service: Service, status: Option<u16>, error: &Value) -> AgentEvent {
    let kind = error["type"].as_str().unwrap_or_default();
    let message = error["message"].as_str().unwrap_or_default();
    let (name, company, site) = (service.name(), service.company(), service.site());
    log::warn!("{name} refused a request: status {status:?}, type {kind}");
    let too_long = ["prompt is too long", "context length", "context window"].iter().any(|said| message.contains(said));
    match (kind, status) {
        ("authentication_error", _) | (_, Some(401)) => failure(
            ErrorCode::NotSignedIn,
            &format!("{company} didn't accept the API key. Check it in Settings, AI for editing."),
        ),
        // OpenRouter refuses so what a key's own limit or the account's privacy settings rule out, and says which.
        ("permission_error", _) | (_, Some(403)) if service == Service::Anthropic || message.is_empty() => failure(
            ErrorCode::NotSignedIn,
            &format!("{company} didn't accept the API key. Check it in Settings, AI for editing."),
        ),
        ("billing_error", _) | (_, Some(402)) => out_of_credit(company, site),
        _ if message.contains("credit balance") => out_of_credit(company, site),
        ("rate_limit_error", _) | (_, Some(429)) => failure(
            ErrorCode::UsageLimit,
            &format!("Your {company} account reached its rate limit. Try again in a minute."),
        ),
        ("overloaded_error" | "api_error", _) | (_, Some(500..)) => {
            failure(ErrorCode::AgentFailed, &format!("{name} isn't available just now. Try again in a few minutes."))
        }
        _ if too_long => failure(
            ErrorCode::SessionGone,
            "This chat is longer than the AI can read. Start a new chat with your message; your edits stay in the project.",
        ),
        _ if message.is_empty() => {
            failure(ErrorCode::AgentFailed, &format!("{name} refused the request without saying why."))
        }
        _ => failure(ErrorCode::AgentFailed, &format!("{message}\nHTTP {}", status.unwrap_or_default())),
    }
}

fn out_of_credit(company: &str, site: &str) -> AgentEvent {
    let message = format!("Your {company} credit has run out. Add credit on {site}, then try again.");
    failure(ErrorCode::UsageLimit, &message)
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
    fn a_chat_that_searched_through_openrouter_goes_on_with_another_model() {
        let mut history = [
            json!({"role": "user", "content": [{"type": "text", "text": "Which green?"}]}),
            json!({"role": "assistant", "content": [
                {"type": "server_tool_use", "id": "ws_1", "name": OPENROUTER_SEARCH, "input": {}},
                {"type": "text", "text": ""},
                {"type": "redacted_thinking", "data": "openrouter-server-tool.x"},
                {"type": "text", "text": "#1ED760"},
            ]}),
        ];
        forget_thinking(&mut history);
        assert_eq!(history[1]["content"], json!([{"type": "text", "text": "#1ED760"}]));
    }

    #[test]
    fn a_stopped_turn_answers_every_call_it_left() {
        let mut messages = vec![
            json!({"role": "user", "content": "cut"}),
            json!({"role": "assistant", "content": [
                {"type": "tool_use", "id": "t1", "name": "get_state", "input": {}},
                {"type": "tool_use", "id": "t2", "name": "apply_edits", "input": {}},
            ]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "state"}]}),
        ];
        answer_missing(&mut messages, STOPPED);
        let results = messages[2]["content"].as_array().unwrap();
        assert_eq!((messages.len(), results.len()), (3, 2));
        assert_eq!((&results[0]["content"], &results[1]["tool_use_id"]), (&json!("state"), &json!("t2")));
        assert_eq!(results[1]["is_error"], true);
    }
}

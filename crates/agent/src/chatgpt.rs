//! ChatGPT on the user's own plan, without an installed agent: the turn talks to OpenAI's Responses
//! API itself (https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)
//! and runs Nuzky's tools in the app, as the MCP bridge's clients run them. See
//! docs/AI-ARCHITECTURE.md, "AI panel".

use crate::event::{AgentEvent, ErrorCode, ToolStatus, web_search_input};
use crate::offer::{MORE, always, given, more, needed, searches};
use crate::turn::{IN_ORDER, Message, SYSTEM, Turn};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// Answers with tool calls one message may take. Counting its steps, the longest flow the guide
/// describes, a rough cut of a few minutes of video with captions and an export, takes 30 to 60 (a
/// waveform look at each cut, job waits of 25 s); a model that needs more is most likely going in
/// circles, which would only use up the user's plan.
pub(crate) const MAX_ROUNDS: usize = 100;
/// How often a waiting turn looks whether it was stopped.
pub(crate) const POLL: Duration = Duration::from_millis(50);
/// A stream that sends nothing for this long has stalled.
pub(crate) const IDLE: Duration = Duration::from_secs(300);
/// Pauses before asking again when ChatGPT is briefly unavailable (503), as OpenAI asks.
const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];
/// Error answers are short; this keeps a broken one from filling memory.
pub(crate) const MAX_ERROR_BYTES: u64 = 64 * 1024;
const NAMESPACE: &str = "nuzky";
/// The input item that adds tools in the middle of a conversation.
const ADDITION: &str = "additional_tools";
/// What an MCP client has that this turn does not.
const HERE: &str = "Nuzky's tools are the functions in the nuzky namespace. MCP resources and prompts are not available here: the guide's rules and the creator's style are below, get_guide gives the guide's topics, the parameters of apply_edits list every edit's fields and get_guide(edits) what they mean. You start with the tools every request needs, and reading a topic gives you the ones its work needs from your next step, so read the guide's topic before you work on it, as the guide says, and no topic of work the user did not ask for. Get any other tool a topic, a message or an answer names, and your web search, with use_tools.";
/// What comes before instructions that differ from the ones the conversation began with.
const CHANGED: &str =
    "Your instructions changed, for example the creator's style. From here on these replace the earlier ones whole:";
const LIMIT: &str = "You've reached a usage limit of your ChatGPT plan, or one set for Nuzky in ChatGPT's settings.";
const NO_PLAN: &str = "ChatGPT hasn't allowed Nuzky to use your plan yet. Open ChatGPT account… and allow it.";
const TOO_LONG: &str = "ChatGPT can read only so much of one chat, and this one is past it. Start a new chat with your message; this one stays here to read, and your edits stay in the project.";
/// How much of a problem in an unknown shape the panel and the log show.
const MAX_SENT_CHARS: usize = 500;
/// What a call the turn stopped before it finished answers, as ChatGPT needs an answer to every call.
pub(crate) const STOPPED: &str =
    "RUN_STOPPED: the user stopped you before this call finished. Read get_state before changing anything.";
/// What a call answers in the copy saved before it runs, which is read only when the app ended meanwhile.
pub(crate) const CUT_OFF: &str = "CUT_OFF: Nuzky closed before this call answered, so its edit may be in the project \
already. Read get_state before changing anything.";

/// Nuzky's tools as the turn runs them, in the app.
pub trait Tools: Send + Sync + 'static {
    /// One call; the answer is an MCP `CallToolResult` as JSON.
    fn call(&self, name: &str, arguments: Value) -> Value;
    /// The turn ended or was stopped: a call still running ends, and a run left open is kept.
    fn end(&self) -> Result<()>;
}

pub struct ChatGptRequest {
    /// `https://api.openai.com/v1`, or a test server.
    pub api: String,
    /// The slug from the account's model list.
    pub model: String,
    pub effort: Option<String>,
    /// The guide's rules with the creator's style, which an MCP client gets as the server's instructions.
    pub guide: String,
    /// Nuzky's tools as MCP's `tools/list` lists them; null for a question without any.
    pub tools: Value,
    pub prompt: Message,
    /// The conversation as the Responses API takes it, as `input`. Nuzky keeps it: nothing is stored
    /// on OpenAI's side. The turn adds to it with every `AgentEvent::Step`.
    pub history: Arc<Mutex<Vec<Value>>>,
    /// A valid access token; `true` renews it although it has not expired, after ChatGPT refused it.
    pub token: Arc<dyn Fn(bool) -> Result<String> + Send + Sync>,
    pub run: Arc<dyn Tools>,
}

impl Turn {
    /// Starts a ChatGPT turn; `emit` gets its events from the turn's thread, ending with `Done` or `Error`.
    pub fn chatgpt(req: ChatGptRequest, mut emit: impl FnMut(AgentEvent) + Send + 'static) -> Result<Turn> {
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

fn run(req: &ChatGptRequest, stop: &Arc<AtomicBool>, inbox: &Waiting, emit: &mut dyn FnMut(AgentEvent)) -> AgentEvent {
    let before = req.history.lock().unwrap().clone();
    let mut items = before.clone();
    // Without tools it is a question outside the panel, whose guide is all the model is told.
    if !req.tools.is_null() {
        instruct(&mut items, &format!("{SYSTEM}\n\n{HERE} {IN_ORDER}\n\n{}", req.guide));
    }
    let (mut end, answered) = match user(&req.prompt) {
        Ok(first) => {
            items.push(first);
            converse(req, &mut items, stop, inbox, emit)
        }
        Err(error) => (failure(ErrorCode::AgentFailed, &format!("{error:#}")), false),
    };
    // A run ChatGPT left open that could not be kept leaves the editor locked, so the panel says so.
    if let Err(error) = req.run.end()
        && !matches!(end, AgentEvent::Error { .. })
    {
        end = failure(
            ErrorCode::AgentFailed,
            &format!("Nuzky couldn't finish ChatGPT's edits. Use Stop and edit in the top bar.\n{error:#}"),
        );
    }
    // A message ChatGPT never answered leaves the conversation when it failed, as the panel gives it back
    // to the field; a stopped one stays, as the panel still shows it.
    let kept = if answered {
        answer_missing(&mut items, STOPPED);
        items
    } else if matches!(end, AgentEvent::Done { .. }) {
        items
    } else {
        before
    };
    *req.history.lock().unwrap() = kept;
    if !stop.load(Ordering::Acquire) {
        emit(AgentEvent::Step);
    }
    end
}

/// Has Nuzky save the conversation so far, in case the app ends before the turn does. A call about to run counts as cut
/// off, so its edit is never made twice. A stopped turn saves nothing more, as its project may be closing.
fn keep(req: &ChatGptRequest, items: &[Value], stop: &AtomicBool, emit: &mut dyn FnMut(AgentEvent)) {
    if stop.load(Ordering::Acquire) {
        return;
    }
    let mut kept = items.to_vec();
    answer_missing(&mut kept, CUT_OFF);
    *req.history.lock().unwrap() = kept;
    emit(AgentEvent::Step);
}

/// Messages the user sent while ChatGPT works; None once the turn takes no more.
type Waiting = Arc<Mutex<Option<Vec<Message>>>>;

fn user(message: &Message) -> Result<Value> {
    let mut content = vec![json!({"type": "input_text", "text": message.text})];
    for data in message.base64_images()? {
        content.push(json!({"type": "input_image", "image_url": format!("data:image/jpeg;base64,{data}")}));
    }
    Ok(json!({"type": "message", "role": "user", "content": content}))
}

/// Puts the instructions into the conversation, where OpenAI caches them: a request's own `instructions` cost their full
/// price every time. They come first and stay as they were; ones that changed since follow what was said, so that all
/// before them still comes from the cache.
fn instruct(items: &mut Vec<Value>, instructions: &str) {
    let message =
        |text: &str| json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": text}]});
    let last = items.iter().rfind(|item| item["type"] == "message" && item["role"] == "developer");
    match last.map(|last| last["content"][0]["text"].as_str().unwrap_or_default()) {
        None => items.insert(0, message(instructions)),
        Some(last) if last.ends_with(instructions) => {}
        Some(_) => items.push(message(&format!("{CHANGED}\n\n{instructions}"))),
    }
}

/// Asks ChatGPT and runs the tools it calls until it answers without calling one. Also says whether
/// ChatGPT completed any answer, which decides what the conversation keeps of this turn.
fn converse(
    req: &ChatGptRequest,
    items: &mut Vec<Value>,
    stop: &Arc<AtomicBool>,
    inbox: &Waiting,
    emit: &mut dyn FnMut(AgentEvent),
) -> (AgentEvent, bool) {
    let http = http();
    let question = req.tools.is_null();
    let mut answered = false;
    for _ in 0..MAX_ROUNDS {
        keep(req, items, stop, emit);
        let mut tools = Vec::new();
        if !question {
            if let Some(addition) = addition(&req.tools, items) {
                items.insert(unsent(items), addition);
            }
            let first: Vec<&Value> = req.tools.as_array().into_iter().flatten().filter(|tool| always(tool)).collect();
            tools.push(namespace(first.into_iter().chain([&more("OpenAI")])));
        }
        // It works only from `tools`, which start the request, so turning it on costs one read of the whole conversation
        // without the cache. It stays on, as turning it off again would cost another.
        if searches(items) {
            // OpenAI's web search of its own index, as Codex sends it: no live page fetch.
            tools.push(json!({"type": "web_search", "external_web_access": false}));
        }
        let mut body = json!({
            "model": req.model,
            "input": sent(&req.tools, items),
            "tools": tools,
            "store": false,
            "stream": true,
            // Nothing is stored, so the model's reasoning goes back to it with the history.
            "include": ["reasoning.encrypted_content"],
        });
        if question {
            body["instructions"] = json!(req.guide);
        }
        if let Some(effort) = &req.effort {
            body["reasoning"] = json!({"effort": effort});
        }
        let output = match respond(&http, req, &body.to_string(), stop, emit) {
            Ok(output) => output,
            Err(end) => return (end, answered),
        };
        answered = true;
        if let Some(other) = output.iter().find(|item| {
            !matches!(item["type"].as_str(), Some("message" | "reasoning" | "function_call" | "web_search_call"))
        }) {
            let what = other["type"].as_str().unwrap_or("unknown");
            return (
                failure(
                    ErrorCode::AgentFailed,
                    &format!("ChatGPT tried to use a tool Nuzky did not give it ({what}), so Nuzky stopped it."),
                ),
                true,
            );
        }
        let calls: Vec<Value> = output.iter().filter(|item| item["type"] == "function_call").cloned().collect();
        items.extend(output.into_iter().filter_map(as_input));
        if calls.is_empty() {
            let mut waiting = inbox.lock().unwrap();
            // A message that came with the answer is asked about at once rather than ending the turn.
            if waiting.as_ref().is_none_or(Vec::is_empty) {
                *waiting = None;
                return (AgentEvent::Done { stopped: false }, true);
            }
        }
        for call in &calls {
            keep(req, items, stop, emit);
            let Some(output) = run_call(req, call, stop, emit) else {
                return (AgentEvent::Done { stopped: true }, true);
            };
            items.push(json!({"type": "function_call_output", "call_id": call["call_id"], "output": output}));
        }
        let waiting = inbox.lock().unwrap().as_mut().map(std::mem::take).unwrap_or_default();
        for message in &waiting {
            match user(message) {
                Ok(message) => items.push(message),
                Err(error) => return (failure(ErrorCode::AgentFailed, &format!("{error:#}")), answered),
            }
        }
    }
    let message = format!(
        "ChatGPT stopped after {MAX_ROUNDS} rounds of tools in one message, so a model going in circles can't use up your plan. Send \"go on\" to let it continue."
    );
    (failure(ErrorCode::AgentFailed, &message), answered)
}

/// What one request's thread reports.
enum Wire {
    /// The answer streams; its events follow.
    Open {
        request: Option<String>,
    },
    Refused {
        status: u16,
        body: String,
        request: Option<String>,
    },
    Event(Value),
    End,
    Broken(String),
    /// No valid access token: the sign-in's own error.
    NoToken(anyhow::Error),
}

/// One answer of ChatGPT's, streamed: its words go to the panel as they come, and its output items come
/// back once it completed. Anything else ends the turn with the event that ends it.
fn respond(
    http: &ureq::Agent,
    req: &ChatGptRequest,
    body: &str,
    stop: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(AgentEvent),
) -> Result<Vec<Value>, AgentEvent> {
    let mut renewed = false;
    let mut pauses = BACKOFF.iter().copied();
    let (events, request) = loop {
        let url = format!("{}/responses", req.api);
        let wire = post(http.clone(), url, req.token.clone(), renewed, body.to_owned(), stop.clone());
        match next(&wire, stop)? {
            Wire::Open { request } => break (wire, request),
            // An access token can stop working before it expires, e.g. once another window renewed it.
            Wire::Refused { status: 401, .. } if !renewed => renewed = true,
            Wire::Refused { status: 503, body, request } => match pauses.next() {
                Some(time) => pause(time, stop)?,
                None => return Err(refused(503, &body, request.as_deref())),
            },
            Wire::Refused { status, body, request } => return Err(refused(status, &body, request.as_deref())),
            Wire::NoToken(error) => return Err(token_failure(&error)),
            Wire::Broken(error) => {
                return Err(failure(
                    ErrorCode::AgentFailed,
                    &format!("Couldn't reach ChatGPT. Check the internet connection.\n{error}"),
                ));
            }
            _ => return Err(interrupted("ChatGPT answered without a stream")),
        }
    };
    let mut output = Vec::new();
    loop {
        let event = match next(&events, stop)? {
            Wire::Event(event) => event,
            Wire::Broken(error) => return Err(interrupted(&error)),
            _ => return Err(interrupted("The stream ended without response.completed")),
        };
        let id = request.as_deref().or(event["response"]["id"].as_str());
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" => {
                if let Some(text) = event["delta"].as_str().filter(|text| !text.is_empty()) {
                    emit(AgentEvent::Text { text: text.to_owned() });
                }
            }
            // ChatGPT searches the web on OpenAI's servers within the answer; the panel shows each search.
            "response.output_item.added" if event["item"]["type"] == "web_search_call" => {
                emit(search(&event["item"], ToolStatus::Running));
            }
            "response.output_item.done" => {
                let item = &event["item"];
                if item["type"] == "web_search_call" {
                    let failed = item["status"] == "failed";
                    emit(search(item, if failed { ToolStatus::Failed } else { ToolStatus::Done }));
                }
                output.push(item.clone());
            }
            "response.completed" => {
                log::info!("ChatGPT usage: {}", event["response"]["usage"]);
                return Ok(output);
            }
            // A usage limit can come this way after the answer began.
            "response.failed" => return Err(problem(None, &event["response"]["error"], id)),
            // OpenAI's own clients read the problem from a nested `error`; the API reference puts it on the event.
            "error" => {
                let nested = event["error"]["code"].is_string() || event["error"]["message"].is_string();
                let error = if nested { &event["error"] } else { &event };
                return Err(problem(None, error, id));
            }
            "response.incomplete" => {
                let reason = event["response"]["incomplete_details"]["reason"].as_str().unwrap_or("unknown");
                return Err(failure(
                    ErrorCode::AgentFailed,
                    &format!("ChatGPT stopped before its answer was complete.\nReason: {reason}"),
                ));
            }
            _ => {}
        }
    }
}

fn search(item: &Value, status: ToolStatus) -> AgentEvent {
    AgentEvent::Tool {
        id: item["id"].as_str().unwrap_or_default().to_owned(),
        name: "web_search".into(),
        status,
        input: web_search_input(&item["action"]),
    }
}

/// Gets the token and sends one request on its own thread, so the turn can stop without waiting for
/// the network, a renewal included. A stopped turn drops the receiver, and the thread closes the
/// connection at the next event.
fn post(
    http: ureq::Agent,
    url: String,
    token: Arc<dyn Fn(bool) -> Result<String> + Send + Sync>,
    renew: bool,
    body: String,
    stop: Arc<AtomicBool>,
) -> Receiver<Wire> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let token = match token(renew) {
            Ok(token) => token,
            Err(error) => return drop(tx.send(Wire::NoToken(error))),
        };
        if stop.load(Ordering::Acquire) {
            return;
        }
        let response = http
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream")
            .send(body);
        let mut response = match response {
            Ok(response) => response,
            Err(error) => return drop(tx.send(Wire::Broken(error.to_string()))),
        };
        let status = response.status().as_u16();
        let request = response.headers().get("x-request-id").and_then(|v| v.to_str().ok()).map(str::to_owned);
        if status != 200 {
            let body = response.body_mut().with_config().limit(MAX_ERROR_BYTES).read_to_string().unwrap_or_default();
            return drop(tx.send(Wire::Refused { status, body, request }));
        }
        if tx.send(Wire::Open { request }).is_err() {
            return;
        }
        // Server-sent events: `data:` lines, each event ended by an empty line.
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
                    Err(error) => Wire::Broken(format!("Reading ChatGPT's answer: {error}")),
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
            Err(RecvTimeoutError::Timeout) => return Err(interrupted("ChatGPT sent nothing for 5 minutes")),
            Err(RecvTimeoutError::Disconnected) => return Ok(Wire::End),
        }
    }
}

pub(crate) fn pause(time: Duration, stop: &AtomicBool) -> Result<(), AgentEvent> {
    let until = Instant::now() + time;
    while Instant::now() < until {
        if stop.load(Ordering::Acquire) {
            return Err(AgentEvent::Done { stopped: true });
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

/// Runs one call ChatGPT made and gives back its output for ChatGPT; None when the turn was stopped
/// meanwhile. The call runs on its own thread, so Stop ends the turn at once even while it runs; the
/// session refuses its late edits with RUN_STOPPED.
fn run_call(req: &ChatGptRequest, call: &Value, stop: &AtomicBool, emit: &mut dyn FnMut(AgentEvent)) -> Option<Value> {
    let id = call["call_id"].as_str().unwrap_or_default().to_owned();
    let name = call["name"].as_str().unwrap_or_default().to_owned();
    let arguments = serde_json::from_str::<Value>(call["arguments"].as_str().unwrap_or("{}"));
    // Getting tools is no step the panel shows; using them is.
    if name == MORE && call["namespace"].as_str().is_none_or(|namespace| namespace == NAMESPACE) {
        return Some(Value::from(given(&req.tools, &arguments.unwrap_or_default())));
    }
    emit(AgentEvent::Tool {
        id: id.clone(),
        name: name.clone(),
        status: ToolStatus::Running,
        input: arguments.as_ref().ok().cloned(),
    });
    let result = match arguments {
        Err(error) => tool_error(&format!("INVALID_ARGUMENTS: the arguments are not JSON: {error}")),
        Ok(_) if call["namespace"].as_str().is_some_and(|namespace| namespace != NAMESPACE) => {
            tool_error("UNKNOWN_TOOL: only the tools in the nuzky namespace exist")
        }
        Ok(arguments) => call_tool(&req.run, &name, arguments, stop)?,
    };
    let status = if result["isError"] == true { ToolStatus::Failed } else { ToolStatus::Done };
    emit(AgentEvent::Tool { id, name, status, input: None });
    Some(output(&result))
}

/// Runs one of Nuzky's tools on its own thread, so Stop ends the turn at once even while it runs; None when the turn
/// was stopped meanwhile. The session refuses the call's late edits with RUN_STOPPED.
pub(crate) fn call_tool(run: &Arc<dyn Tools>, name: &str, arguments: Value, stop: &AtomicBool) -> Option<Value> {
    let (tx, rx) = mpsc::channel();
    let (run, tool) = (run.clone(), name.to_owned());
    std::thread::spawn(move || drop(tx.send(run.call(&tool, arguments))));
    loop {
        if stop.load(Ordering::Acquire) {
            return None;
        }
        match rx.recv_timeout(POLL) {
            Ok(result) => return Some(result),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Some(tool_error("TOOL_FAILED: the tool did not answer")),
        }
    }
}

pub(crate) fn tool_error(message: &str) -> Value {
    json!({"content": [{"type": "text", "text": message}], "isError": true})
}

/// An MCP tool result as a function call's output: its text, with its images as images.
fn output(result: &Value) -> Value {
    let parts: Vec<Value> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| match part["type"].as_str()? {
            "text" => Some(json!({"type": "input_text", "text": part["text"]})),
            "image" => Some(json!({
                "type": "input_image",
                "image_url": format!("data:{};base64,{}", part["mimeType"].as_str()?, part["data"].as_str()?),
            })),
            _ => None,
        })
        .collect();
    if parts.iter().any(|part| part["type"] == "input_image") {
        return Value::from(parts);
    }
    let text: Vec<&str> = parts.iter().filter_map(|part| part["text"].as_str()).collect();
    if text.is_empty() { Value::from(result["structuredContent"].to_string()) } else { Value::from(text.join("\n")) }
}

/// The item that gives ChatGPT the tools the conversation has come to need since the last one, or None. The conversation
/// keeps their names and each request writes them out (`sent`), so a saved chat goes on with the tools as they are now.
fn addition(tools: &Value, items: &[Value]) -> Option<Value> {
    let added: Vec<&Value> = items.iter().filter(|item| item["type"] == ADDITION).map(|item| &item["tools"]).collect();
    let has = |name: &str| added.iter().filter_map(|names| names.as_array()).flatten().any(|added| added == name);
    let names: Vec<&str> = needed(tools, items).into_iter().filter(|name| !has(name)).collect();
    (!names.is_empty()).then(|| json!({"type": ADDITION, "role": "developer", "tools": names}))
}

/// Where the answers and messages begin that the next request sends for the first time. An addition goes before them, as
/// OpenAI's cache reaches up to the last of them: after it, the tools would be read in full once more.
fn unsent(items: &[Value]) -> usize {
    let new = |item: &Value| item["type"] == "function_call_output" || item["role"] == "user";
    items.iter().rposition(|item| !new(item)).map_or(0, |last| last + 1)
}

/// The conversation as a request carries it: each addition of tools with their definitions, where it happened. What
/// comes before it stays the same, so OpenAI's prompt cache still has it; a longer `tools` would start it over.
fn sent(tools: &Value, items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .filter_map(|item| {
            if item["type"] != ADDITION {
                return Some(item.clone());
            }
            let names = item["tools"].as_array()?;
            let added: Vec<&Value> =
                tools.as_array()?.iter().filter(|tool| !always(tool) && names.contains(&tool["name"])).collect();
            (!added.is_empty())
                .then(|| json!({"type": ADDITION, "role": "developer", "tools": [namespace(added.into_iter())]}))
        })
        .collect()
}

/// Nuzky's MCP tools as function tools in one namespace, the form ChatGPT plan usage takes them in.
fn namespace<'a>(tools: impl Iterator<Item = &'a Value>) -> Value {
    let functions: Vec<Value> = tools
        .map(|tool| {
            let mut parameters = tool["inputSchema"].clone();
            if let Some(schema) = parameters.as_object_mut() {
                schema.remove("$schema");
            }
            // Strict mode would make every optional argument required.
            json!({"type": "function", "name": tool["name"], "description": tool["description"], "parameters": parameters, "strict": false})
        })
        .collect();
    json!({"type": "namespace", "name": NAMESPACE, "description": "Nuzky's tools for editing the project open in the app.", "tools": functions})
}

/// An output item as the next request's input. Without its id, as nothing is stored on OpenAI's side to
/// refer to, except a web search call, whose input schema requires it; reasoning only with its encrypted
/// content, the only form that can go back.
fn as_input(mut item: Value) -> Option<Value> {
    if item["type"] == "reasoning" && !item["encrypted_content"].is_string() {
        return None;
    }
    if item["type"] != "web_search_call" {
        item.as_object_mut()?.remove("id");
    }
    Some(item)
}

/// Every call needs an output before the next request; the calls a stop or a failure left get one.
fn answer_missing(items: &mut Vec<Value>, why: &str) {
    let answered: HashSet<String> = items
        .iter()
        .filter(|item| item["type"] == "function_call_output")
        .filter_map(|item| item["call_id"].as_str().map(str::to_owned))
        .collect();
    let missing: Vec<Value> = items
        .iter()
        .filter(|item| {
            item["type"] == "function_call" && !item["call_id"].as_str().is_some_and(|id| answered.contains(id))
        })
        .map(|item| json!({"type": "function_call_output", "call_id": item["call_id"], "output": why}))
        .collect();
    items.extend(missing);
}

fn failure(code: ErrorCode, message: &str) -> AgentEvent {
    AgentEvent::Error { code, message: message.to_owned() }
}

fn interrupted(detail: &str) -> AgentEvent {
    failure(
        ErrorCode::AgentFailed,
        &format!("The connection to ChatGPT broke off before the answer was complete.\n{detail}"),
    )
}

/// The sign-in's own errors carry a code as their prefix.
fn token_failure(error: &anyhow::Error) -> AgentEvent {
    let text = format!("{error:#}");
    let (prefix, message) = text.split_once(": ").unwrap_or(("", &text));
    match prefix {
        "NOT_SIGNED_IN" => failure(ErrorCode::NotSignedIn, message),
        "PLAN_UNAVAILABLE" => failure(ErrorCode::PlanUnavailable, message),
        _ if prefix.bytes().all(|c| c.is_ascii_uppercase() || c == b'_') => failure(ErrorCode::AgentFailed, message),
        _ => failure(ErrorCode::AgentFailed, &text),
    }
}

/// A request ChatGPT refused before answering: OpenAI's error object, or `{"detail": …}` from the
/// check in front of it.
fn refused(status: u16, body: &str, request: Option<&str>) -> AgentEvent {
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let error = match &body["error"] {
        error @ Value::Object(_) => error.clone(),
        _ => json!({"message": body["detail"].as_str().unwrap_or_default()}),
    };
    problem(Some(status), &error, request)
}

/// What a refusal means for the user, by OpenAI's documented codes
/// (https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery) and those Codex reads on the same plan.
fn problem(status: Option<u16>, error: &Value, request: Option<&str>) -> AgentEvent {
    let code = error["code"].as_str().unwrap_or_default();
    let message = error["message"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    // A problem in a shape Nuzky doesn't know still says what ChatGPT sent.
    let unknown = error.as_object().filter(|e| code.is_empty() && message.is_empty() && !e.is_empty());
    let sent = unknown.map(|_| error.to_string().chars().take(MAX_SENT_CHARS).collect::<String>());
    let fields = unknown.map(|e| format!(", fields {}", e.keys().map(|key| logged(key)).collect::<Vec<_>>().join(" ")));
    log::warn!(
        "ChatGPT refused a request: status {}, code {}, param {}{}",
        status.map_or_else(|| "none".to_owned(), |status| status.to_string()),
        logged(code),
        logged(error["param"].as_str().unwrap_or_default()),
        fields.unwrap_or_default()
    );
    let (kind, text) = match (code, status) {
        ("subscription_sharing_usage_limit_exceeded" | "usage_limit_reached", _) | (_, Some(429)) => {
            (ErrorCode::UsageLimit, LIMIT)
        }
        ("subscription_sharing_usage_unavailable", _) => {
            (ErrorCode::UsageLimit, "ChatGPT couldn't check your plan's usage just now. Try again in a few minutes.")
        }
        ("subscription_sharing_user_not_eligible" | "usage_not_included", _) => (
            ErrorCode::PlanUnavailable,
            "This ChatGPT account can't use its plan in Nuzky. It takes a plan such as Plus or Pro, in a workspace that allows it.",
        ),
        ("chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context", _) => {
            (ErrorCode::PlanUnavailable, NO_PLAN)
        }
        ("subscription_sharing_invalid_user", _) | (_, Some(401)) => {
            (ErrorCode::NotSignedIn, "ChatGPT didn't accept the sign-in. Sign in again.")
        }
        // Every message sends the whole chat, so once it is too long, no later one gets through either.
        ("context_length_exceeded", _) => (ErrorCode::SessionGone, TOO_LONG),
        ("model_not_found", _) => {
            (ErrorCode::AgentFailed, "ChatGPT doesn't offer this model on your plan. Choose another model.")
        }
        ("server_is_overloaded" | "policy_capacity_unavailable", _) | (_, Some(500..)) => {
            (ErrorCode::AgentFailed, "ChatGPT isn't available just now. Try again in a few minutes.")
        }
        _ if message.is_empty() => (ErrorCode::AgentFailed, "ChatGPT refused the request without saying why."),
        // The panel's title already says ChatGPT stopped, so its own reason comes first.
        _ => (ErrorCode::AgentFailed, ""),
    };
    if kind != ErrorCode::AgentFailed {
        return failure(kind, text);
    }
    let first = if text.is_empty() { message.clone() } else { text.to_owned() };
    let details = [
        (!text.is_empty() && !message.is_empty()).then_some(message.clone()),
        (!code.is_empty()).then(|| format!("Code: {code}")),
        error["param"].as_str().map(|param| format!("Parameter: {param}")),
        sent.map(|sent| format!("ChatGPT sent: {sent}")),
        status.map(|status| format!("HTTP {status}")),
        request.map(|request| format!("Request: {request}")),
    ];
    let details: Vec<String> = details.into_iter().flatten().collect();
    failure(kind, &format!("{first}\n{}", details.join("\n")))
}

/// An identifier of OpenAI's as the log, which a bug report sends, takes it: bare, as the log hides quoted text, and
/// only when it is one, so no text, path or secret gets there this way.
fn logged(value: &str) -> &str {
    let identifier = value.len() <= 64 && value.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.[]-".contains(&c));
    match value {
        "" => "none",
        _ if identifier => value,
        _ => "other",
    }
}

fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

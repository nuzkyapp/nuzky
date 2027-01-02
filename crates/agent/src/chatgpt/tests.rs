use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

struct Server {
    api: String,
    requests: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    fn new(replies: Vec<(u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (recorded, stopping) = (requests.clone(), stop.clone());
        let thread = thread::spawn(move || {
            let mut replies = replies.into_iter();
            while !stopping.load(Ordering::Acquire) {
                let (mut socket, _) = match listener.accept() {
                    Ok(socket) => socket,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("accept: {e}"),
                };
                // macOS hands the listener's non-blocking mode to the accepted socket.
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line, "POST /responses HTTP/1.1\r\n");
                let mut length = None;
                loop {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = Some(value.trim().parse::<usize>().unwrap());
                    }
                }
                let mut body = vec![0; length.expect("request content length")];
                reader.read_exact(&mut body).unwrap();
                recorded.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
                let (status, body) = replies.next().expect("unexpected request");
                let headers = format!(
                    "HTTP/1.1 {status} Test\r\nContent-Type: text/event-stream\r\nx-request-id: req-test\r\nConnection: close\r\n\r\n"
                );
                socket.write_all(headers.as_bytes()).unwrap();
                socket.write_all(body.as_bytes()).unwrap();
            }
        });
        Self { api, requests, stop, thread: Some(thread) }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn sse(events: Vec<Value>) -> (u16, String) {
    (200, events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap())).collect())
}

fn delta(text: &str) -> Value {
    json!({"type": "response.output_text.delta", "delta": text})
}
fn item(value: Value) -> Value {
    json!({"type": "response.output_item.done", "item": value})
}
fn completed() -> Value {
    json!({"type": "response.completed", "response": {"id": "response-1"}})
}
fn user() -> Value {
    json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Cut it"}]})
}
/// The instructions a conversation starts with, for `guide`.
fn instructions(guide: &str) -> Value {
    let text = format!("{SYSTEM}\n\n{HERE} {IN_ORDER}\n\n{guide}");
    json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": text}]})
}
fn message() -> Value {
    json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Cut done"}]})
}
fn answer() -> (u16, String) {
    let mut message = message();
    message["id"] = json!("message-1");
    sse(vec![delta("Cut "), delta("done"), item(message), completed()])
}
fn call() -> Value {
    json!({"id": "item-1", "type": "function_call", "namespace": "nuzky", "name": "cut", "call_id": "call-1", "arguments": "{\"at\":2}"})
}
fn tool_reply() -> Value {
    json!({"content": [{"type": "text", "text": "Edited"}], "isError": false})
}

struct FakeTools {
    calls: mpsc::Sender<(String, Value)>,
    result: Value,
    block: Mutex<Option<Receiver<()>>>,
    ended: AtomicBool,
    fail_end: AtomicBool,
}

impl Tools for FakeTools {
    fn call(&self, name: &str, arguments: Value) -> Value {
        self.calls.send((name.to_owned(), arguments)).unwrap();
        if let Some(release) = self.block.lock().unwrap().take() {
            let _ = release.recv_timeout(Duration::from_secs(10));
        }
        self.result.clone()
    }
    fn end(&self) -> Result<()> {
        self.ended.store(true, Ordering::Release);
        anyhow::ensure!(!self.fail_end.load(Ordering::Acquire), "SAVE_FAILED: the disk is full");
        Ok(())
    }
}

struct Fixture {
    turn: Turn,
    events: Receiver<AgentEvent>,
    calls: Receiver<(String, Value)>,
    run: Arc<FakeTools>,
    history: Arc<Mutex<Vec<Value>>>,
    renew: Arc<Mutex<Vec<bool>>>,
}

impl Fixture {
    fn start(s: &Server, res: Value, err: Option<&'static str>, wait: Option<Receiver<()>>, prior: Vec<Value>) -> Self {
        Self::guided(s, res, err, wait, prior, "Our editing guide")
    }
    fn guided(
        s: &Server,
        res: Value,
        err: Option<&'static str>,
        wait: Option<Receiver<()>>,
        prior: Vec<Value>,
        guide: &str,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let (calls_tx, calls) = mpsc::channel();
        let run = Arc::new(FakeTools {
            calls: calls_tx,
            result: res,
            block: Mutex::new(wait),
            ended: AtomicBool::new(false),
            fail_end: AtomicBool::new(false),
        });
        let history = Arc::new(Mutex::new(prior));
        let renew = Arc::new(Mutex::new(Vec::new()));
        let flags = renew.clone();
        let request = ChatGptRequest {
            api: s.api.clone(),
            model: "test-model".into(),
            effort: None,
            guide: guide.into(),
            prompt: "Cut it".into(),
            tools: json!([{ "name": "cut", "description": "Cut a clip", "_meta": {"nuzky/always": true}, "inputSchema": {
                "$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object",
                "properties": {"at": {"type": "number"}}, "required": ["at"]
            }}, {"name": "reframe", "description": "Reframe", "_meta": {"nuzky/topics": ["reels"]}, "inputSchema": {"type": "object"}}]),
            history: history.clone(),
            run: run.clone(),
            token: Arc::new(move |renew| {
                flags.lock().unwrap().push(renew);
                if let Some(error) = err {
                    anyhow::bail!(error);
                }
                Ok(if renew { "renewed-token" } else { "test-token" }.into())
            }),
        };
        let turn = Turn::chatgpt(request, shown_to(tx)).unwrap();
        Self { turn, events, calls, run, history, renew }
    }
    fn finish(&self) -> Vec<AgentEvent> {
        let events: Vec<_> = std::iter::from_fn(|| match self.events.recv_timeout(Duration::from_secs(3)) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(e) => panic!("turn did not finish: {e}"),
        })
        .collect();
        assert!(!self.turn.running());
        assert!(self.run.ended.load(Ordering::Acquire));
        events
    }
}

fn shown_to(panel: mpsc::Sender<AgentEvent>) -> impl FnMut(AgentEvent) + Send + 'static {
    move |event| {
        if event != AgentEvent::Step {
            panel.send(event).ok();
        }
    }
}

fn text_events() -> Vec<AgentEvent> {
    ["Cut ", "done"]
        .into_iter()
        .map(|text| AgentEvent::Text { text: text.into() })
        .chain([AgentEvent::Done { stopped: false }])
        .collect()
}
fn error(event: &AgentEvent, expected: ErrorCode) -> &str {
    let AgentEvent::Error { code, message } = event else { panic!("expected error, got {event:?}") };
    assert_eq!(*code, expected);
    message
}

#[test]
fn steering_during_tool_follows_its_output_and_stays_in_history() {
    let server = Server::new(vec![sse(vec![item(call()), completed()]), answer()]);
    let (release, blocked) = mpsc::channel();
    let f = Fixture::start(&server, tool_reply(), None, Some(blocked), vec![]);
    f.calls.recv_timeout(Duration::from_secs(3)).unwrap();
    let accepted = f.turn.steer(&"Keep the ending".into());
    let also_accepted = f.turn.steer(&"Keep the sound too".into());
    release.send(()).unwrap();
    let events = f.finish();
    assert!(accepted && also_accepted);
    assert_eq!(events.last(), Some(&AgentEvent::Done { stopped: false }));
    let mut input_call = call();
    input_call.as_object_mut().unwrap().remove("id");
    let input = vec![
        instructions("Our editing guide"),
        user(),
        input_call,
        json!({"type": "function_call_output", "call_id": "call-1", "output": "Edited"}),
        json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Keep the ending"}]}),
        json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Keep the sound too"}]}),
    ];
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["input"], json!([instructions("Our editing guide"), user()]));
    assert_eq!(requests[1]["input"], json!(input));
    let mut kept = input;
    kept.push(message());
    assert_eq!(*f.history.lock().unwrap(), kept);
}

#[test]
fn text_stream_and_request_contract() {
    let server = Server::new(vec![answer()]);
    let f = Fixture::start(&server, tool_reply(), None, None, vec![]);
    assert_eq!(f.finish(), text_events());
    assert_eq!(*f.history.lock().unwrap(), vec![instructions("Our editing guide"), user(), message()]);
    assert_eq!(*f.renew.lock().unwrap(), vec![false]);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let body = &requests[0];
    assert_eq!(body["model"], "test-model");
    assert!(body.get("reasoning").is_none());
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    assert!(body.get("instructions").is_none(), "OpenAI never caches them");
    assert_eq!(body["input"], json!([instructions("Our editing guide"), user()]));
    let tools = &body["tools"];
    assert_eq!(tools.as_array().unwrap().len(), 1, "no web search before ChatGPT asks for it: {tools}");
    assert_eq!(tools[0]["type"], "namespace");
    assert_eq!(tools[0]["name"], "nuzky");
    assert_eq!(
        tools[0]["tools"][0],
        json!({
            "type": "function", "name": "cut", "description": "Cut a clip", "strict": false,
            "parameters": {"type": "object", "properties": {"at": {"type": "number"}}, "required": ["at"]}
        })
    );
    assert_eq!(tools[0]["tools"][1]["name"], "use_tools");
    assert_eq!(tools[0]["tools"].as_array().unwrap().len(), 2);
    let unsupported = "background conversation max_output_tokens max_tool_calls metadata moderation multi_agent prompt \
        prompt_cache_retention safety_identifier temperature top_logprobs top_p truncation user previous_response_id";
    for field in unsupported.split_whitespace() {
        assert!(body.get(field).is_none(), "unsupported field {field}");
    }
}

/// OpenAI's prompt cache holds only what starts a request, so what an earlier request sent never changes: a tool the
/// conversation comes to need and a changed style follow it.
#[test]
fn every_request_begins_with_the_one_before_it() {
    let asks = |id: &str, name: &str, arguments: Value| {
        item(
            json!({"type": "function_call", "namespace": "nuzky", "name": name, "call_id": id, "arguments": arguments.to_string()}),
        )
    };
    let server = Server::new(vec![
        sse(vec![asks("call-1", "get_guide", json!({"topics": ["reels"]})), completed()]),
        sse(vec![asks("call-2", "use_tools", json!({"names": ["web_search"]})), completed()]),
        answer(),
        answer(),
    ]);
    let first = Fixture::start(&server, tool_reply(), None, None, vec![]);
    assert_eq!(first.finish().last(), Some(&AgentEvent::Done { stopped: false }));
    let said = first.history.lock().unwrap().clone();
    let second = Fixture::guided(&server, tool_reply(), None, None, said, "A new style");
    assert_eq!(second.finish(), text_events());
    let requests = server.requests.lock().unwrap();
    let input = |i: usize| requests[i]["input"].as_array().unwrap();
    for i in 1..4 {
        assert_eq!(input(i)[..input(i - 1).len()], input(i - 1)[..], "request {i}");
        assert_eq!(requests[i]["tools"][0], requests[0]["tools"][0], "request {i}");
    }
    let added = &input(1)[input(1).len() - 2];
    assert_eq!(input(1).last().unwrap()["type"], "function_call_output", "the cache reaches up to it");
    assert_eq!((&added["type"], &added["role"]), (&json!("additional_tools"), &json!("developer")));
    assert_eq!(added["tools"][0]["name"], "nuzky");
    assert_eq!(added["tools"][0]["tools"][0]["name"], "reframe");
    assert_eq!(added["tools"][0]["tools"].as_array().unwrap().len(), 1);
    let searches = |i: usize| requests[i]["tools"][1]["type"] == "web_search";
    assert_eq!([0, 1, 2, 3].map(searches), [false, false, true, true]);
    let changed = &input(3)[input(3).len() - 2];
    let text = changed["content"][0]["text"].as_str().unwrap();
    assert!(changed["role"] == "developer" && text.starts_with(CHANGED) && text.ends_with("A new style"), "{text}");
}

#[test]
fn tools_reasoning_images_and_failures_round_trip() {
    let reasoning = json!({"type": "reasoning", "summary": [], "encrypted_content": "encrypted"});
    let image = json!({"content": [{"type": "text", "text": "Frame"}, {"type": "image", "mimeType": "image/png", "data": "aGVsbG8="}], "isError": false});
    let image_output = json!([{"type": "input_text", "text": "Frame"}, {"type": "input_image", "image_url": "data:image/png;base64,aGVsbG8="}]);
    let failed = json!({"content": [{"type": "text", "text": "Cannot cut"}], "isError": true});
    for (result, output, status) in [
        (tool_reply(), json!("Edited"), ToolStatus::Done),
        (image, image_output, ToolStatus::Done),
        (failed, json!("Cannot cut"), ToolStatus::Failed),
    ] {
        let mut wire_reasoning = reasoning.clone();
        wire_reasoning["id"] = json!("reasoning-1");
        let server = Server::new(vec![sse(vec![item(wire_reasoning), item(call()), completed()]), answer()]);
        let f = Fixture::start(&server, result, None, None, vec![]);
        let running = AgentEvent::Tool {
            id: "call-1".into(),
            name: "cut".into(),
            status: ToolStatus::Running,
            input: Some(json!({"at": 2})),
        };
        let done = AgentEvent::Tool { id: "call-1".into(), name: "cut".into(), status, input: None };
        let mut expected = vec![running, done];
        expected.extend(text_events());
        assert_eq!(f.finish(), expected);
        assert_eq!(f.calls.try_iter().collect::<Vec<_>>(), vec![("cut".into(), json!({"at": 2}))]);
        let mut input_call = call();
        input_call.as_object_mut().unwrap().remove("id");
        let result = json!({"type": "function_call_output", "call_id": "call-1", "output": output});
        let input = vec![instructions("Our editing guide"), user(), reasoning.clone(), input_call, result];
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1]["input"], json!(input));
        let mut kept = input;
        kept.push(message());
        assert_eq!(*f.history.lock().unwrap(), kept);
    }
}

#[test]
fn another_hosted_tool_ends_the_turn() {
    for kind in ["image_generation_call", "code_interpreter_call"] {
        let server = Server::new(vec![sse(vec![
            item(json!({"type": kind, "id": "hosted-1", "status": "completed"})),
            completed(),
        ])]);
        let f = Fixture::start(&server, tool_reply(), None, None, vec![]);
        let events = f.finish();
        assert_eq!(events.len(), 1, "{events:?}");
        assert!(error(&events[0], ErrorCode::AgentFailed).contains(kind));
        assert_eq!(server.requests.lock().unwrap().len(), 1);
    }
}

#[test]
fn the_log_takes_only_openais_identifiers() {
    for (value, kept) in [
        ("context_length_exceeded", "context_length_exceeded"),
        ("input[3].content", "input[3].content"),
        ("", "none"),
        ("Cut where Jana says hello", "other"),
        ("/Users/jana/Movies/wedding.mov", "other"),
        ("\"input\"", "other"),
    ] {
        assert_eq!(logged(value), kept, "{value}");
    }
}

#[test]
fn incomplete_and_unterminated_streams_fail() {
    let incomplete =
        json!({"type": "response.incomplete", "response": {"incomplete_details": {"reason": "max_output_tokens"}}});
    for terminal in [Some(incomplete), None] {
        let mut events = vec![delta("Partial")];
        events.extend(terminal);
        let server = Server::new(vec![sse(events)]);
        let f = Fixture::start(&server, tool_reply(), None, None, vec![]);
        let events = f.finish();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], AgentEvent::Text { text: "Partial".into() });
        error(&events[1], ErrorCode::AgentFailed);
        assert!(f.history.lock().unwrap().is_empty());
    }
}

#[test]
fn unauthorized_renews_once_and_token_errors_make_no_request() {
    for succeeds in [true, false] {
        let refusal = (401, json!({"error": {"message": "Expired"}}).to_string());
        let server = Server::new(vec![refusal.clone(), if succeeds { answer() } else { refusal }]);
        let f = Fixture::start(&server, tool_reply(), None, None, vec![]);
        let events = f.finish();
        if succeeds {
            assert_eq!(events, text_events());
        } else {
            assert_eq!(events.len(), 1);
            error(&events[0], ErrorCode::NotSignedIn);
            assert!(f.history.lock().unwrap().is_empty());
        }
        assert_eq!(*f.renew.lock().unwrap(), vec![false, true]);
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
    }
    for (problem, code) in [
        ("NOT_SIGNED_IN: Sign in again", ErrorCode::NotSignedIn),
        ("PLAN_UNAVAILABLE: Enable your plan", ErrorCode::PlanUnavailable),
    ] {
        let server = Server::new(vec![]);
        let f = Fixture::start(&server, tool_reply(), Some(problem), None, vec![]);
        let events = f.finish();
        assert_eq!(events.len(), 1);
        assert_eq!(error(&events[0], code), problem.split_once(": ").unwrap().1);
        assert_eq!(*f.renew.lock().unwrap(), vec![false]);
        assert!(server.requests.lock().unwrap().is_empty());
    }
}

#[test]
fn stop_during_tool_ends_promptly_and_answers_pending_call() {
    let server = Server::new(vec![sse(vec![item(call()), completed()])]);
    let (release, blocked) = mpsc::channel();
    let f = Fixture::start(&server, tool_reply(), None, Some(blocked), vec![]);
    assert_eq!(f.calls.recv_timeout(Duration::from_secs(3)).unwrap(), ("cut".into(), json!({"at": 2})));
    let running = f.events.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(running, AgentEvent::Tool { status: ToolStatus::Running, input: Some(_), .. }));
    let kept = f.history.lock().unwrap().clone();
    assert_eq!((kept.len(), &kept[3]["call_id"]), (4, &json!("call-1")), "kept before the tool runs");
    assert_eq!(kept[3]["output"], CUT_OFF);
    f.turn.stop();
    assert_eq!(f.events.recv_timeout(Duration::from_secs(1)).unwrap(), AgentEvent::Done { stopped: true });
    assert!(f.run.ended.load(Ordering::Acquire));
    assert!(!f.turn.running());
    assert!(!f.turn.steer(&"Too late".into()));
    assert!(f.turn.inbox.lock().unwrap().is_none());
    let history = f.history.lock().unwrap();
    assert_eq!(history.len(), 4);
    assert_eq!(history[3]["type"], "function_call_output");
    assert_eq!(history[3]["call_id"], "call-1");
    assert_eq!(history[3]["output"], STOPPED, "the user stopped it, so it does not go on by itself");
    release.send(()).unwrap();
    assert!(matches!(f.events.recv_timeout(Duration::from_secs(1)), Err(RecvTimeoutError::Disconnected)));
}

#[test]
fn a_run_that_cannot_be_kept_ends_the_turn_with_an_error() {
    let server = Server::new(vec![sse(vec![item(call()), completed()]), answer()]);
    let (release, blocked) = mpsc::channel();
    let f = Fixture::start(&server, tool_reply(), None, Some(blocked), vec![]);
    f.calls.recv_timeout(Duration::from_secs(3)).unwrap();
    f.run.fail_end.store(true, Ordering::Release);
    release.send(()).unwrap();
    let events = f.finish();
    let message = error(events.last().unwrap(), ErrorCode::AgentFailed);
    assert!(
        message.starts_with("Nuzky couldn't finish ChatGPT's edits") && message.contains("SAVE_FAILED"),
        "{message}"
    );
}

#[test]
fn stop_while_the_token_renews_sends_nothing() {
    let server = Server::new(vec![]);
    let (tx, events) = mpsc::channel();
    let run = Arc::new(FakeTools {
        calls: mpsc::channel().0,
        result: tool_reply(),
        block: Mutex::default(),
        ended: AtomicBool::new(false),
        fail_end: AtomicBool::new(false),
    });
    let request = ChatGptRequest {
        api: server.api.clone(),
        model: "test-model".into(),
        effort: None,
        guide: String::new(),
        prompt: "Cut it".into(),
        tools: json!([]),
        history: Arc::default(),
        run: run.clone(),
        // A renewal stuck on a slow network.
        token: Arc::new(|_| {
            thread::sleep(Duration::from_secs(2));
            Ok("late-token".into())
        }),
    };
    let turn = Turn::chatgpt(request, shown_to(tx)).unwrap();
    thread::sleep(Duration::from_millis(100));
    turn.stop();
    assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), AgentEvent::Done { stopped: true });
    assert!(run.ended.load(Ordering::Acquire));
    thread::sleep(Duration::from_secs(2));
    assert!(server.requests.lock().unwrap().is_empty());
}

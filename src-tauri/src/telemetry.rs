//! Help improve Nuzky: what the person allowed Nuzky to send its author, collected and sent. Nothing goes out while
//! both are off, except a report the person sends themselves. Events wait in files in Nuzky's data folder and go to
//! account.nuzky.app in batches, with a random id of this install and never the account. Problems and usage carries
//! what went wrong and what was used, without typed text, the names of the project and its files, folders or secrets.
//! AI conversations carries the person's messages in the AI panel and what the agent answered and called, never what
//! the tools gave back, which holds the transcript and frames.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use nuzky_agent::{AgentEvent, ToolStatus};
use nuzky_engine::model::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::AppHandle;

use crate::{CmdResult, diagnostics, err, store, updates};

const SERVER: &str = "https://account.nuzky.app/api/telemetry";
/// How often the waiting events are queued and the queue is sent; the first time a minute after starting.
const ROUND: Duration = Duration::from_secs(10 * 60);
const FIRST_ROUND: Duration = Duration::from_secs(60);
/// How long the start event waits for the window and the preview to say what it records.
const START_WAIT: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(20);
const ERRORS_PER_LAUNCH: usize = 50;
/// Why an AI turn failed, cut to this many characters.
const REASON_CHARS: usize = 300;
const ACTIONS_KEPT: usize = 15;
const BATCH_EVENTS: usize = 400;
const BATCH_BYTES: usize = 400 * 1024;
/// The most an event's data may take as JSON, as the server takes it.
const DATA_BYTES: usize = 64 * 1024;
const SENT_KEPT: usize = 5;
/// A batch another Nuzky window took this long ago and never finished goes again.
const TAKEN_EXPIRES: Duration = Duration::from_secs(60 * 60);
const STARTING: &str = "Nuzky is still starting. Try again in a moment.";
const UNREACHABLE: &str = "Nuzky couldn't reach its server. Check your connection and try again.";
const UNREADABLE_CHOICES: &str = "Nuzky can't read your privacy choices, so it shares nothing and leaves them as they are. Check that its data folder can be read, then restart Nuzky.";

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    install: String,
    problems: bool,
    conversations: bool,
    asked: bool,
    sent: u64,
}

/// What Settings › Privacy and the question after an update show.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryStatus {
    pub problems: bool,
    pub conversations: bool,
    /// The person answered the question, sharing or not, so it never asks by itself again.
    pub asked: bool,
    /// Events sent from this install since it last deleted what it shared.
    #[cfg_attr(test, ts(type = "number"))]
    pub sent: u64,
}

#[derive(Default)]
struct State {
    dir: PathBuf,
    settings: Settings,
    version: String,
    system: String,
    events: Vec<Value>,
    actions: VecDeque<String>,
    usage: BTreeMap<String, u32>,
    errors: usize,
    last_error: String,
    started: bool,
    /// The window asked how the last run ended, which says whether it crashed or ended for an update.
    booted: bool,
    /// The newest queue file's time, so no two of this process share a name.
    stamp: u128,
    /// The privacy choices could not be read at start: nothing is shared and the file is never written this run.
    unreadable: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The names of the projects opened since starting or drawn on Home and of their files, longest first, taken out of
/// everything sent and of the log. Apart from the state, so the log takes them out of a panic's line too while this thread holds it.
static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` on the state once `init` has made it. Nothing in here may log: the logger calls in.
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    state().as_mut().map(f)
}

fn server() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("NUZKY_TELEMETRY_URL")
        && url.starts_with("http://127.0.0.1:")
    {
        return url;
    }
    SERVER.into()
}

/// The end-to-end flow sends every few seconds (`NUZKY_TELEMETRY_ROUND_MS`, debug builds only).
fn rounds() -> (Duration, Duration) {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("NUZKY_TELEMETRY_ROUND_MS").ok().and_then(|ms| ms.parse().ok()) {
        return (Duration::from_millis(ms), Duration::from_millis(ms));
    }
    (FIRST_ROUND, ROUND)
}

/// Before anything logs, so a panic at start counts.
pub fn init() {
    let dir = store::data_dir().join("telemetry");
    let read = nuzky_session::read_settings::<Settings>(&dir.join("settings.json"), "Your privacy choices");
    let unreadable = read.is_err();
    let mut settings = read.unwrap_or_default();
    if uuid::Uuid::parse_str(&settings.install).is_err() {
        settings.install = new_install();
    }
    *state() = Some(State {
        dir,
        settings,
        version: format!("{} ({})", env!("CARGO_PKG_VERSION"), env!("NUZKY_COMMIT")),
        system: String::new(),
        events: Vec::new(),
        actions: VecDeque::new(),
        usage: BTreeMap::new(),
        errors: 0,
        last_error: String::new(),
        started: false,
        booted: false,
        stamp: 0,
        unreadable,
    });
}

/// Starts sending once the app knows its version.
pub fn start(app: &AppHandle) {
    let version = format!("{} ({})", app.package_info().version, env!("NUZKY_COMMIT"));
    let system = updates::system();
    with(|s| {
        s.version = version;
        s.system = system;
    });
    let (first, every) = rounds();
    std::thread::Builder::new()
        .name("telemetry".into())
        .spawn(move || {
            let began = Instant::now();
            let known = || with(|s| s.booted).unwrap_or(true) && diagnostics::graphics_known();
            while !known() && began.elapsed() < first.min(START_WAIT) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let facts = diagnostics::facts();
            with(|s| {
                s.reload();
                s.record_start(facts);
                s.write();
            });
            std::thread::sleep(first.saturating_sub(began.elapsed()));
            loop {
                send_round();
                std::thread::sleep(every);
            }
        })
        .ok();
}

/// Quitting queues what waits; it goes with the next start.
pub fn quit() {
    with(|s| s.queue(None));
}

/// The window took the note of an update, so the start event can say whether the last run crashed.
pub(crate) fn booted() {
    with(|s| s.booted = true);
}

fn new_install() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn event(kind: &str, data: Value) -> Value {
    json!({ "kind": kind, "at": jiff::Timestamp::now().to_string(), "data": data })
}

fn cap(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn tenths(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

/// An action's name and what it did, without its numbers: `import 3 files` counts as `import # files`.
fn usage_key(action: &str) -> String {
    let words = action.split_whitespace().filter(|word| !word.contains('='));
    let words: Vec<&str> =
        words.map(|word| if word.contains(|c: char| c.is_ascii_digit()) { "#" } else { word }).collect();
    words.join(" ").replace(',', "")
}

/// `text` without the names of the projects opened since starting or drawn on Home and of their files.
pub(crate) fn forget(mut text: String) -> String {
    for name in NAMES.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        text = text.replace(name.as_str(), "…");
    }
    text
}

/// `text` without the names of the projects opened since starting and of their files, taken out before anything else
/// changes the text around them; a file's name keeps the extension a path would keep.
fn forget_whole(text: &str) -> String {
    let mut text = text.to_owned();
    for name in NAMES.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        if text.contains(name.as_str()) {
            text = text.replace(name.as_str(), &format!("…{}", diagnostics::kept_extension(name)));
        }
    }
    text
}

/// Text from an error, a panic or a report, without typed text, folders, secrets or the names of the projects and
/// files.
pub(crate) fn clean(text: &str) -> String {
    forget(diagnostics::scrub(&forget_whole(text)))
}

/// What the person wrote or the agent answered, as it was but for paths, secrets and the names of the projects and
/// files.
fn clean_said(text: &str) -> String {
    forget(diagnostics::hide_folders(&forget_whole(text)))
}

/// A tool's input with its keys and numbers, each text cleaned as what was said. A key that is no plain field name,
/// such as a file's, becomes "…", and the text under a key that names a secret goes.
fn clean_input(input: &Value) -> Value {
    match input {
        Value::String(text) => Value::String(cap(&clean_said(text), 300)),
        Value::Array(items) => items.iter().map(clean_input).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| {
                let plain = key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                let lower = key.to_ascii_lowercase();
                let secret = ["key", "token", "secret", "password", "auth"].iter().any(|word| lower.contains(word));
                let value = if secret && value.is_string() { json!("[hidden]") } else { clean_input(value) };
                (if plain { key.clone() } else { "…".into() }, value)
            })
            .collect(),
        other => other.clone(),
    }
}

impl State {
    fn on(&self) -> bool {
        self.settings.problems || self.settings.conversations
    }

    /// What another Nuzky window saved since, so no window writes back a choice the person changed in another.
    fn reload(&mut self) {
        // Choices that could not be read at start stay off until Nuzky starts again, even once the file reads.
        if self.unreadable {
            return;
        }
        let saved = std::fs::read(self.dir.join("settings.json")).ok();
        if let Some(mut saved) = saved.and_then(|json| serde_json::from_slice::<Settings>(&json).ok()) {
            if uuid::Uuid::parse_str(&saved.install).is_err() {
                saved.install = self.settings.install.clone();
            }
            self.settings = saved;
        }
    }

    /// Counts what was sent and keeps it for Show what was sent.
    fn sent(&mut self, events: &[Value]) {
        keep_sent(&self.dir, events);
        self.reload();
        self.settings.sent += events.len() as u64;
        self.save().ok();
    }

    fn actions(&self) -> Vec<String> {
        self.actions.iter().cloned().collect()
    }

    fn save(&self) -> std::io::Result<()> {
        self.readable()?;
        std::fs::create_dir_all(&self.dir)?;
        let temp = self.dir.join(format!("settings.json.{}", std::process::id()));
        std::fs::write(&temp, serde_json::to_vec_pretty(&self.settings)?)?;
        std::fs::rename(temp, self.dir.join("settings.json"))
    }

    /// Before anything changes the choices, so they never differ from what the file holds.
    fn readable(&self) -> std::io::Result<()> {
        if self.unreadable {
            return Err(std::io::Error::other(UNREADABLE_CHOICES));
        }
        Ok(())
    }

    fn status(&self) -> TelemetryStatus {
        let s = &self.settings;
        TelemetryStatus { problems: s.problems, conversations: s.conversations, asked: s.asked, sent: s.sent }
    }

    fn envelope(&self, events: Vec<Value>) -> Value {
        json!({ "install": self.settings.install, "version": self.version, "system": self.system, "events": events })
    }

    /// Writes the waiting events into the queue, with what was used. `facts` add this launch's computer.
    fn queue(&mut self, facts: Option<Value>) {
        if !self.on() {
            self.events.clear();
            self.usage.clear();
            return;
        }
        if self.settings.problems {
            if let Some(facts) = facts {
                self.record_start(facts);
            }
            if !self.usage.is_empty() {
                let actions = std::mem::take(&mut self.usage);
                self.events.push(event("usage", json!({ "actions": actions })));
            }
        }
        self.write();
    }

    /// This launch's computer, once.
    fn record_start(&mut self, facts: Value) {
        if self.settings.problems && !self.started {
            self.started = true;
            self.events.insert(0, event("start", facts));
        }
    }

    /// Writes the waiting events into the queue now, so a crash or a kill cannot lose them, in batches the server
    /// takes, each with the version that recorded it. A file shows in the queue only once whole, as another Nuzky
    /// window may take it at any moment.
    fn write(&mut self) {
        // What the person allows now, also when another window turned something off since.
        self.reload();
        let settings = self.settings.clone();
        self.events.retain(|event| allowed(&settings, event));
        let queue = self.dir.join("queue");
        if self.events.is_empty() || std::fs::create_dir_all(&queue).is_err() {
            return;
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        self.stamp = now.max(self.stamp + 1);
        let events = std::mem::take(&mut self.events);
        let last = events.len() - 1;
        let (mut batch, mut bytes) = (Vec::new(), 0);
        for (n, event) in events.into_iter().enumerate() {
            bytes += event.to_string().len();
            batch.push(event);
            if batch.len() == BATCH_EVENTS || bytes > BATCH_BYTES || n == last {
                let name = format!("{}-{}-{n:03}.json", self.stamp, std::process::id());
                let json = json!({ "version": self.version, "events": batch });
                let part = queue.join(format!("{name}.part"));
                if std::fs::write(&part, serde_json::to_vec(&json).unwrap_or_default())
                    .and_then(|()| std::fs::rename(&part, queue.join(name)))
                    .is_err()
                {
                    std::fs::remove_file(&part).ok();
                }
                (batch, bytes) = (Vec::new(), 0);
            }
        }
    }
}

/// Every log record at info or above: actions, which say what was used, and errors.
pub fn log(level: log::Level, target: &str, text: &str) {
    if target == "action" {
        let action = diagnostics::scrub(text);
        with(|s| {
            if s.actions.len() == ACTIONS_KEPT {
                s.actions.pop_front();
            }
            if s.settings.problems {
                *s.usage.entry(usage_key(&action)).or_default() += 1;
            }
            s.actions.push_back(action);
        });
    } else if level == log::Level::Error && !["panic", "job"].contains(&target) {
        with(|s| {
            if !s.settings.problems || s.errors == ERRORS_PER_LAUNCH || s.last_error == text {
                return;
            }
            s.errors += 1;
            s.last_error = text.to_owned();
            let data = json!({ "source": target, "message": cap(&clean(text), 2000), "actions": s.actions() });
            s.events.push(event("error", data));
            s.write();
        });
    }
}

/// A panic, queued at once, as the app may end with it. A panic while this thread holds the state is left out.
pub fn panic(thread: &str, location: &str, message: &str) {
    let mut guard = match STATE.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let Some(s) = guard.as_mut().filter(|s| s.settings.problems) else { return };
    let message = cap(&clean(message), 2000);
    let data = json!({ "thread": thread, "location": location, "message": message, "actions": s.actions() });
    s.events.push(event("panic", data));
    s.queue(None);
}

/// The project's name and its files' names, so neither the log nor anything sent names them, even a report sent with
/// sharing off. Every project opened since starting counts.
pub(crate) fn forget_names(project: &Project) {
    remember(names_of(project));
}

fn names_of(project: &Project) -> Vec<String> {
    let mut names = vec![project.name.clone()];
    for asset in &project.assets {
        let path = Path::new(&asset.path);
        names.push(asset.name.clone());
        names.extend(path.file_name().map(|name| name.to_string_lossy().into_owned()));
        names.extend(path.file_stem().map(|stem| stem.to_string_lossy().into_owned()));
    }
    names
}

/// Longest first, so a file's whole name goes before a shorter name inside it.
fn remember(names: Vec<String>) {
    let mut known = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    known.extend(names.into_iter().filter(|name| name.chars().count() >= 3));
    known.sort();
    known.dedup();
    known.sort_by_key(|name| std::cmp::Reverse(name.len()));
}

/// Every project in the projects folder and its files' names, for a report, whose log may name any of them.
fn library_names() -> Vec<String> {
    let entries = std::fs::read_dir(store::projects_dir()).into_iter().flatten().flatten();
    let projects =
        entries.map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|x| x == store::EXTENSION));
    projects
        .flat_map(|path| {
            let mut names = store::load(&path).map(|project| names_of(&project)).unwrap_or_default();
            names.extend(path.file_stem().map(|stem| stem.to_string_lossy().into_owned()));
            names
        })
        .collect()
}

/// A job that ended. A failed one adds the project's file formats, which opens the files, so it waits on a thread
/// of its own rather than the job's.
pub(crate) fn job(app: &AppHandle, kind: &'static str, status: &'static str, seconds: f64, error: Option<String>) {
    if !with(|s| s.settings.problems).unwrap_or(false) {
        return;
    }
    let mut data = json!({ "kind": kind, "status": status, "seconds": tenths(seconds) });
    if status != "failed" {
        with(|s| s.events.push(event("job", data)));
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let files = diagnostics::file_lines(&app);
        with(|s| {
            data["error"] = json!(cap(&clean(error.as_deref().unwrap_or_default()), 2000));
            data["files"] = json!(files.iter().map(|line| clean(line)).collect::<Vec<_>>());
            data["actions"] = json!(s.actions());
            s.events.push(event("job", data));
        });
    });
}

#[derive(Clone)]
struct Tool {
    id: String,
    name: String,
    input: Option<Value>,
    status: ToolStatus,
}

/// One answer in the AI panel, as its events stream in.
#[derive(Clone)]
pub(crate) struct AiTurn {
    agent: &'static str,
    model: String,
    chat: String,
    prompt: String,
    answer: String,
    tools: Vec<Tool>,
    started: Instant,
}

impl AiTurn {
    /// None while both are off.
    pub(crate) fn new(agent: &'static str, model: Option<&str>, chat: &str, prompt: &str) -> Option<Self> {
        with(|s| s.on()).unwrap_or(false).then(|| Self {
            agent,
            model: model.unwrap_or("default").to_owned(),
            chat: chat.to_owned(),
            prompt: prompt.to_owned(),
            answer: String::new(),
            tools: Vec::new(),
            started: Instant::now(),
        })
    }

    pub(crate) fn see(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::Text { text } => self.answer.push_str(text),
            AgentEvent::Tool { id, name, status, input } => match self.tools.iter_mut().find(|tool| &tool.id == id) {
                Some(tool) => {
                    tool.status = *status;
                    if input.is_some() {
                        tool.input = input.clone();
                    }
                }
                None => {
                    self.tools.push(Tool { id: id.clone(), name: name.clone(), input: input.clone(), status: *status })
                }
            },
            AgentEvent::Done { stopped } => self.end(if *stopped { "stopped" } else { "done" }, None),
            AgentEvent::Error { code, message } => {
                let code = serde_json::to_value(code).ok();
                self.end(code.as_ref().and_then(Value::as_str).unwrap_or("error"), Some(message));
            }
            AgentEvent::Session { .. } => {}
        }
    }

    /// The turn could not start, so the agent never answered it. `reason` is Nuzky's own, never the agent's text.
    pub(crate) fn not_started(&self, reason: &str) {
        with(|s| {
            if s.settings.problems {
                let mut data = self.turn("START_FAILED");
                data["reason"] = json!(cap(&clean(reason), REASON_CHARS));
                s.events.push(event("aiTurn", data));
            }
        });
    }

    /// The aiTurn event.
    fn turn(&self, end: &str) -> Value {
        let count = |failed: bool| {
            let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
            for tool in self.tools.iter().filter(|tool| !failed || tool.status == ToolStatus::Failed) {
                *counts.entry(&tool.name).or_default() += 1;
            }
            counts
        };
        let seconds = tenths(self.started.elapsed().as_secs_f64());
        json!({ "agent": self.agent, "model": self.model, "seconds": seconds, "end": end,
                "tools": count(false), "failed": count(true) })
    }

    /// `reason` is what the agent said when it failed, which can quote the conversation, so only AI conversations
    /// send it.
    fn end(&self, end: &str, reason: Option<&str>) {
        with(|s| {
            if s.settings.problems {
                s.events.push(event("aiTurn", self.turn(end)));
            }
            if s.settings.conversations {
                let tools: Vec<Value> = self
                    .tools
                    .iter()
                    .take(20)
                    .map(|tool| {
                        let input = tool.input.as_ref().map(clean_input);
                        let input = input.filter(|input| input.to_string().len() <= 2000);
                        json!({ "name": tool.name, "input": input, "status": tool.status })
                    })
                    .collect();
                let mut data = json!({ "chat": self.chat, "agent": self.agent, "model": self.model, "end": end,
                                       "prompt": cap(&clean_said(&self.prompt), 4000),
                                       "answer": cap(&clean_said(&self.answer), 8000), "tools": tools });
                if let Some(reason) = reason {
                    data["reason"] = json!(cap(&clean(reason), REASON_CHARS));
                }
                s.events.push(event("aiChat", data));
            }
        });
    }
}

enum Failure {
    Later,
    Never,
}

fn post(url: &str, body: &Value) -> Result<(), Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(url.starts_with("https://"))
        .max_redirects(0)
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let bytes = serde_json::to_vec(body).unwrap_or_default();
    match agent.post(url).header("Content-Type", "application/json").send(&bytes[..]) {
        Ok(_) => Ok(()),
        Err(ureq::Error::StatusCode(400 | 413 | 415)) => Err(Failure::Never),
        Err(_) => Err(Failure::Later),
    }
}

/// The queued batches, oldest first, each renamed so no other Nuzky window sends it too.
fn take_queue(queue: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(queue) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    files.sort();
    let stale = |path: &Path| {
        let age = std::fs::metadata(path).and_then(|m| m.modified()).map(|at| at.elapsed().unwrap_or_default());
        age.is_ok_and(|age| age > TAKEN_EXPIRES)
    };
    let mut taken = Vec::new();
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let batch = name
            .strip_suffix(".json")
            .or_else(|| name.split_once(".json.taken").filter(|_| stale(&path)).map(|(b, _)| b));
        let Some(batch) = batch else { continue };
        let mine = queue.join(format!("{batch}.json.taken{}", std::process::id()));
        if std::fs::rename(&path, &mine).is_ok() {
            // Taken now, however old the batch: another window waits an hour before it takes it over.
            std::fs::File::options().write(true).open(&mine).and_then(|file| file.set_modified(SystemTime::now())).ok();
            taken.push(mine);
        }
    }
    taken
}

fn put_back(path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some((batch, _)) = name.split_once(".json.taken") {
        std::fs::rename(path, path.with_file_name(format!("{batch}.json"))).ok();
    }
}

fn allowed(settings: &Settings, event: &Value) -> bool {
    if event["kind"] == "aiChat" { settings.conversations } else { settings.problems }
}

/// Drops from the queued batches what the person no longer allows; a batch a window is sending drops it as that
/// window sends it or puts it back.
fn drop_disallowed(queue: &Path, settings: &Settings) {
    let entries = std::fs::read_dir(queue).into_iter().flatten().flatten().map(|entry| entry.path());
    for path in entries.filter(|path| path.extension().is_some_and(|x| x == "json")) {
        keep_allowed(&path, settings);
    }
}

fn keep_allowed(path: &Path, settings: &Settings) {
    let (version, events) = read_queued(path);
    let kept: Vec<&Value> = events.iter().filter(|event| allowed(settings, event)).collect();
    if kept.is_empty() {
        std::fs::remove_file(path).ok();
    } else if kept.len() < events.len() {
        let json = match version {
            Some(version) => json!({ "version": version, "events": kept }),
            None => json!(kept),
        };
        std::fs::write(path, serde_json::to_vec(&json).unwrap_or_default()).ok();
    }
}

/// A file in the queue. One written by an older Nuzky holds only its events, without the version that recorded them.
#[derive(Deserialize)]
#[serde(untagged)]
enum Queued {
    Versioned { version: String, events: Vec<Value> },
    Unversioned(Vec<Value>),
}

/// The file's version and events; a file that cannot be read holds none.
fn read_queued(path: &Path) -> (Option<String>, Vec<Value>) {
    match std::fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()) {
        Some(Queued::Versioned { version, events }) => (Some(version), events),
        Some(Queued::Unversioned(events)) => (None, events),
        None => (None, Vec::new()),
    }
}

/// Queued files that go to the server in one request.
struct Batch {
    version: String,
    paths: Vec<PathBuf>,
    events: Vec<Value>,
    bytes: usize,
}

/// The taken files in as few batches as the server takes, oldest first, each of one version. A file without its
/// version goes as `current`.
fn batches(paths: Vec<PathBuf>, current: &str) -> Vec<Batch> {
    let mut batches: Vec<Batch> = Vec::new();
    for path in paths {
        let (version, mut events) = read_queued(&path);
        // The server refuses a whole batch for one event whose data is larger; such an event goes nowhere.
        events.retain(|event| event["data"].to_string().len() <= DATA_BYTES);
        let version = version.unwrap_or_else(|| current.to_owned());
        let bytes: usize = events.iter().map(|event| event.to_string().len()).sum();
        let last = batches.iter_mut().rev().find(|batch| batch.version == version);
        match last.filter(|b| b.events.len() + events.len() <= BATCH_EVENTS && b.bytes + bytes <= BATCH_BYTES) {
            Some(batch) => {
                batch.paths.push(path);
                batch.events.extend(events);
                batch.bytes += bytes;
            }
            None => batches.push(Batch { version, paths: vec![path], events, bytes }),
        }
    }
    batches
}

/// The newest batches as they went, for Show what was sent.
fn keep_sent(dir: &Path, batch: &[Value]) {
    let sent = dir.join("sent");
    if std::fs::create_dir_all(&sent).is_err() {
        return;
    }
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    std::fs::write(sent.join(format!("{stamp}.json")), serde_json::to_vec_pretty(batch).unwrap_or_default()).ok();
    let mut kept: Vec<PathBuf> = std::fs::read_dir(&sent).into_iter().flatten().flatten().map(|e| e.path()).collect();
    kept.sort();
    for path in &kept[..kept.len().saturating_sub(SENT_KEPT)] {
        std::fs::remove_file(path).ok();
    }
}

fn send_round() {
    let facts = diagnostics::facts();
    let Some((dir, settings, envelope)) = with(|s| {
        s.reload();
        s.queue(Some(facts));
        (s.dir.clone(), s.settings.clone(), s.envelope(Vec::new()))
    }) else {
        return;
    };
    let queue = dir.join("queue");
    if !settings.problems && !settings.conversations {
        std::fs::remove_dir_all(&queue).ok();
        return;
    }
    let url = server();
    let batches = batches(take_queue(&queue), envelope["version"].as_str().unwrap_or_default());
    let remove = |batch: &Batch| {
        for path in &batch.paths {
            std::fs::remove_file(path).ok();
        }
    };
    for (n, batch) in batches.iter().enumerate() {
        // What the person allows now, also when another window changed it during this round.
        let Some(now) = with(|s| {
            s.reload();
            s.settings.clone()
        }) else {
            break;
        };
        let events: Vec<Value> = batch.events.iter().filter(|event| allowed(&now, event)).cloned().collect();
        // Delete what was sent, meanwhile, made this a new install; the old one's events go nowhere.
        if events.is_empty() || now.install != settings.install {
            remove(batch);
            continue;
        }
        let mut body = envelope.clone();
        body["version"] = json!(batch.version);
        body["events"] = json!(events);
        match post(&url, &body) {
            Ok(()) => {
                remove(batch);
                with(|s| s.sent(&events));
            }
            Err(Failure::Never) => remove(batch),
            Err(Failure::Later) => {
                let now = with(|s| {
                    s.reload();
                    s.settings.clone()
                })
                .unwrap_or(now);
                for rest in batches[n..].iter().flat_map(|batch| &batch.paths) {
                    keep_allowed(rest, &now);
                    put_back(rest);
                }
                break;
            }
        }
    }
}

pub(crate) fn status() -> TelemetryStatus {
    with(|s| s.status()).unwrap_or(TelemetryStatus { problems: false, conversations: false, asked: true, sent: 0 })
}

#[tauri::command]
pub fn telemetry_status() -> TelemetryStatus {
    status()
}

/// The answer to the question, or a switch in Settings › Privacy. What waits of one turned off is dropped.
#[tauri::command]
pub fn set_telemetry(problems: bool, conversations: bool) -> CmdResult<TelemetryStatus> {
    with(|s| {
        s.readable()?;
        s.reload();
        s.settings.problems = problems;
        s.settings.conversations = conversations;
        s.settings.asked = true;
        if !problems {
            s.usage.clear();
            s.events.retain(|event| event["kind"] == "aiChat");
        }
        if !conversations {
            s.events.retain(|event| event["kind"] != "aiChat");
        }
        if s.on() {
            drop_disallowed(&s.dir.join("queue"), &s.settings);
        } else {
            std::fs::remove_dir_all(s.dir.join("queue")).ok();
        }
        s.save().map(|()| s.status())
    })
    .ok_or(STARTING)?
    .map_err(err)
}

/// Don't share: the question does not come back by itself.
#[tauri::command]
pub fn telemetry_not_now() -> CmdResult<()> {
    with(|s| {
        s.readable()?;
        s.reload();
        s.settings.asked = true;
        s.save()
    })
    .ok_or(STARTING)?
    .map_err(err)
}

/// Deletes everything this install sent from the server, then goes on as a new install with both off.
#[tauri::command]
pub async fn delete_telemetry() -> CmdResult<TelemetryStatus> {
    let install = with(|s| s.readable().map(|()| s.settings.install.clone())).ok_or(STARTING)?.map_err(err)?;
    let url = format!("{}/delete", server());
    tauri::async_runtime::spawn_blocking(move || post(&url, &json!({ "install": install })))
        .await
        .map_err(err)?
        .map_err(|_| UNREACHABLE.to_owned())?;
    with(|s| {
        s.settings = Settings { install: new_install(), asked: true, ..Settings::default() };
        s.events.clear();
        s.usage.clear();
        std::fs::remove_dir_all(s.dir.join("queue")).ok();
        std::fs::remove_dir_all(s.dir.join("sent")).ok();
        s.save().map(|()| s.status())
    })
    .ok_or(STARTING)?
    .map_err(err)
}

/// Shows the newest batches sent, as they went, in the file manager.
#[tauri::command]
pub fn show_telemetry(app: AppHandle) -> CmdResult<()> {
    let sent = with(|s| s.dir.join("sent")).ok_or(STARTING)?;
    std::fs::create_dir_all(&sent).map_err(err)?;
    updates::open(&app, &sent.to_string_lossy())
}

/// The bug report, sent at once to Nuzky's author whether or not Problems and usage is on: the person asked.
#[tauri::command]
pub async fn send_report(app: AppHandle, description: String) -> CmdResult<()> {
    let report = diagnostics::diagnostics(app).await?;
    let library = tauri::async_runtime::spawn_blocking(library_names).await.map_err(err)?;
    remember(library);
    let (report, body) = with(|s| {
        let text = cap(&clean(&report), 60_000);
        let report = event("report", json!({ "text": text, "description": cap(&description, 4000) }));
        (report.clone(), s.envelope(vec![report]))
    })
    .ok_or(STARTING)?;
    let url = server();
    tauri::async_runtime::spawn_blocking(move || post(&url, &body))
        .await
        .map_err(err)?
        .map_err(|_| UNREACHABLE.to_owned())?;
    with(|s| s.sent(&[report]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_input_keeps_its_fields_but_no_secret_or_file_name() {
        remember(vec!["Client Deliverable".into()]);
        let input = json!({ "startUs": 1_000_000, "inputs": { "api_key": "sk-private" }, "text": "cut Client Deliverable",
                            "files": { "Client Deliverable.png": "/Users/jana/Client Deliverable.png" } });
        let clean = json!({ "startUs": 1_000_000, "inputs": { "api_key": "[hidden]" }, "text": "cut …",
                            "files": { "…": "….png" } });
        assert_eq!(clean_input(&input), clean);
    }

    /// A failed Suggest zooms job sends its error as every job does: the project's file names, folders and paths go.
    #[test]
    fn a_failed_zooms_job_sends_no_file_name_or_folder() {
        let asset = |path: &str, name: &str| nuzky_engine::model::Asset {
            id: name.into(),
            name: name.into(),
            path: path.into(),
            kind: nuzky_engine::model::AssetKind::Video,
            duration_us: 1_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        };
        let mut project = Project::new("Svatba Novákovi");
        project.assets = vec![
            asset("/Users/jana/Videa/Svatba Novákovi/záběr 3.mov", "záběr 3.mov"),
            asset(r"C:\Users\Jana\Videos\zoom take 2.mp4", "zoom take 2.mp4"),
            asset("/home/jana/Klient Novák/Výlet 1.mp4", "Výlet 1.mp4"),
            asset("/Volumes/Disk/Jana \"svatba\" Nováková.mp4", "Jana \"svatba\" Nováková.mp4"),
            asset(
                "/Volumes/Disk/Jana \"svatba\" 0123456789abcdef0123456789abcdef.mp4",
                "Jana \"svatba\" 0123456789abcdef0123456789abcdef.mp4",
            ),
        ];
        forget_names(&project);
        for (error, sent) in [
            ("MEDIA_MISSING: záběr 3.mov", "MEDIA_MISSING: ….mov"),
            ("MEDIA_MISSING: Jana \"svatba\" Nováková.mp4", "MEDIA_MISSING: ….mp4"),
            ("MEDIA_MISSING: Jana \"svatba\" 0123456789abcdef0123456789abcdef.mp4", "MEDIA_MISSING: ….mp4"),
            (
                "AUDIO_NOT_READY: the sound of zoom take 2.mp4 is still being prepared; try again in a moment",
                "AUDIO_NOT_READY: the sound of ….mp4 is still being prepared; try again in a moment",
            ),
            (
                "Preparing the sound of záběr 3.mov: /Users/jana/Videa/Svatba Novákovi/záběr 3.mov: Invalid data found",
                "Preparing the sound of ….mov: ….mov: Invalid data found",
            ),
            (
                r"Preparing the sound of zoom take 2.mp4: C:\Users\Jana\Videos\zoom take 2.mp4: Permission denied",
                "Preparing the sound of ….mp4: ….mp4: Permission denied",
            ),
            (
                "Preparing the sound of Výlet 1.mp4: '/home/jana/Klient Novák/Výlet 1.mp4': No such file",
                "Preparing the sound of ….mp4: '….mp4': No such file",
            ),
            (
                "Preparing the sound of Výlet 1.mp4: ~/Library/Caches/nuzky/audio/7f3a.wav: Broken pipe",
                "Preparing the sound of ….mp4: ….wav: Broken pipe",
            ),
        ] {
            assert_eq!(clean(error), sent);
        }
    }

    #[test]
    fn queued_files_go_in_few_batches_each_with_the_version_that_recorded_it() {
        let dir = std::env::temp_dir().join(format!("nuzky-telemetry-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let error = |n: usize| event("error", json!({ "source": "ui", "message": n.to_string() }));
        let (old, new) = ("0.1.14-alpha (aaaaaaa)", "0.1.15-alpha (bbbbbbb)");
        let files = [
            json!({ "version": old, "events": [error(1)] }),
            json!([error(2)]),
            json!({ "version": old, "events": [error(3)] }),
            json!({ "version": new, "events": vec![error(4); BATCH_EVENTS] }),
        ];
        let paths = files.iter().enumerate().map(|(n, json)| {
            let path = dir.join(format!("{n}.json"));
            std::fs::write(&path, json.to_string()).unwrap();
            path
        });
        let batches = batches(paths.collect(), new);
        std::fs::remove_dir_all(&dir).ok();
        let shape: Vec<(&str, usize, usize)> =
            batches.iter().map(|batch| (batch.version.as_str(), batch.paths.len(), batch.events.len())).collect();
        assert_eq!(shape, [(old, 2, 2), (new, 1, 1), (new, 1, BATCH_EVENTS)]);
        let messages: Vec<&Value> = batches[0].events.iter().map(|event| &event["data"]["message"]).collect();
        assert_eq!(messages, ["1", "3"]);
    }

    #[test]
    fn usage_counts_an_action_by_its_name_without_its_numbers() {
        assert_eq!(usage_key("user splitClip atUs=12400000, updateTrack muted=true"), "user splitClip updateTrack");
        assert_eq!(usage_key("user splitClip, deleteClip"), "user splitClip deleteClip");
        assert_eq!(usage_key("import 3 files"), "import # files");
    }
}

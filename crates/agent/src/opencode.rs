//! OpenCode as `opencode run --format json`: the command, the config it runs on, and a parser of
//! its events, for OpenCode 1 and 2, which take other flags and another config. The event shapes come from
//! OpenCode 1.18.34 and 2.6.6 run against a scripted provider, as its docs name the events but not their fields.

use crate::discover::{agent_path, finish};
use crate::event::{AgentEvent, ErrorCode, ToolStatus};
use crate::installed::{Step, TurnRequest};
use crate::offer::OFFERED_VAR;
use crate::offered_list;
use crate::turn::SYSTEM;
use crate::user_env::user_command;
use anyhow::Context as _;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

const AGENT: &str = "nuzky-panel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Major {
    One,
    Two,
}

/// Which OpenCode `--version` names. A version that could not be read runs as OpenCode 1, whose flags OpenCode 2
/// refuses before it does anything.
fn major(version: Option<&str>) -> Result<Major, String> {
    match version.and_then(|v| v.split('.').next()?.parse::<u32>().ok()) {
        None | Some(0 | 1) => Ok(Major::One),
        Some(2) => Ok(Major::Two),
        Some(newer) => Err(format!(
            "Nuzky doesn't work with OpenCode {newer} yet. Install OpenCode 2 with \
             npm install -g @opencode/cli@2, or choose another agent."
        )),
    }
}

/// What the model is told when it starts with only the tools every request needs.
const MORE_TOOLS: &str = "You start with the tools every request needs; any other Nuzky tool is yours from the step after \
a topic of the guide or an answer names it, so read the guide's topic before you work on it.";

/// The first OpenCode 1 and 2 checked to take tools a server adds in the middle of a message.
const TAKES_MORE_TOOLS: [(u32, u32, u32); 2] = [(1, 18, 34), (2, 6, 6)];

fn takes_more_tools(version: Option<&str>) -> bool {
    let mut parts = version.unwrap_or_default().split('.').map(|part| part.parse::<u32>().ok());
    let (Some(Some(major)), Some(Some(minor)), Some(Some(patch))) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    TAKES_MORE_TOOLS.iter().any(|first| first.0 == major && (major, minor, patch) >= *first)
}

/// The conversation's list of tools, for an OpenCode that takes more of them as it works.
fn offered(req: &TurnRequest) -> Option<PathBuf> {
    offered_list::list(req).filter(|_| takes_more_tools(req.version.as_deref()))
}

fn system(req: &TurnRequest) -> String {
    if offered(req).is_some() { format!("{SYSTEM} {MORE_TOOLS}") } else { SYSTEM.to_owned() }
}

fn bridge(req: &TurnRequest) -> (Vec<String>, serde_json::Map<String, Value>) {
    let command =
        std::iter::once(req.mcp.command.to_string_lossy().into_owned()).chain(req.mcp.args.iter().cloned()).collect();
    let mut env: serde_json::Map<_, _> = req.mcp.env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    if let Some(file) = offered(req) {
        env.insert(OFFERED_VAR.into(), json!(file));
    }
    (command, env)
}

/// Everything Nuzky grants for the turn. It goes in `OPENCODE_CONFIG_CONTENT`, not in a file, so two windows'
/// turns cannot swap projects, and stands in for the global config, so the user's own `mcp` servers, plugins
/// and rules do not load; their provider sign-in stays in the data folder, which Nuzky does not touch.
fn config(req: &TurnRequest) -> Value {
    let (command, environment) = bridge(req);
    // The last matching rule wins, so every tool but Nuzky's is denied, also built-ins a newer OpenCode adds; a
    // denied tool is not offered to the model at all. OpenCode has no web search of the provider's own: its
    // websearch goes to a search service of its own choosing.
    let permission = json!({"*": "deny", "nuzky_*": "allow"});
    json!({
        "autoupdate": false,
        "share": "disabled",
        "mcp": {"nuzky": {"type": "local", "command": command, "enabled": true, "environment": environment}},
        // In place of OpenCode's own agents, whose prompts are about coding with its shell and files. An agent's
        // rules are read after every config's, ~/.opencode/opencode.json's included, which OpenCode always loads.
        "agent": {AGENT: {"mode": "primary", "prompt": system(req), "permission": permission}},
        "permission": permission,
    })
}

/// The same for OpenCode 2.
fn config_2(req: &TurnRequest) -> Value {
    let (command, mut environment) = bridge(req);
    // OpenCode 2 lets a tool take hours; how long OpenCode 1 does is not documented.
    environment.extend(req.mcp.patient_env().map(|(k, v)| (k, json!(v))));
    let rule = |action: &str, effect: &str| json!({"action": action, "resource": "*", "effect": effect});
    let mut config = own_config_2();
    // Without `codemode: false` the tools would be reachable only from Code Mode's `execute`, which is denied.
    config["mcp"] = json!({"servers": {"nuzky": {
        "type": "local", "command": command, "environment": environment, "codemode": false,
        // Nuzky's bridge starts with `initialize`; probing it for a newer protocol first takes from the 2 s OpenCode
        // waits for it (`Bridge`).
        "protocol": "legacy",
    }}});
    // The last matching rule wins, and a wholly denied tool is not offered to the model. Only Nuzky's own agent may
    // call Nuzky's tools, and it is not the default one, which a conversation of the user's own would run as.
    config["agents"] = json!({AGENT: {
        "mode": "primary", "system": system(req), "permissions": [rule("*", "deny"), rule("nuzky_*", "allow")],
    }});
    config
}

/// What OpenCode 2 runs on besides the turn's own agent and tools, also when it only lists its models.
fn own_config_2() -> Value {
    json!({
        "update": "disable",
        "share": "disabled",
        "snapshots": false,
        // Every server of OpenCode 2, the private one of a turn too, runs the prompts and shell commands the user
        // scheduled in any project once they are due.
        "automations": false,
        "permissions": [{"action": "*", "resource": "*", "effect": "deny"}],
        "policies": [
            {"action": "mcp.use", "resource": "*", "effect": "deny"},
            {"action": "mcp.use", "resource": "nuzky", "effect": "allow"},
            {"action": "skill.use", "resource": "*", "effect": "deny"},
            {"action": "plugin.use", "resource": "*", "effect": "deny"},
            {"action": "websearch.use", "resource": "*", "effect": "deny"},
        ],
        // OpenCode's own parts that read instruction files and skills, a second line behind the folders below.
        "plugins": [
            "-opencode.config.instruction",
            "-opencode.config.skill",
            "-opencode.config.compatibility",
            "-opencode.skill",
            "-opencode.mcp.skill",
            "-opencode.home-memory",
        ],
    })
}

/// Where the panel's folder is inside the user's home, as on Windows, OpenCode 1 looks for `.opencode` in every folder
/// above it and runs the plugins of the one in the home, whatever its settings say. It looks no further than a
/// repository, so there the folder becomes an empty one.
fn stop_at(cwd: &Path) -> std::io::Result<()> {
    // Windows may name the temp folder by its short form, `C:\Users\RUNNER~1\…`.
    let home = std::env::home_dir().and_then(|home| dunce::canonicalize(home).ok());
    if !home.is_some_and(|home| dunce::canonicalize(cwd).is_ok_and(|cwd| cwd.starts_with(home))) {
        return Ok(());
    }
    let git = cwd.join(".git");
    std::fs::create_dir_all(git.join("objects"))?;
    std::fs::create_dir_all(git.join("refs"))?;
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n")
}

/// Keeps the user's own config, instruction files, skills, agents and plugins out, for a turn and for the list of
/// models alike. Their sign-in stays.
fn isolate(c: &mut Command, cwd: &Path, major: Major) {
    // OPENCODE_FLAGS turns experiments on over any config.
    for own in
        ["OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR", "OPENCODE_CONFIG_CONTENT", "OPENCODE_PERMISSION", "OPENCODE_FLAGS"]
    {
        c.env_remove(own);
    }
    // The global config, its AGENTS.md and its plugins stay behind this private folder.
    c.env("XDG_CONFIG_HOME", cwd);
    // OpenCode 1 takes its project from PWD, not from its working folder, so Nuzky started from a terminal in a
    // project would load that project's AGENTS.md and opencode.json.
    c.env("PWD", cwd);
    c.env("OPENCODE_DISABLE_PROJECT_CONFIG", "true");
    // OpenCode always loads ~/.opencode/opencode.json, whose instructions it reads into the prompt and whose MCP
    // servers it starts. This moves only OpenCode's own home: its data folder with the sign-in, and the home other
    // programs such as the AWS SDK read their credentials from, stay. A test hook of OpenCode's, so the agent's own
    // permission still holds should a newer one drop it.
    c.env("OPENCODE_TEST_HOME", cwd);
    c.env("OPENCODE_DISABLE_AUTOUPDATE", "true");
    c.env("OPENCODE_DISABLE_CLAUDE_CODE", "true");
    // Skills in ~/.agents/skills, which the global config folder does not cover.
    c.env("OPENCODE_DISABLE_EXTERNAL_SKILLS", "true");
    if major == Major::Two {
        c.env("OPENCODE_CONFIG_CONTENT", own_config_2().to_string());
    }
}

/// The conversation to name to OpenCode. OpenCode 2 also starts a new one under the id it is given, so a turn stopped
/// before OpenCode said anything goes on with it; OpenCode 1 picks its own.
fn session(req: &TurnRequest) -> Option<String> {
    if req.resume {
        return Some(req.session.clone());
    }
    let own = req.session.chars().filter(char::is_ascii_alphanumeric);
    (major(req.version.as_deref()) == Ok(Major::Two)).then(|| "ses_".chars().chain(own).collect())
}

/// OpenCode 2's conversations since Nuzky started: the ones it named, which OpenCode may not have begun when the user
/// stopped them, and the ones OpenCode was asked about.
static KNOWN: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Whether OpenCode 2 lost the conversation, for which it would start an empty one under the same id without a word.
fn gone(req: &TurnRequest) -> bool {
    if KNOWN.lock().unwrap().contains(&req.session) {
        return false;
    }
    let mut c = user_command(&req.exe);
    isolate(&mut c, &req.cwd, Major::Two);
    c.current_dir(&req.cwd).env("PATH", agent_path());
    c.args(["session", "export", &req.session, "--standalone"]);
    matches!(finish(c, None, Duration::from_secs(15)), Ok(Some(output))
        if !output.status.success() && String::from_utf8_lossy(&output.stderr).contains("Session not found"))
}

/// Every model of the providers the user is signed in to, as `provider/model`, on the panel's own config as a turn is,
/// so providers only the user's config adds are not offered.
pub fn models(exe: &Path, version: Option<&str>, cwd: &Path) -> Option<Vec<String>> {
    let major = major(version).ok()?;
    std::fs::create_dir_all(cwd).ok()?;
    if major == Major::One {
        stop_at(cwd).ok()?;
    }
    let mut c = user_command(exe);
    isolate(&mut c, cwd, major);
    c.current_dir(cwd).env("PATH", agent_path());
    c.args(["models", if major == Major::One { "--pure" } else { "--standalone" }]);
    let output = finish(c, None, Duration::from_secs(15)).ok()??;
    let models: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|slug| slug.contains('/'))
        .map(str::to_owned)
        .collect();
    (output.status.success() && !models.is_empty()).then_some(models)
}

/// The message goes on stdin, which `run` reads to its end: as an argument it would be read twice, once from
/// each, and one starting with `-` would be taken for a flag.
pub(crate) fn command(req: &TurnRequest) -> anyhow::Result<Command> {
    let major = major(req.version.as_deref()).map_err(anyhow::Error::msg)?;
    if major == Major::Two && req.resume && gone(req) {
        anyhow::bail!("SESSION_GONE: OpenCode no longer has this chat.");
    }
    offered_list::start(req, offered(req)).context("Preparing the AI panel's folder")?;
    let mut c = user_command(&req.exe);
    isolate(&mut c, &req.cwd, major);
    c.env("PATH", agent_path());
    c.args(["run", "--format", "json"]);
    match major {
        Major::One => {
            stop_at(&req.cwd).context("Preparing the AI panel's folder")?;
            c.env("OPENCODE_CONFIG_CONTENT", config(req).to_string());
            // Its errors on stderr are the only sign of a request it goes on repeating (`wants_sign_in`).
            c.args(["--pure", "--print-logs", "--log-level", "ERROR"]);
        }
        Major::Two => {
            c.env("OPENCODE_CONFIG_CONTENT", config_2(req).to_string());
            // Its private server's log is the only sign of whether Nuzky's tools were ready (`Bridge`).
            c.env("OPENCODE_PRINT_LOGS", "1").env("OPENCODE_LOG_LEVEL", "INFO");
            // Otherwise it talks to the user's shared background server, which runs on their own config.
            c.arg("--standalone");
        }
    }
    c.args(["--agent", AGENT]);
    if let Some(session) = session(req) {
        c.args(["--session", &session]);
        if major == Major::Two {
            KNOWN.lock().unwrap().insert(session);
        }
    }
    if let Some(model) = &req.model {
        c.args(["--model", model]);
    }
    for image in &req.prompt.images {
        // One flag each: `--file a b` would take what follows as more files too.
        let mut flag = OsString::from("--file=");
        flag.push(image);
        c.arg(flag);
    }
    Ok(c)
}

/// The command that answers one question on stdin without a tool, for the OpenCode `--version` names.
pub(crate) fn question(
    exe: &Path,
    version: Option<&str>,
    cwd: &Path,
    model: Option<&str>,
    system: &str,
) -> anyhow::Result<Command> {
    let major = major(version).map_err(anyhow::Error::msg)?;
    let mut c = user_command(exe);
    isolate(&mut c, cwd, major);
    c.env("PATH", agent_path());
    c.args(["run", "--format", "json"]);
    let config = match major {
        Major::One => {
            stop_at(cwd).context("Preparing the AI's folder")?;
            c.arg("--pure");
            let permission = json!({"*": "deny"});
            json!({
                "autoupdate": false,
                "share": "disabled",
                "agent": {AGENT: {"mode": "primary", "prompt": system, "permission": permission}},
                "permission": permission,
            })
        }
        Major::Two => {
            c.arg("--standalone");
            let mut config = own_config_2();
            config["agents"] = json!({AGENT: {
                "mode": "primary", "system": system,
                "permissions": [{"action": "*", "resource": "*", "effect": "deny"}],
            }});
            config
        }
    };
    c.env("OPENCODE_CONFIG_CONTENT", config.to_string());
    c.args(["--agent", AGENT]);
    if let Some(model) = model {
        c.args(["--model", model]);
    }
    Ok(c)
}

/// What the log of OpenCode 2's private server says of Nuzky's bridge. A server that has not connected 2 s after
/// OpenCode started it is left out: the model is asked without Nuzky's tools and answers that it has none.
#[derive(Default)]
pub(crate) struct Bridge {
    booted: Option<u32>,
    connected: Option<u32>,
}

impl Bridge {
    pub(crate) fn line(&mut self, line: &str) {
        let Some(at) = log_time(line) else { return };
        if line.contains("message=\"location services booted\"") && self.booted.is_none() {
            self.booted = Some(at);
        } else if line.contains("message=\"mcp connected\" server=nuzky") && self.connected.is_none() {
            self.connected = Some(at);
        }
    }

    fn in_time(&self) -> bool {
        const DAY: u32 = 24 * 60 * 60 * 1000;
        self.connected.is_some_and(|at| self.booted.is_none_or(|from| (at + DAY - from) % DAY < 2000))
    }
}

/// The time of day a line of OpenCode's log was written, in milliseconds, from `timestamp=2026-12-22T09:01:19.379Z`.
fn log_time(line: &str) -> Option<u32> {
    let time = line.strip_prefix("timestamp=")?.split_once('T')?.1.split_once('Z')?.0;
    let (clock, millis) = time.split_once('.')?;
    let seconds = clock.split(':').try_fold(0, |sum: u32, part| Some(sum * 60 + part.parse::<u32>().ok()?))?;
    Some(seconds * 1000 + millis.parse::<u32>().ok()?)
}

pub(crate) const NO_TOOLS: &str =
    "OpenCode answered before Nuzky's tools were ready, so it could not see or edit the project. Try again.";

pub(crate) struct Parser {
    /// The conversation a later turn resumes, from the lines' `sessionID`.
    session: Option<String>,
    /// Whether OpenCode has kept the conversation: a turn that failed before anything happened cannot be resumed.
    kept: bool,
    /// Whether OpenCode 2 has yet to show that the model got Nuzky's tools.
    unproven: bool,
    /// The conversation's list of tools, which later turns find by the conversation OpenCode names.
    list: Option<PathBuf>,
}

pub(crate) const SIGNED_OUT: &str = "OpenCode isn't signed in to a provider.";

/// OpenCode's free models, which it picks while no provider is signed in, answer only its own app, so in the panel
/// they need a provider sign-in too.
fn free_model_refused(message: &str) -> bool {
    message.contains("free tier") || message.contains("Free usage limit reached")
}

/// OpenCode 1.19 repeats a refused free model for as long as its service asks and prints only a log line.
pub(crate) fn wants_sign_in(line: &str) -> bool {
    log_line(line) && line.contains("message=\"stream error\"") && free_model_refused(line)
}

/// A line of OpenCode's own log, which says nothing to the user.
pub(crate) fn log_line(line: &str) -> bool {
    line.starts_with("timestamp=")
}

/// OpenCode 1 names an error with its details in `data`, OpenCode 2 gives it a `type` such as `provider.auth`.
fn code(error: &Value, message: &str) -> ErrorCode {
    let status = error["data"]["statusCode"].as_i64().or(error["status"].as_i64());
    let kind = error["type"].as_str().or(error["name"].as_str()).unwrap_or("");
    // Without a model of its own choice OpenCode 2 has no provider to ask.
    let no_provider = kind == "provider.no-route" && message.starts_with("No model is available");
    // OpenCode 2 calls a refused model `provider.auth` too, where signing in again changes nothing.
    let refused = kind == "provider.auth" && status == Some(403);
    if (matches!(kind, "ProviderAuthError" | "provider.auth" | "provider.free-limit") && !refused)
        || status == Some(401)
        || no_provider
        || free_model_refused(message)
    {
        ErrorCode::NotSignedIn
    } else if status == Some(429)
        || matches!(kind, "provider.quota" | "provider.rate-limit")
        || (kind.starts_with("provider.") && kind.ends_with("-limit"))
    {
        ErrorCode::UsageLimit
    } else {
        ErrorCode::AgentFailed
    }
}

impl Parser {
    pub(crate) fn new(req: &TurnRequest) -> Parser {
        let parser = Parser {
            session: session(req),
            kept: false,
            unproven: major(req.version.as_deref()) == Ok(Major::Two),
            list: offered(req),
        };
        parser.remember_list();
        parser
    }

    pub(crate) fn for_question() -> Parser {
        Parser { session: None, kept: false, unproven: false, list: None }
    }

    fn remember_list(&self) {
        if let (Some(session), Some(list)) = (&self.session, &self.list) {
            offered_list::remember(session, list);
        }
    }

    /// The conversation the next message resumes, once OpenCode has kept it.
    pub(crate) fn session(&self) -> Option<String> {
        self.session.clone().filter(|_| self.kept)
    }

    /// Whether the turn ended without the model ever having had Nuzky's tools.
    pub(crate) fn without_tools(&self, bridge: &Bridge) -> bool {
        self.unproven && !bridge.in_time()
    }

    /// The conversation once the turn is over. One the user stopped is there under the id Nuzky named, if any.
    pub(crate) fn session_after(&self, end: &AgentEvent) -> Option<String> {
        let named = matches!(end, AgentEvent::Done { .. });
        self.session.clone().filter(|_| self.kept || named)
    }

    pub(crate) fn line(&mut self, line: &str) -> Vec<Step> {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return Vec::new() };
        if let Some(session) = v["sessionID"].as_str().filter(|s| !s.is_empty())
            && self.session.as_deref() != Some(session)
        {
            self.session = Some(session.to_owned());
            self.remember_list();
        }
        match v["type"].as_str() {
            Some("text") => {
                vec![Step::Event(AgentEvent::Text { text: v["part"]["text"].as_str().unwrap_or("").to_owned() })]
            }
            // `run --format json` reports a tool only once finished, so a completed call arrives
            // running and done in one event with its input. Another server's tool would mean its
            // config reached into the turn, so Nuzky stops it.
            Some("tool_use") => self.tool(&v["part"]).into_iter().collect(),
            // OpenCode has saved the message by the time a step starts, so a turn stopped while the model thinks
            // still resumes with it.
            Some("step_start") => {
                self.kept = true;
                Vec::new()
            }
            Some("reasoning") | Some("step_finish") => Vec::new(),
            Some("error") => {
                let error = &v["error"];
                let what = error["data"]["message"]
                    .as_str()
                    .or(error["message"].as_str())
                    .or(error["name"].as_str())
                    .unwrap_or("OpenCode failed.");
                let mut message = what.to_owned();
                if message.starts_with("Model unavailable") {
                    message += ". Choose another model, or sign in to its provider with opencode auth login.";
                }
                vec![Step::Fail(code(error, what), message)]
            }
            _ => Vec::new(),
        }
    }

    fn tool(&mut self, part: &Value) -> Option<Step> {
        if part["type"] != "tool" {
            return None;
        }
        let raw = part["tool"].as_str().unwrap_or("");
        let Some(tool) = raw.strip_prefix("nuzky_") else {
            return Some(Step::Fail(
                ErrorCode::AgentFailed,
                format!(
                    "OpenCode used a tool Nuzky did not give it ({raw}), so Nuzky stopped it. Update OpenCode and Nuzky."
                ),
            ));
        };
        self.unproven = false;
        let (status, input) = match part["state"]["status"].as_str() {
            Some("completed") => (ToolStatus::Done, Some(part["state"]["input"].clone())),
            _ => (ToolStatus::Failed, None),
        };
        Some(Step::Event(AgentEvent::Tool {
            id: part["callID"].as_str().or(part["id"].as_str()).unwrap_or_default().to_owned(),
            name: format!("nuzky.{tool}"),
            status,
            input,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::McpServer;
    use crate::turn::Message;

    type Outcome = Result<AgentEvent, (ErrorCode, String)>;

    fn request(version: &str) -> TurnRequest {
        TurnRequest {
            agent: crate::AgentId::Opencode,
            exe: "opencode".into(),
            version: Some(version.into()),
            session: "6f1b1f0e-51ab".into(),
            resume: false,
            fork_of: None,
            model: Some("openai/gpt".into()),
            effort: None,
            prompt: Message { text: "- cut the pauses".into(), images: vec!["/tmp/a b.jpg".into()] },
            cwd: "/run/user/1000/nuzky-agent".into(),
            chats: "/home/u/.local/share/nuzky/chats/a1".into(),
            mcp: McpServer {
                command: "/opt/Nuzky app".into(),
                args: vec!["mcp".into(), "--project".into(), "/home/u/a b.nuzky".into()],
                env: vec![("XDG_RUNTIME_DIR".into(), "/run/user/1000".into())],
                tools: serde_json::Value::Null,
                instructions: String::new(),
            },
        }
    }

    fn env(c: &Command, name: &str) -> Option<Option<String>> {
        c.get_envs().find(|(k, _)| *k == name).map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    }

    fn args(c: &Command) -> Vec<String> {
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn parse(lines: &[&str]) -> (Vec<Outcome>, Option<String>) {
        let mut p = Parser::new(&request("1.19.6"));
        let steps = lines
            .iter()
            .flat_map(|l| p.line(l))
            .filter_map(|s| match s {
                Step::Event(e) => Some(Ok(e)),
                Step::Fail(c, m) => Some(Err((c, m))),
                Step::ResultError(_) | Step::Answered => None,
            })
            .collect();
        (steps, p.session())
    }

    // Lines of `opencode run --format json` 1.18.34 with Nuzky's settings, a scripted provider and a stand-in
    // MCP server named nuzky.
    #[test]
    fn a_turn_names_nuzky_calls_and_keeps_the_session() {
        let (out, session) = parse(&[
            r#"{"type":"step_start","timestamp":1792834971749,"sessionID":"ses_e92b","part":{"id":"prt_1","messageID":"msg_1","sessionID":"ses_e92b","type":"step-start"}}"#,
            r#"{"type":"tool_use","timestamp":1792834971768,"sessionID":"ses_e92b","part":{"type":"tool","tool":"nuzky_get_state","callID":"call-1","state":{"status":"completed","input":{},"output":"{\"tracks\":1}","metadata":{"truncated":false},"title":"","time":{"start":1792834971747,"end":1792834971751}},"id":"prt_2","sessionID":"ses_e92b","messageID":"msg_1"}}"#,
            r#"{"type":"tool_use","timestamp":1792834971801,"sessionID":"ses_e92b","part":{"type":"tool","tool":"nuzky_begin_run","callID":"call-2","state":{"status":"error","input":{},"error":"INVALID_RUN: no such run","time":{"start":1792834971784,"end":1792834971787}},"id":"prt_3","sessionID":"ses_e92b","messageID":"msg_2"}}"#,
            "not json",
            r#"{"type":"text","timestamp":1792834975824,"sessionID":"ses_e92b","part":{"id":"prt_4","messageID":"msg_3","sessionID":"ses_e92b","type":"text","text":"It returned one track.","time":{"start":1792834975812,"end":1792834975814}}}"#,
        ]);
        let tool = |id: &str, name: &str, status, input| {
            Ok(AgentEvent::Tool { id: id.into(), name: name.into(), status, input })
        };
        assert_eq!(
            out,
            [
                tool("call-1", "nuzky.get_state", ToolStatus::Done, Some(json!({}))),
                tool("call-2", "nuzky.begin_run", ToolStatus::Failed, None),
                Ok(AgentEvent::Text { text: "It returned one track.".into() }),
            ]
        );
        assert_eq!(session.as_deref(), Some("ses_e92b"));
        // Stopped while the model still thinks, the next message resumes the conversation with this one.
        let (_, session) = parse(&[
            r#"{"type":"step_start","timestamp":1792834971749,"sessionID":"ses_e92b","part":{"id":"prt_1","messageID":"msg_1","sessionID":"ses_e92b","type":"step-start"}}"#,
        ]);
        assert_eq!(session.as_deref(), Some("ses_e92b"));
    }

    #[test]
    fn a_tool_nuzky_did_not_give_fails_the_turn() {
        let (out, _) = parse(&[
            r#"{"type":"tool_use","sessionID":"ses_a","part":{"type":"tool","tool":"websearch","callID":"c","state":{"status":"completed","input":{}}}}"#,
        ]);
        assert_eq!(out[0].as_ref().unwrap_err().0, ErrorCode::AgentFailed);
    }

    #[test]
    fn the_command_gives_opencode_only_nuzkys_tools_and_resumes_by_its_session() {
        let c = command(&TurnRequest { session: "ses_a".into(), resume: true, ..request("1.19.6") }).unwrap();
        let env = |name: &str| env(&c, name);
        let config: Value = serde_json::from_str(&env("OPENCODE_CONFIG_CONTENT").flatten().unwrap()).unwrap();
        assert_eq!(
            config["mcp"]["nuzky"],
            json!({"type":"local","command":["/opt/Nuzky app","mcp","--project","/home/u/a b.nuzky"],
                   "enabled":true,"environment":{"XDG_RUNTIME_DIR":"/run/user/1000"}})
        );
        assert_eq!(config["permission"], json!({"*": "deny", "nuzky_*": "allow"}));
        assert_eq!(
            config["agent"]["nuzky-panel"],
            json!({"mode": "primary", "prompt": SYSTEM, "permission": {"*": "deny", "nuzky_*": "allow"}})
        );
        assert_eq!(env("XDG_CONFIG_HOME"), Some(Some("/run/user/1000/nuzky-agent".into())));
        assert_eq!(env("PWD"), Some(Some("/run/user/1000/nuzky-agent".into())));
        assert_eq!(env("OPENCODE_DISABLE_PROJECT_CONFIG"), Some(Some("true".into())));
        assert_eq!(env("OPENCODE_TEST_HOME"), Some(Some("/run/user/1000/nuzky-agent".into())));
        assert_eq!(env("OPENCODE_DISABLE_EXTERNAL_SKILLS"), Some(Some("true".into())));
        assert_eq!(env("OPENCODE_CONFIG"), Some(None));
        assert_eq!(
            args(&c),
            [
                "run",
                "--format",
                "json",
                "--pure",
                "--print-logs",
                "--log-level",
                "ERROR",
                "--agent",
                "nuzky-panel",
                "--session",
                "ses_a",
                "--model",
                "openai/gpt",
                "--file=/tmp/a b.jpg"
            ]
        );
    }

    #[test]
    fn opencode_2_gets_only_nuzkys_tools_a_private_server_and_an_id_of_nuzkys() {
        let folder = std::env::temp_dir().join(format!("nuzky-opencode-2-{}", std::process::id()));
        let chats = folder.join("chats");
        let c = command(&TurnRequest { cwd: folder.clone(), chats: chats.clone(), ..request("2.6.6") }).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            args(&c),
            [
                "run",
                "--format",
                "json",
                "--standalone",
                "--agent",
                "nuzky-panel",
                "--session",
                "ses_6f1b1f0e51ab",
                "--model",
                "openai/gpt",
                "--file=/tmp/a b.jpg"
            ]
        );
        let config: Value = serde_json::from_str(&env(&c, "OPENCODE_CONFIG_CONTENT").flatten().unwrap()).unwrap();
        let deny = json!({"action": "*", "resource": "*", "effect": "deny"});
        assert_eq!(
            config["mcp"],
            json!({"servers": {"nuzky": {
                "type": "local", "command": ["/opt/Nuzky app", "mcp", "--project", "/home/u/a b.nuzky"],
                "environment": {
                    "XDG_RUNTIME_DIR": "/run/user/1000",
                    "NUZKY_WAIT_S": "240",
                    OFFERED_VAR: chats.join("offered-tools").join("6f1b1f0e-51ab"),
                },
                "codemode": false, "protocol": "legacy",
            }}})
        );
        assert_eq!(
            config["agents"],
            json!({"nuzky-panel": {"mode": "primary", "system": format!("{SYSTEM} {MORE_TOOLS}"),
                "permissions": [deny, {"action": "nuzky_*", "resource": "*", "effect": "allow"}]}})
        );
        // A conversation of the user's own, which a scheduled prompt could wake, must not get Nuzky's tools.
        assert_eq!((&config["permissions"], &config["default_agent"]), (&json!([deny]), &Value::Null));
        assert_eq!(config["automations"], false);
        for action in ["mcp.use", "skill.use", "plugin.use", "websearch.use"] {
            let denied = json!({"action": action, "resource": "*", "effect": "deny"});
            assert!(config["policies"].as_array().unwrap().contains(&denied), "{action}");
        }
        for name in ["XDG_CONFIG_HOME", "OPENCODE_TEST_HOME", "PWD"] {
            assert_eq!(env(&c, name), Some(folder.to_str().map(str::to_owned)), "{name}");
        }
        assert_eq!(env(&c, "OPENCODE_FLAGS"), Some(None));
    }

    #[test]
    fn a_conversation_keeps_its_own_tools_and_one_without_a_list_gets_all() {
        let folder = std::env::temp_dir().join(format!("nuzky-opencode-{}", std::process::id()));
        let of = |version: &str, session: &str, resume: bool, text: &str| {
            let mut req = TurnRequest { session: session.into(), resume, chats: folder.clone(), ..request(version) };
            req.prompt.text = text.into();
            req.mcp.tools = json!([{"name": "analyze"}, {"name": "export_video"}, {"name": "zoom_on_clicks"}]);
            offered_list::start(&req, offered(&req)).unwrap();
            let config = if version.starts_with('2') { config_2(&req) } else { config(&req) };
            assert_eq!(config.to_string().contains(MORE_TOOLS), offered(&req).is_some(), "{version}");
            (Parser::new(&req), offered(&req))
        };
        let lines = |list: &Option<PathBuf>| std::fs::read_to_string(list.as_ref().unwrap()).unwrap();
        for version in ["1.18.34", "1.20.0", "2.6.6"] {
            let conversation = |n: u32| format!("ses_{n}{}", version.replace('.', ""));
            let line = |n: u32| format!(r#"{{"type":"step_start","sessionID":"{}"}}"#, conversation(n));
            let (mut parser, first) = of(version, "first", false, "Cut it");
            assert_eq!(lines(&first), "", "{version}");
            parser.line(&line(1));
            std::fs::write(first.as_ref().unwrap(), "analyze\n").unwrap();
            // Another chat of the same window has a list of its own, with what its message names.
            let (mut parser, second) = of(version, "second", false, "Call export_video");
            parser.line(&line(2));
            assert_eq!(lines(&second), "export_video\n", "{version}");
            let (_, again) = of(version, &conversation(1), true, "Now analyze, then zoom_on_clicks");
            assert_eq!((lines(&again).as_str(), &again), ("analyze\nzoom_on_clicks\n", &first), "{version}");
            assert_eq!(of(version, "ses_without_a_list", true, "Go on").1, None, "{version}");
        }
        for version in ["1.18.33", "2.6.5", "2.6", "dev"] {
            assert_eq!(of(version, "old", false, "Cut it").1, None, "{version}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_version_nuzky_does_not_know_is_refused() {
        assert_eq!(major(None), Ok(Major::One));
        assert_eq!(major(Some("1.18.34")), Ok(Major::One));
        assert_eq!(major(Some("2.6.6")), Ok(Major::Two));
        let refused = command(&request("3.0.0")).unwrap_err().to_string();
        assert!(refused.starts_with("Nuzky doesn't work with OpenCode 3 yet."), "{refused}");
    }

    // Lines of `opencode run --format json --standalone` 2.6.6 against a scripted provider.
    #[test]
    fn opencode_2_names_its_calls_and_errors_its_own_way() {
        let (out, _) = parse(&[
            r#"{"type":"tool_use","timestamp":1797929358965,"sessionID":"ses_d6","part":{"partID":"prt_2","sessionID":"ses_d6","messageID":"msg_2","type":"tool","id":"call_1","tool":"nuzky_get_state","state":{"status":"completed","input":{},"output":"{}","title":"nuzky_get_state"}}}"#,
        ]);
        let Ok(AgentEvent::Tool { id, name, .. }) = &out[0] else { panic!("{out:?}") };
        assert_eq!((id.as_str(), name.as_str()), ("call_1", "nuzky.get_state"));
        let error = |error: &str| {
            let (out, _) = parse(&[&format!(r#"{{"type":"error","sessionID":"ses_d6","error":{error}}}"#)]);
            out.into_iter().next().unwrap().unwrap_err()
        };
        let auth = error(r#"{"type":"provider.auth","message":"Incorrect API key provided","status":401}"#);
        assert_eq!(auth, (ErrorCode::NotSignedIn, "Incorrect API key provided".into()));
        let refused = error(r#"{"type":"provider.auth","message":"Model not allowed","status":403}"#);
        assert_eq!(refused, (ErrorCode::AgentFailed, "Model not allowed".into()));
        for signed_out in [
            r#"{"type":"provider.no-route","message":"No model is available for session ses_d6"}"#,
            r#"{"type":"provider.free-limit","message":"Free usage limit reached. Connect a provider or subscribe to OpenCode Go to keep going, or switch models.","status":429}"#,
        ] {
            assert_eq!(error(signed_out).0, ErrorCode::NotSignedIn);
        }
        for limit in [
            r#"{"type":"provider.quota","message":"You have hit your usage limit."}"#,
            r#"{"type":"provider.chatgpt-limit","message":"ChatGPT usage limit reached."}"#,
        ] {
            assert_eq!(error(limit).0, ErrorCode::UsageLimit);
        }
        let (code, message) = error(r#"{"type":"provider.no-route","message":"Model unavailable: openai/gpt"}"#);
        assert_eq!(code, ErrorCode::AgentFailed);
        assert!(message.ends_with("sign in to its provider with opencode auth login."), "{message}");
    }

    #[test]
    fn a_stopped_opencode_2_turn_goes_on_under_the_id_nuzky_gave() {
        let stopped = AgentEvent::Done { stopped: true };
        let failed = AgentEvent::Error { code: ErrorCode::AgentFailed, message: String::new() };
        let two = Parser::new(&request("2.6.6"));
        assert_eq!(two.session_after(&stopped).as_deref(), Some("ses_6f1b1f0e51ab"));
        assert_eq!(two.session_after(&failed), None);
        assert_eq!(Parser::new(&request("1.19.6")).session_after(&stopped), None);
    }

    #[test]
    fn an_answer_without_nuzkys_tools_shows_in_the_servers_log() {
        let bridge = |connected: &str| {
            let mut bridge = Bridge::default();
            bridge.line(r#"timestamp=2026-12-22T23:59:59.627Z level=INFO run=1 message="location services booted" directory=/run"#);
            bridge.line(&format!(
                "timestamp=2026-12-23T{connected}Z level=INFO run=1 message=\"mcp connected\" server=nuzky tools=3"
            ));
            bridge
        };
        let mut p = Parser::new(&request("2.6.6"));
        assert!(!p.without_tools(&bridge("00:00:00.400")));
        assert!(p.without_tools(&bridge("00:00:02.100")));
        assert!(p.without_tools(&Bridge::default()));
        assert!(!Parser::new(&request("1.19.6")).without_tools(&Bridge::default()));
        p.line(r#"{"type":"tool_use","part":{"type":"tool","id":"c","tool":"nuzky_get_state","state":{"status":"completed","input":{}}}}"#);
        assert!(!p.without_tools(&bridge("00:00:02.100")));
    }

    #[test]
    fn a_free_model_opencode_1_goes_on_repeating_asks_for_a_sign_in() {
        // OpenCode 1.19.6 with no provider signed in; its JSON lines say nothing of it.
        let line = r#"timestamp=2026-12-22T08:49:55.485Z level=ERROR run=6e03b85f message="stream error" providerID=opencode modelID=big-pickle session.id=ses_d6 small=false agent=nuzky-panel mode=primary error.error="AI_APICallError: Free usage limit reached. Free models work in OpenCode (https://opencode.ai); subscribe to OpenCode Go to keep going: https://opencode.ai/go""#;
        assert!(wants_sign_in(line));
        assert!(!wants_sign_in(
            &line.replace("Free usage limit reached. Free models work in OpenCode", "Rate limit reached")
        ));
    }
}

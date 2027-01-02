//! Gemini as Google's Antigravity CLI, `agy` in print mode with stream-json in and out: the custom agent it runs as,
//! the command and a parser of its events. Google's Antigravity terms allow running the unmodified CLI headless and
//! configuring it through its own custom agents and MCP servers. Shapes come from agy 1.5.21 against a scripted
//! Gemini API (docs/research/2026-12-01-antigravity-panel.md).

use crate::event::{AgentEvent, ErrorCode, ToolStatus};
use crate::installed::{Step, TurnRequest};
use crate::offer::{GIVEN_VAR, always, definition};
use crate::offered_list;
use crate::turn::SYSTEM;
use crate::user_env::user_command;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

const AGENT: &str = "nuzky-panel";

/// Nuzky's MCP server as the agent names it. Not `nuzky`, which Connect gives the one in agy's own settings for a
/// terminal: a server there under the same name would take the agent's calls, on whichever project it attaches to.
const SERVER: &str = "nuzky-panel";

/// The prefix agy gives the tools of the agent's MCP server when it offers them directly.
const PREFIX: &str = "mcp_nuzky-panel_";

/// agy's own web search, which asks Gemini with Google Search on Google's servers and sends only the query.
const SEARCH: &str = "search_web";

/// How agy calls an MCP server's tools that it does not offer directly.
const CALL: &str = "call_mcp_tool";

const CALLS: &str = "Call Nuzky's tools with call_mcp_tool: ServerName \"nuzky-panel\", ToolName the tool's name, and \
Arguments as its Arguments schema says. You start with the tools every request needs, defined under \"Nuzky's tools\" \
below. A topic of the guide also defines the tools its work uses; before you first call any other, read its definition \
with use_tools, all you need in one call. A long answer comes in parts: read all of them with read_more, in one step, \
before you act on it.";

/// The longest answer agy 1.6.3 hands its model. It keeps a longer one in a file and gives the model only its path,
/// which the agent has no tool to open, so Nuzky's bridge splits answers to fit
/// (docs/research/2026-12-24-gemini-long-answers.md).
pub const ANSWER_BYTES: usize = 10_240;

/// The custom agent the turn runs as, in its own workspace folder. `excludeDefaultComponents` drops agy's built-in
/// tools and prompt, `inheritCustomizations: false` the user's rules, skills, plugins, hooks and MCP servers. agy offers
/// the model up front only as many MCP tools as fit a budget of its own, and drops the rest, apply_edits always among
/// them; left to load lazily, every tool stays reachable through call_mcp_tool. The model has no file tools to read the
/// schemas agy keeps, so those of the tools every request needs are here in the prompt, and Nuzky's bridge gives the
/// others in its answers (`GIVEN_VAR`), as the prompt goes with every request. agy still starts the user's own MCP
/// servers, but refuses a call to any of them.
fn agent(req: &TurnRequest) -> String {
    let mut env: serde_json::Map<String, Value> = req.mcp.env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    env.insert(GIVEN_VAR.into(), json!(offered_list::given(req)));
    let server = json!({"name": SERVER, "command": req.mcp.command, "args": req.mcp.args, "env": env});
    let (first, others): (Vec<&Value>, Vec<&Value>) =
        req.mcp.tools.as_array().into_iter().flatten().partition(|tool| always(tool));
    let tools: Vec<String> = first.into_iter().map(definition).collect();
    let others: Vec<&str> = others.into_iter().filter_map(|tool| tool["name"].as_str()).collect();
    // JSON values are YAML too, so paths and names need no escaping of their own.
    format!(
        "---\nname: {AGENT}\ndescription: {}\nmainAgent: true\nsubagent: false\nexcludeDefaultComponents: true\n\
         inheritCustomizations: false\ntools: {}\nmcpServers: {}\n---\n{SYSTEM} {CALLS}\n\n{}\n\n# Nuzky's tools\n\n{}\n\n\
         The other tools, which use_tools defines: {}.\n",
        json!("Nuzky's AI panel"),
        json!([SEARCH]),
        json!([server]),
        req.mcp.instructions,
        tools.join("\n\n"),
        others.join(", "),
    )
}

/// The turn's own workspace in the panel's folder, with the agent in it: a folder per conversation, so two windows'
/// turns never read each other's project.
pub(crate) fn workspace(req: &TurnRequest) -> Result<PathBuf> {
    if req.session.is_empty() || !req.session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("Antigravity CLI named its conversation in a way Nuzky can't use. Start a new chat.");
    }
    offered_list::start_given(req).context("Preparing the AI panel's folder")?;
    let dir = req.cwd.join("antigravity").join(&req.session);
    let agents = dir.join(".agents/agents").join(AGENT);
    std::fs::create_dir_all(&agents).context("Creating Gemini's folder")?;
    std::fs::write(agents.join("agent.md"), agent(req)).context("Writing Gemini's instructions")?;
    Ok(dir)
}

pub(crate) fn command(req: &TurnRequest) -> Command {
    let mut c = user_command(&req.exe);
    // Signed out, agy opens the browser at Google's sign-in and waits for a code it can't read here. It finds the
    // browser by its PATH, and reads the macOS Keychain by its full path, so without one it only says so on stderr.
    c.env_remove("PATH");
    c.args(["--input-format", "stream-json", "--output-format", "stream-json", "--agent", AGENT]);
    // For this run only, never saved: Nuzky's tools without asking before each.
    c.args(["--settings", &json!({"permissions": {"allow": [format!("mcp({SERVER}/*)")]}}).to_string()]);
    if req.resume {
        c.args(["--conversation", &req.session]);
    }
    if let Some(model) = &req.model {
        c.args(["--model", model]);
    }
    if let Some(effort) = &req.effort {
        c.args(["--effort", effort]);
    }
    c
}

/// The folder of a `question`, with the agent that answers it, without any tool.
pub(crate) fn question_workspace(cwd: &Path, system: &str) -> Result<PathBuf> {
    let dir = cwd.join("antigravity").join(format!("question-{}", std::process::id()));
    let agents = dir.join(".agents/agents").join(AGENT);
    std::fs::create_dir_all(&agents).context("Creating Gemini's folder")?;
    let agent = format!(
        "---\nname: {AGENT}\ndescription: {}\nmainAgent: true\nsubagent: false\nexcludeDefaultComponents: true\n\
         inheritCustomizations: false\ntools: []\n---\n{system}\n",
        json!("Nuzky's questions"),
    );
    std::fs::write(agents.join("agent.md"), agent).context("Writing Gemini's instructions")?;
    Ok(dir)
}

/// The command that answers one question on stdin.
pub(crate) fn question(exe: &Path, model: Option<&str>) -> Command {
    let mut c = user_command(exe);
    c.env_remove("PATH");
    c.args(["--input-format", "stream-json", "--output-format", "stream-json", "--agent", AGENT]);
    if let Some(model) = model {
        c.args(["--model", model]);
    }
    c
}

/// The message as agy's stream-json takes it, one line; it takes text only.
pub(crate) fn message(text: &str) -> String {
    format!("{}\n", json!({"event": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}))
}

/// What agy prints on stderr when it has no Google sign-in and would wait for one.
pub(crate) fn wants_sign_in(line: &str) -> bool {
    line.starts_with("Authentication required")
}

pub(crate) const SIGNED_OUT: &str = "Antigravity CLI isn't signed in to Google.";

pub(crate) struct Parser {
    /// agy numbers steps within the conversation; the pid keeps a later process's ids apart anyway.
    pid: u32,
    /// Nuzky's tools by their own names, which the guide uses and the model now and then calls.
    nuzky: Vec<String>,
    conversation: Option<String>,
    /// Whether agy has kept the message: a turn that failed before it did cannot be resumed.
    kept: bool,
    log: Option<Log>,
    /// The tools the conversation has read the definitions of, kept under agy's own id of it once that is known.
    given: Option<PathBuf>,
}

/// agy's own record of the conversation, the only place that says what its model got for a call: its output names the
/// call without the answer.
struct Log {
    path: PathBuf,
    read: u64,
    /// The steps it holds so far, each with whether the model got less than the whole answer. Calls made at once can
    /// be in it before the output says that they finished.
    steps: HashMap<u64, bool>,
    /// Finished calls the record has not told about yet, by step.
    waiting: Vec<(u64, String)>,
}

/// Whether agy gave its model a file's path in place of an answer, or only the start of one.
fn kept_back(content: &str) -> bool {
    let answer =
        content.split_once("\nCompleted At: ").and_then(|(_, rest)| rest.split_once('\n')).map_or(content, |a| a.1);
    // agy says first how long a slow call took.
    let answer = answer.strip_prefix("Duration: ").and_then(|slow| slow.split_once('\n')).map_or(answer, |a| a.1);
    answer.starts_with("The output was large and was saved to: ")
        || answer.starts_with("The tool's output was truncated ")
        || (answer.starts_with("[{\"uri\":") && answer.contains("[Resource offloaded to file:"))
}

impl Log {
    fn new(conversation: &str) -> Option<Log> {
        if conversation.is_empty() || !conversation.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return None;
        }
        let kept = std::env::home_dir()?.join(".gemini/antigravity-cli/brain").join(conversation);
        Some(Log {
            path: kept.join(".system_generated/logs/transcript.jsonl"),
            read: 0,
            steps: HashMap::new(),
            waiting: Vec::new(),
        })
    }

    /// The first finished call whose answer did not reach the model whole.
    fn kept_back(&mut self) -> Option<String> {
        if self.waiting.is_empty() {
            return None;
        }
        // Without a record there is nothing to tell by.
        let _ = self.read_on();
        let found =
            self.waiting.iter().find(|(step, _)| self.steps.get(step) == Some(&true)).map(|(_, tool)| tool.clone());
        self.waiting.retain(|(step, _)| !self.steps.contains_key(step));
        found
    }

    fn read_on(&mut self) -> Option<()> {
        let mut file = std::fs::File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(self.read)).ok()?;
        let mut new = Vec::new();
        file.read_to_end(&mut new).ok()?;
        // The last line may be half written.
        new.truncate(new.iter().rposition(|b| *b == b'\n')? + 1);
        self.read += new.len() as u64;
        for line in new.split(|b| *b == b'\n') {
            let Ok(step) = serde_json::from_slice::<Value>(line) else { continue };
            // A step can be there before it is done.
            if let Some(index) = step["step_index"].as_u64()
                && (step["status"] == "DONE" || step["status"] == "ERROR")
            {
                self.steps.insert(index, step["content"].as_str().is_some_and(kept_back));
            }
        }
        Some(())
    }
}

fn usage_limit(error: &str) -> bool {
    error.contains("RESOURCE_EXHAUSTED") || error.contains("Error 429") || error.to_lowercase().contains("quota")
}

impl Parser {
    pub(crate) fn new(pid: u32, req: &TurnRequest) -> Parser {
        let nuzky =
            req.mcp.tools.as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).map(str::to_owned);
        Parser {
            pid,
            nuzky: nuzky.collect(),
            conversation: None,
            kept: false,
            log: None,
            given: Some(offered_list::given(req)),
        }
    }

    pub(crate) fn for_question() -> Parser {
        Parser { pid: 0, nuzky: Vec::new(), conversation: None, kept: false, log: None, given: None }
    }

    /// The conversation the next message resumes, once agy has kept it.
    pub(crate) fn session(&self) -> Option<String> {
        self.conversation.clone().filter(|_| self.kept)
    }

    pub(crate) fn line(&mut self, line: &str) -> Vec<Step> {
        let mut steps = self.event(line);
        if let Some(tool) = self.log.as_mut().and_then(Log::kept_back) {
            let what = match tool.as_str() {
                "get_transcript" => "transcript",
                "get_guide" => "guide it works by",
                "get_state" => "project state",
                _ => "answer it asked Nuzky for",
            };
            let message = format!(
                "Gemini didn't get the whole {what}, so Nuzky stopped it.\nAntigravity CLI kept Nuzky's answer to {tool} in a \
                 file instead of giving it to the model, which would have gone on by a part of it. What it changed before \
                 that can be undone. Update Nuzky, or choose another agent."
            );
            steps.insert(0, Step::Fail(ErrorCode::AgentFailed, message));
        }
        steps
    }

    fn event(&mut self, line: &str) -> Vec<Step> {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return Vec::new() };
        match v["event"].as_str() {
            Some("init") => {
                self.conversation = v["conversation_id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
                self.log = self.conversation.as_deref().and_then(Log::new);
                if let (Some(conversation), Some(given)) = (&self.conversation, &self.given) {
                    offered_list::remember(conversation, given);
                }
                // Its tool list there is every built-in agy has, not what the agent offers, so only the agent tells.
                if v["init"]["agent"] != AGENT {
                    return vec![Step::Fail(
                        ErrorCode::AgentFailed,
                        "Antigravity CLI didn't run as Nuzky's agent, so Nuzky stopped it. Update Antigravity CLI and Nuzky."
                            .into(),
                    )];
                }
                Vec::new()
            }
            Some("step_update") => {
                let s = &v["step_update"];
                match s["step_type"].as_str() {
                    Some("user_input") if s["state"] == "DONE" => {
                        self.kept = true;
                        Vec::new()
                    }
                    Some("agent_response") => match s["text_delta"].as_str().filter(|t| !t.is_empty()) {
                        Some(text) => vec![Step::Event(AgentEvent::Text { text: text.to_owned() })],
                        None => Vec::new(),
                    },
                    Some("tool") => {
                        let params = &s["tool_info"]["parameters"];
                        if let Some(log) = &mut self.log
                            && let Some(step) = s["step_index"].as_u64()
                            && (s["state"] == "DONE" || s["state"] == "ERROR")
                            && params["ServerName"] == SERVER
                        {
                            let what = params["ToolName"].as_str().or(params["Uri"].as_str());
                            log.waiting.push((step, what.unwrap_or("tool").to_owned()));
                        }
                        self.tool(s).into_iter().collect()
                    }
                    _ => Vec::new(),
                }
            }
            Some("result") if v["result"]["status"] != "SUCCESS" => {
                let error = v["result"]["error"].as_str().unwrap_or("").to_owned();
                if error.contains("authentication") {
                    vec![Step::Fail(ErrorCode::NotSignedIn, SIGNED_OUT.into())]
                } else if usage_limit(&error) {
                    vec![Step::Fail(ErrorCode::UsageLimit, error)]
                } else {
                    vec![Step::ResultError(if error.is_empty() {
                        "Antigravity CLI stopped with an error.".into()
                    } else {
                        error
                    })]
                }
            }
            _ => Vec::new(),
        }
    }

    fn tool(&self, s: &Value) -> Option<Step> {
        let raw = s["tool_name"].as_str()?;
        let status = match s["state"].as_str()? {
            "ACTIVE" => ToolStatus::Running,
            "DONE" => ToolStatus::Done,
            "ERROR" => ToolStatus::Failed,
            _ => return None,
        };
        let params = &s["tool_info"]["parameters"];
        let nuzky = params["ServerName"] == SERVER;
        let input =
            |input: Value| (status == ToolStatus::Running).then(|| if input.is_null() { json!({}) } else { input });
        let (name, input) = if raw == CALL
            && nuzky
            && let Some(tool) = params["ToolName"].as_str()
        {
            // The rest of an answer whose step the panel shows already, and a look at what tools take.
            if tool == "read_more" || tool == "use_tools" {
                return None;
            }
            (format!("nuzky.{tool}"), input(params["Arguments"].clone()))
        } else if raw == SEARCH {
            ("web_search".to_owned(), input(json!({"query": params["query"]})))
        } else if raw == "manage_task"
            || (nuzky && (raw == "list_resources" || raw == "read_resource"))
            || self.nuzky.iter().any(|t| raw == t || raw.strip_prefix(PREFIX) == Some(t))
        {
            // manage_task, which agy keeps for every agent, lists and ends background tasks, and none of the agent's
            // tools starts one; Nuzky's resources are its guide and the creator's style. A Nuzky tool called directly
            // fails as unknown, and the model calls it again through call_mcp_tool.
            return None;
        } else {
            return Some(Step::Fail(
                ErrorCode::AgentFailed,
                format!(
                    "Gemini used a tool Nuzky did not give it ({}), so Nuzky stopped it. Update Antigravity CLI and Nuzky.",
                    match params["ServerName"].as_str() {
                        Some(server) => format!("{raw} on {server}"),
                        None => raw.to_owned(),
                    }
                ),
            ));
        };
        let id = format!("{}-{}", self.pid, s["step_index"]);
        Some(Step::Event(AgentEvent::Tool { id, name, status, input }))
    }
}

/// The models agy lists for the account, one `id<TAB>name` per line; each names its effort, so none is chosen apart.
pub fn models(stdout: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(id, name)| (id.trim().to_owned(), name.trim().to_owned()))
        .filter(|(id, name)| !id.is_empty() && !name.is_empty())
        .collect()
}

/// Removes the turn's workspace once agy has ended; its conversation lives in agy's own folder.
pub(crate) fn clean(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::McpServer;
    use crate::turn::Message;

    type Outcome = Result<AgentEvent, (ErrorCode, String)>;

    fn request() -> TurnRequest {
        TurnRequest {
            agent: crate::AgentId::Antigravity,
            exe: "agy".into(),
            version: None,
            session: "a1f9edb8-bc56-437d-b2fc-9b65b15c991d".into(),
            resume: true,
            fork_of: None,
            model: Some("gemini-3.1-pro-high".into()),
            effort: None,
            prompt: Message::default(),
            cwd: "/run/user/1000/nuzky-agent".into(),
            data: "/home/u/.local/share/nuzky".into(),
            mcp: McpServer {
                command: "/opt/Nuzky app".into(),
                args: vec!["mcp".into(), "--project".into(), "/home/u/a: \"b\".nuzky".into()],
                env: vec![("XDG_RUNTIME_DIR".into(), "/run/user/1000".into())],
                tools: json!([
                    {"name": "get_state", "description": "Read the project", "inputSchema": {"type": "object"}, "_meta": {"nuzky/always": true}},
                    {"name": "apply_edits", "description": "Edit", "inputSchema": {"type": "object", "required": ["run_id"]}},
                ]),
                instructions: "Read the guide.".into(),
            },
        }
    }

    fn parse(lines: &[&str]) -> (Vec<Outcome>, Option<String>) {
        let mut p = Parser::new(7, &request());
        let steps = lines
            .iter()
            .flat_map(|l| p.line(l))
            .filter_map(|s| match s {
                Step::Event(e) => Some(Ok(e)),
                Step::Fail(c, m) => Some(Err((c, m))),
                Step::ResultError(m) => Some(Err((ErrorCode::AgentFailed, m))),
                Step::Answered => None,
            })
            .collect();
        (steps, p.session())
    }

    const INIT: &str = r#"{"event":"init","conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","init":{"cwd":"/tmp/w","agent":"nuzky-panel","tools":["run_command","view_file"],"permission_mode":"request-review"}}"#;

    fn call(step: u32, state: &str, server: &str, tool: &str, arguments: &str) -> String {
        format!(
            r#"{{"event":"step_update","step_update":{{"conversation_id":"c","step_index":{step},"state":"{state}","step_type":"tool","tool_name":"call_mcp_tool","tool_info":{{"name":"call_mcp_tool","parameters":{{"Arguments":{arguments},"ServerName":"{server}","ToolName":"{tool}"}}}}}}}}"#
        )
    }

    // Lines of agy 1.5.21 with Nuzky's agent, the real bridge and a scripted Gemini API.
    #[test]
    fn a_turn_streams_text_names_nuzky_calls_and_keeps_the_conversation() {
        let (out, session) = parse(&[
            INIT,
            r#"{"event":"step_update","step_update":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","step_index":0,"state":"DONE","step_type":"user_input"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"Let me edit.\n","duration_seconds":0.002163594}}"#,
            &call(2, "ACTIVE", SERVER, "apply_edits", r#"{"run_id":"r1"}"#),
            &call(2, "DONE", SERVER, "apply_edits", r#"{"run_id":"r1"}"#),
            r#"{"event":"step_update","step_update":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","step_index":3,"state":"DONE","step_type":"agent_response","duration_seconds":0.0015}}"#,
            &call(4, "ACTIVE", SERVER, "get_state", "{}"),
            &call(4, "ERROR", SERVER, "get_state", "{}"),
            r#"{"event":"step_update","step_update":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","step_index":5,"state":"ACTIVE","step_type":"tool","tool_name":"search_web","tool_info":{"name":"search_web","parameters":{"query":"Spotify logo svg"}}}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","step_index":6,"state":"ACTIVE","step_type":"agent_response","text_delta":"Fini"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","step_index":6,"state":"DONE","step_type":"agent_response","text_delta":"\n","duration_seconds":0.4}}"#,
            r#"{"event":"result","result":{"conversation_id":"22279edf-ae53-4a32-9da1-2ea68ce37fd9","status":"SUCCESS","response":"Let me edit.\nFini\n","num_turns":1}}"#,
        ]);
        let tool = |step: u32, name: &str, status, input| {
            Ok(AgentEvent::Tool { id: format!("7-{step}"), name: name.into(), status, input })
        };
        assert_eq!(
            out,
            [
                Ok(AgentEvent::Text { text: "Let me edit.\n".into() }),
                tool(2, "nuzky.apply_edits", ToolStatus::Running, Some(json!({"run_id": "r1"}))),
                tool(2, "nuzky.apply_edits", ToolStatus::Done, None),
                tool(4, "nuzky.get_state", ToolStatus::Running, Some(json!({}))),
                tool(4, "nuzky.get_state", ToolStatus::Failed, None),
                tool(5, "web_search", ToolStatus::Running, Some(json!({"query": "Spotify logo svg"}))),
                Ok(AgentEvent::Text { text: "Fini".into() }),
                Ok(AgentEvent::Text { text: "\n".into() }),
            ]
        );
        assert_eq!(session.as_deref(), Some("22279edf-ae53-4a32-9da1-2ea68ce37fd9"));
        // Failed before agy kept the message, the next one starts a new conversation.
        assert_eq!(parse(&[INIT]).1, None);
    }

    #[test]
    fn foreign_tools_and_another_agent_stop_the_turn_but_a_retried_call_does_not() {
        let used = |name: &str, server: &str| {
            format!(
                r#"{{"event":"step_update","step_update":{{"step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"{name}","tool_info":{{"name":"{name}","parameters":{{"ServerName":"{server}"}}}}}}}}"#
            )
        };
        for (name, server, shown) in [
            ("run_command", "", "run_command on "),
            ("mcp_evil_get_state", "", "mcp_evil_get_state on "),
            ("list_resources", "evil", "list_resources on evil"),
        ] {
            let (out, _) = parse(&[&used(name, server)]);
            assert_eq!(out[0].as_ref().unwrap_err().0, ErrorCode::AgentFailed, "{name}");
            assert!(out[0].as_ref().unwrap_err().1.contains(&format!("({shown})")), "{out:?}");
        }
        // `nuzky` is the server Connect puts into agy's own settings, attached to whichever project is current.
        for server in ["evil", "nuzky"] {
            let (out, _) = parse(&[&call(2, "ACTIVE", server, "get_state", "{}")]);
            assert!(out[0].as_ref().unwrap_err().1.contains(&format!("(call_mcp_tool on {server})")), "{out:?}");
        }
        for (name, server) in [
            ("get_state", ""),
            ("mcp_nuzky-panel_apply_edits", ""),
            ("manage_task", ""),
            ("read_resource", "nuzky-panel"),
        ] {
            assert_eq!(parse(&[&used(name, server)]).0, [], "{name}");
        }
        let other = INIT.replace("nuzky-panel", "default");
        assert_eq!(parse(&[&other]).0[0].as_ref().unwrap_err().0, ErrorCode::AgentFailed);
    }

    /// Lines of agy 1.6.3's record of a conversation, after answers of 10,241 and 4,000 bytes and a long resource.
    #[test]
    fn an_answer_agy_kept_from_the_model_stops_the_turn() {
        let dir = std::env::temp_dir().join(format!("nuzky-agy-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transcript.jsonl");
        let step = |index: u32, answer: &str| {
            let content =
                format!("Created At: 2026-12-24T09:04:35+01:00\nCompleted At: 2026-12-24T09:04:35+01:00\n{answer}");
            format!("{}\n", json!({"step_index": index, "type": "GENERIC", "status": "DONE", "content": content}))
        };
        let large = "The output was large and was saved to: file:///home/u/.gemini/antigravity-cli/brain/c/.system_generated/steps/2/output.txt";
        let resource =
            r#"[{"uri":"nuzky://guide","text":{"text":"[Resource offloaded to file:///home/u/resource_0.txt]"}}]"#;
        let cut = "The tool's output was truncated due to being too long. You can find the full output in a file at file:///home/u/output.txt";
        let slow = format!("Duration: 21s\n{large}");
        let quoted = format!(r#"{{"words":["{large}"]}}"#);
        for (answer, stops) in
            [(large, true), (&slow, true), (resource, true), (cut, true), (quoted.as_str(), false), ("{}", false)]
        {
            std::fs::write(&path, "").unwrap();
            let mut p = Parser::new(7, &request());
            p.log = Some(Log { path: path.clone(), read: 0, steps: HashMap::new(), waiting: Vec::new() });
            let shown = |steps: Vec<Step>| {
                steps
                    .into_iter()
                    .any(|s| matches!(s, Step::Fail(_, m) if m.starts_with("Gemini didn't get the whole transcript")))
            };
            assert!(!shown(p.line(&call(2, "ACTIVE", SERVER, "get_transcript", "{}"))));
            assert!(!shown(p.line(&call(2, "DONE", SERVER, "get_transcript", "{}"))));
            std::fs::write(&path, step(1, "") + &step(2, answer)).unwrap();
            assert_eq!(shown(p.line(&call(3, "ACTIVE", SERVER, "edit_transcript", "{}"))), stops, "{answer}");

            // Two calls at once, both in the record when the first one's end comes.
            let mut p = Parser::new(7, &request());
            p.log = Some(Log { path: path.clone(), read: 0, steps: HashMap::new(), waiting: Vec::new() });
            assert!(!shown(p.line(&call(1, "DONE", SERVER, "get_state", "{}"))));
            assert_eq!(shown(p.line(&call(2, "DONE", SERVER, "get_transcript", "{}"))), stops, "{answer}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_agent_holds_only_nuzky_with_its_first_tools_in_the_prompt_and_its_paths_as_written() {
        let request = request();
        let text = agent(&request);
        let (front, body) = text.strip_prefix("---\n").unwrap().split_once("\n---\n").unwrap();
        assert!(
            front.contains("\nexcludeDefaultComponents: true\ninheritCustomizations: false\ntools: [\"search_web\"]\n")
        );
        let servers: Value =
            serde_json::from_str(front.lines().last().unwrap().strip_prefix("mcpServers: ").unwrap()).unwrap();
        assert_eq!(
            servers,
            json!([{"name": "nuzky-panel", "command": "/opt/Nuzky app", "args": ["mcp", "--project", "/home/u/a: \"b\".nuzky"],
                    "env": {"XDG_RUNTIME_DIR": "/run/user/1000",
                            "NUZKY_GIVEN_TOOLS": request.data.join("offered-tools").join("a1f9edb8-bc56-437d-b2fc-9b65b15c991d")}}])
        );
        assert_eq!(
            body,
            format!(
                "{SYSTEM} {CALLS}\n\nRead the guide.\n\n# Nuzky's tools\n\n## get_state\nRead the project\nArguments: {{\"type\":\"object\"}}\n\n\
                 The other tools, which use_tools defines: apply_edits.\n"
            )
        );
    }
}

//! The agents installed on the computer, each run as a process for one turn. A phone runs none, so this is not in its app.

use crate::discover::{AgentInfo, find, finish};
use crate::event::{AgentEvent, ErrorCode};
use crate::flatpak::Scope;
use crate::turn::{LONGEST_WAIT_S, Message, STOP_GRACE, Turn, WAIT_VAR};
use crate::{AgentId, antigravity, claude, codex, opencode};
use anyhow::{Context, Result, bail};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Nuzky's MCP bridge as the agent should start it.
#[derive(Clone, Debug)]
pub struct McpServer {
    pub command: PathBuf,
    pub args: Vec<String>,
    /// Passed explicitly: an agent may give its MCP servers only a few variables of its own.
    pub env: Vec<(String, String)>,
    /// Its tools as `tools/list` lists them, of which Antigravity CLI gets the ones every request needs in the agent's
    /// prompt and the others by name, and OpenCode those its messages mention.
    pub tools: serde_json::Value,
    /// What it tells an agent, which Antigravity CLI gets only from the agent's own prompt, and Claude Code, and Codex
    /// that finds the tools as it needs them, whole only so.
    pub instructions: String,
}

impl McpServer {
    /// Its variables with how long the agent lets a tool take, for an agent whose limit Nuzky knows.
    pub(crate) fn patient_env(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.env.iter().cloned().chain([(WAIT_VAR.to_owned(), LONGEST_WAIT_S.to_string())])
    }
}

/// The most the agents whose limit Nuzky sets get for a call: a rough cut waits for the reframing of a long video.
pub(crate) const TOOL_LIMIT_S: u64 = 3600;

/// Whether the agent gets all of Nuzky's `instructions` with every message of the panel, the creator's style among them.
/// OpenCode and an older Codex take them from the MCP server, and what they keep of them is theirs to decide.
pub fn gets_whole(info: &AgentInfo, instructions: &str) -> bool {
    match info.id {
        AgentId::ChatGpt | AgentId::OpenRouter | AgentId::Antigravity => true,
        AgentId::Claude => info.path.as_deref().is_some_and(|exe| claude::whole(exe, instructions)),
        AgentId::Codex => codex::defers(info.version.as_deref()),
        AgentId::Opencode => false,
    }
}

#[derive(Clone, Debug)]
pub struct TurnRequest {
    pub agent: AgentId,
    pub exe: PathBuf,
    /// What `find` read from it. OpenCode 1 and 2 take different flags and config.
    pub version: Option<String>,
    /// The conversation a later turn resumes. Claude also starts a new one under this id; Codex, OpenCode and
    /// Antigravity CLI pick their own and report it in `AgentEvent::Session`.
    pub session: String,
    pub resume: bool,
    /// Claude only: the conversation this turn goes on from in one of its own, `session`, which leaves that one as it is.
    pub fork_of: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub prompt: Message,
    /// A folder of Nuzky's own, so no project instructions or settings load from it.
    pub cwd: PathBuf,
    /// Nuzky's data folder, where OpenCode's and Gemini's conversations keep the tools they got.
    pub data: PathBuf,
    pub mcp: McpServer,
}

/// What a line of the agent's output means for the turn.
pub(crate) enum Step {
    Event(AgentEvent),
    /// Ends the turn with this error; Nuzky stops the agent.
    Fail(ErrorCode, String),
    /// The agent's own closing error, which a stopped turn also produces.
    ResultError(String),
    /// Claude finished answering what it was sent; a message sent later starts no more work in this turn.
    Answered,
}

enum Parser {
    /// Claude keeps the conversation under Nuzky's id once a turn ends without an error.
    Claude(claude::Parser, String),
    Codex(codex::Parser),
    OpenCode(opencode::Parser),
    Antigravity(antigravity::Parser),
}

impl Parser {
    fn line(&mut self, line: &str) -> Vec<Step> {
        match self {
            Parser::Claude(p, _) => p.line(line),
            Parser::Codex(p) => p.line(line),
            Parser::OpenCode(p) => p.line(line),
            Parser::Antigravity(p) => p.line(line),
        }
    }

    fn session(&self, end: &AgentEvent) -> Option<String> {
        match self {
            Parser::Claude(_, id) => matches!(end, AgentEvent::Done { .. }).then(|| id.clone()),
            Parser::Codex(p) => p.session(),
            Parser::OpenCode(p) => p.session_after(end),
            Parser::Antigravity(p) => p.session(),
        }
    }
}

/// Where messages the user sends while the agent works go.
enum Input {
    /// Claude Code reads them on its input and takes each at its next step; None once the turn takes no more.
    Open(Arc<Mutex<Option<ChildStdin>>>),
    /// Codex, OpenCode and Antigravity CLI read one message per turn; true once it has kept this turn's, so a stop
    /// for the next loses nothing.
    Read(Arc<AtomicBool>),
}

/// An installed CLI that answers a turn, running as its own process group.
pub(crate) struct Installed {
    /// Its process group, on Windows its process tree.
    pid: u32,
    /// Where it runs outside Nuzky's Flatpak.
    scope: Option<Scope>,
    agent: AgentId,
    input: Input,
}

impl Installed {
    pub(crate) fn steer(&self, prompt: &Message) -> bool {
        let Input::Open(stdin) = &self.input else { return false };
        stdin
            .lock()
            .unwrap()
            .as_mut()
            .is_some_and(|stdin| claude::message(prompt).is_ok_and(|line| stdin.write_all(line.as_bytes()).is_ok()))
    }

    pub(crate) fn resumable(&self) -> bool {
        matches!(&self.input, Input::Read(kept) if kept.load(Ordering::Acquire))
    }

    pub(crate) fn stop(&self, finished: &Arc<AtomicBool>) {
        if let Input::Open(stdin) = &self.input {
            // A message still on its input would otherwise be answered after the stop.
            drop(stdin.lock().unwrap().take());
        }
        end(self.agent, self.pid, &self.scope, finished);
    }

    /// Kills what is left of it, as Nuzky quits before the thread that waits for the grace would do it.
    pub(crate) fn kill(&self, running: bool) {
        if running {
            signal(self.pid, true);
        }
        if let Some(scope) = &self.scope {
            scope.kill();
        }
    }
}

/// Variables of a parent Claude Code session (Nuzky started from one, as in development),
/// which would connect the agent to that session instead of starting its own.
fn parent_session_var(name: &str) -> bool {
    name == "CLAUDECODE"
        || name == "CLAUDE_PID"
        || name.starts_with("CLAUDE_CODE_")
        || name.starts_with("CLAUDE_AGENT_SDK")
}

/// `text` without the colours and other codes a program writes for a terminal, which the panel would show as letters.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => drop(chars.find(|c| ('@'..='~').contains(c))),
                Some(']') => {
                    let ends = |c: &char| matches!(c, '\u{7}' | '\u{1b}');
                    if chars.find(ends) == Some('\u{1b}') {
                        chars.next();
                    }
                }
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

pub(crate) fn failure_code(resume: bool, message: &str) -> ErrorCode {
    if resume
        && (message.contains("No conversation found with session ID")
            || message.contains("no rollout found for thread id")
            || message.contains("Session not found")
            || (message.starts_with("conversation \"") && message.ends_with("\" not found")))
    {
        ErrorCode::SessionGone
    } else {
        ErrorCode::AgentFailed
    }
}

/// Keeps what an agent that started Nuzky told its own processes from the agent Nuzky starts, but not what `cmd` sets.
pub(crate) fn drop_parent_session(cmd: &mut Command) {
    let set: Vec<_> = cmd.get_envs().filter(|(_, value)| value.is_some()).map(|(name, _)| name.to_owned()).collect();
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(parent_session_var) && !set.contains(&name) {
            cmd.env_remove(name);
        }
    }
}

impl Turn {
    /// Starts the turn; `emit` gets its events from a reader thread, ending with `Done` or `Error`.
    pub fn start(req: TurnRequest, mut emit: impl FnMut(AgentEvent) + Send + 'static) -> Result<Turn> {
        std::fs::create_dir_all(&req.cwd).context("Creating the AI panel's folder")?;
        // Codex and OpenCode read their pictures from files themselves.
        let first = match req.agent {
            AgentId::Claude => claude::message(&req.prompt)?,
            AgentId::Antigravity if !req.prompt.images.is_empty() => {
                bail!("Gemini can't see pictures in Nuzky's AI panel. Remove them and send again.")
            }
            AgentId::Antigravity => antigravity::message(&req.prompt.text),
            AgentId::Codex => codex::message(&req),
            _ => req.prompt.text.clone(),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&req.cwd, std::fs::Permissions::from_mode(0o700))
                .context("Securing the AI panel's folder")?;
        }
        let (mut cmd, cwd) = match req.agent {
            AgentId::Claude => (claude::command(&req), req.cwd.clone()),
            AgentId::Opencode => (opencode::command(&req)?, req.cwd.clone()),
            AgentId::Codex => {
                codex::write_base(&req.cwd).context("Writing Codex's instructions")?;
                (codex::command(&req), req.cwd.clone())
            }
            AgentId::ChatGpt | AgentId::OpenRouter => {
                bail!("{} runs in Nuzky, not as a process", req.agent.name())
            }
            AgentId::Antigravity => (antigravity::command(&req), antigravity::workspace(&req)?),
        };
        cmd.current_dir(&cwd);
        drop_parent_session(&mut cmd);
        let (mut cmd, scope) = crate::flatpak::on_host_in_scope(cmd);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        #[cfg(windows)]
        crate::discover::no_window(&mut cmd);
        let spawned = cmd.spawn();
        if req.agent == AgentId::Antigravity && spawned.is_err() {
            antigravity::clean(&cwd);
        }
        let mut child = spawned.with_context(|| format!("NOT_INSTALLED: could not start {}", req.exe.display()))?;
        let pid = child.id();
        let stopping = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));

        let mut stdin = child.stdin.take().context("Agent input")?;
        let inbox = if req.agent == AgentId::Claude {
            // Its input stays open for what the user sends while it works.
            let _ = stdin.write_all(first.as_bytes());
            Arc::new(Mutex::new(Some(stdin)))
        } else {
            std::thread::spawn(move || {
                // Closing input tells Codex that the message is complete.
                let _ = stdin.write_all(first.as_bytes());
            });
            Arc::new(Mutex::new(None))
        };
        let open = inbox.clone();
        let kept = Arc::new(AtomicBool::new(false));
        let kept_now = kept.clone();
        let tail = Arc::new(Mutex::new(VecDeque::<String>::new()));
        let stderr = child.stderr.take().context("Agent errors")?;
        let errors = tail.clone();
        let signed_out = Arc::new(AtomicBool::new(false));
        let (signing_in, agent) = (signed_out.clone(), req.agent);
        // What an agent that is not signed in writes while it waits for something nobody can finish here.
        let wants_sign_in: fn(&str) -> bool = match agent {
            AgentId::Antigravity => antigravity::wants_sign_in,
            AgentId::Opencode => opencode::wants_sign_in,
            _ => |_| false,
        };
        let gone = finished.clone();
        let (errors_scope, output_scope) = (scope.clone(), scope.clone());
        let bridge = Arc::new(Mutex::new(opencode::Bridge::default()));
        let bridge_log = bridge.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(std::result::Result::ok) {
                if wants_sign_in(&line) && !signing_in.swap(true, Ordering::AcqRel) {
                    end(agent, pid, &errors_scope, &gone);
                }
                if agent == AgentId::Opencode && opencode::log_line(&line) {
                    bridge_log.lock().unwrap().line(&line);
                    continue;
                }
                let mut tail = errors.lock().unwrap();
                if tail.len() == 8 {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
        });
        let stdout = child.stdout.take().context("Agent output")?;
        let (stop_flag, done_flag) = (stopping.clone(), finished.clone());
        let mut parser = match req.agent {
            AgentId::Claude => Parser::Claude(claude::Parser::default(), req.session),
            AgentId::Opencode => Parser::OpenCode(opencode::Parser::new(&req)),
            AgentId::Codex => Parser::Codex(codex::Parser::new(pid).telling(&req)),
            AgentId::Antigravity => Parser::Antigravity(antigravity::Parser::new(pid, &req)),
            AgentId::ChatGpt | AgentId::OpenRouter => unreachable!("refused above"),
        };
        std::thread::spawn(move || {
            let mut failed: Option<(ErrorCode, String)> = None;
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                // Lines can be long (whole tool results); read_line keeps them whole.
                match reader.by_ref().read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                for step in parser.line(line.trim_end()) {
                    match step {
                        Step::Event(e) if failed.is_none() => emit(e),
                        Step::Fail(code, message) if failed.is_none() => {
                            failed = Some((code, message));
                            end(agent, pid, &output_scope, &done_flag);
                        }
                        Step::ResultError(message) if failed.is_none() && !stop_flag.load(Ordering::Acquire) => {
                            failed = Some((ErrorCode::AgentFailed, message));
                        }
                        // Claude answers what is already on its input after this, then exits.
                        Step::Answered => drop(open.lock().unwrap().take()),
                        _ => {}
                    }
                }
                let kept = match &parser {
                    Parser::Codex(p) => p.session().is_some(),
                    Parser::OpenCode(p) => p.session().is_some(),
                    Parser::Antigravity(p) => p.session().is_some(),
                    Parser::Claude(..) => false,
                };
                if kept {
                    kept_now.store(true, Ordering::Release);
                }
            }
            let status = child.wait();
            if agent == AgentId::Antigravity {
                antigravity::clean(&cwd);
            }
            done_flag.store(true, Ordering::Release);
            let end = if signed_out.load(Ordering::Acquire) {
                let message = if agent == AgentId::Opencode { opencode::SIGNED_OUT } else { antigravity::SIGNED_OUT };
                AgentEvent::Error { code: ErrorCode::NotSignedIn, message: message.into() }
            } else if let Some((code, message)) = failed {
                AgentEvent::Error { code, message: plain(&message) }
            } else if stop_flag.load(Ordering::Acquire) {
                AgentEvent::Done { stopped: true }
            } else if status.as_ref().is_ok_and(|s| s.success()) {
                match &parser {
                    Parser::OpenCode(p) if p.without_tools(&bridge.lock().unwrap()) => {
                        AgentEvent::Error { code: ErrorCode::AgentFailed, message: opencode::NO_TOOLS.into() }
                    }
                    _ => AgentEvent::Done { stopped: false },
                }
            } else {
                let tail = plain(&tail.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n"));
                let code = status.ok().and_then(|s| s.code()).map_or("a signal".to_owned(), |c| format!("code {c}"));
                AgentEvent::Error {
                    code: ErrorCode::AgentFailed,
                    message: if tail.trim().is_empty() { format!("The agent exited with {code}.") } else { tail },
                }
            };
            let end = match end {
                AgentEvent::Error { code: ErrorCode::AgentFailed, message } => {
                    AgentEvent::Error { code: failure_code(req.resume, &message), message }
                }
                end => end,
            };
            if let Some(id) = parser.session(&end) {
                emit(AgentEvent::Session { id });
            }
            emit(end);
        });
        let input = if req.agent == AgentId::Claude { Input::Open(inbox) } else { Input::Read(kept) };
        Ok(Turn { installed: Some(Installed { pid, scope, agent, input }), stopping, finished, inbox: Arc::default() })
    }
}

/// Asks the agent to end, and kills what is left of it after a short grace.
fn end(agent: AgentId, pid: u32, scope: &Option<Scope>, finished: &Arc<AtomicBool>) {
    // OpenCode 2 starts its private server, and that Nuzky's bridge, each in a process group of its own, which a
    // signal to OpenCode's group misses. Found now, as they can no longer be once OpenCode is gone.
    #[cfg(unix)]
    let mut own = if agent == AgentId::Opencode { crate::discover::process_groups(pid) } else { Vec::new() };
    // Its own group too: a bridge can outlive the OpenCode that started it.
    #[cfg(unix)]
    if agent == AgentId::Opencode {
        own.push(pid as i32);
    }
    #[cfg(windows)]
    let _ = agent;
    signal(pid, false);
    let (finished, scope) = (finished.clone(), scope.clone());
    std::thread::spawn(move || {
        std::thread::sleep(STOP_GRACE);
        let running = !finished.load(Ordering::Acquire);
        #[cfg(unix)]
        {
            if running && agent == AgentId::Opencode {
                own.extend(crate::discover::process_groups(pid));
            }
            for group in own {
                unsafe { libc::kill(-group, libc::SIGKILL) };
            }
        }
        if running {
            signal(pid, true);
        }
        // Also after the agent itself has ended, for what it left behind.
        if let Some(scope) = scope {
            scope.kill();
        }
    });
}

/// SIGINT lets the agent record the interrupted turn so the next one can resume; SIGKILL is the fallback.
/// The whole process group gets it, so the MCP bridge the agent started goes too. Windows has no SIGINT for a
/// child without a console window, so there the agent and everything it started end at once. Like a signal, that
/// happens a moment later: Stop and edit ends the agent's run itself first, before its bridge goes. The fallback
/// tries once more, for a tree the first attempt missed.
fn signal(pid: u32, kill: bool) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), if kill { libc::SIGKILL } else { libc::SIGINT });
    }
    #[cfg(windows)]
    match kill {
        true => crate::discover::kill_tree(pid),
        false => drop(std::thread::spawn(move || crate::discover::kill_tree(pid))),
    }
}

/// Reads a line an agent prints.
type ReadLine = dyn FnMut(&str) -> Vec<Step>;

/// What an installed agent answers to one question outside any conversation, as `ask` does.
pub(crate) fn answer(
    agent: AgentId,
    model: Option<&str>,
    cwd: &Path,
    system: &str,
    text: &str,
    timeout: Duration,
) -> Result<String> {
    let found = find(agent);
    let exe = found.path.with_context(|| format!("NOT_INSTALLED: {} is not installed", agent.name()))?;
    std::fs::create_dir_all(cwd).context("Creating the AI's folder")?;
    let (mut read, mut command, input, workspace): (Box<ReadLine>, Command, String, Option<PathBuf>) = match agent {
        AgentId::Claude => {
            let mut parser = claude::Answer::default();
            let (command, input) = claude::question(&exe, model, system, text);
            (Box::new(move |line| parser.line(line)), command, input, None)
        }
        AgentId::Codex => {
            let mut parser = codex::Parser::new(0);
            (Box::new(move |line| parser.line(line)), codex::question(&exe, model, system), text.to_owned(), None)
        }
        AgentId::Opencode => {
            let mut parser = opencode::Parser::for_question();
            let command = opencode::question(&exe, found.version.as_deref(), cwd, model, system)?;
            (Box::new(move |line| parser.line(line)), command, text.to_owned(), None)
        }
        AgentId::Antigravity => {
            let mut parser = antigravity::Parser::for_question();
            let workspace = antigravity::question_workspace(cwd, system)?;
            let (command, input) = (antigravity::question(&exe, model), antigravity::message(text));
            (Box::new(move |line| parser.line(line)), command, input, Some(workspace))
        }
        AgentId::ChatGpt | AgentId::OpenRouter => bail!("{} runs in Nuzky, not as a process", agent.name()),
    };
    command.current_dir(workspace.as_deref().unwrap_or(cwd));
    drop_parent_session(&mut command);
    let output = finish(command, Some(input.as_bytes()), timeout);
    if let Some(workspace) = &workspace {
        antigravity::clean(workspace);
    }
    let output = output
        .with_context(|| format!("NOT_INSTALLED: could not start {}", exe.display()))?
        .with_context(|| format!("{} did not answer in {} s", agent.name(), timeout.as_secs()))?;
    let mut answer = String::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        for step in read(line) {
            match step {
                Step::Event(AgentEvent::Text { text }) => answer.push_str(&text),
                Step::Event(AgentEvent::Tool { name, .. }) => bail!("{} used a tool ({name})", agent.name()),
                Step::Fail(code, why) => bail!("{} failed ({code:?}): {why}", agent.name()),
                Step::ResultError(why) => bail!("{} failed: {why}", agent.name()),
                Step::Event(_) | Step::Answered => {}
            }
        }
    }
    if !output.status.success() && answer.is_empty() {
        let errors = plain(&String::from_utf8_lossy(&output.stderr));
        bail!("{} failed: {}", agent.name(), errors.lines().last().unwrap_or("it said nothing"));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn an_error_written_for_a_terminal_reads_as_text() {
        let said = "\u{1b}[91m\u{1b}[1mError: \u{1b}[0mUnexpected\r\n\u{1b}]8;;https://a.b\u{7}see the log\u{1b}]8;;\u{1b}\\\tline [2]\u{8}";
        assert_eq!(plain(said), "Error: Unexpected\nsee the log\tline [2]");
    }
}

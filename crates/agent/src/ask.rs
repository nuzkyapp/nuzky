//! One question to the user's AI outside any conversation: text in, text out, without a tool, a project or a chat to
//! resume. The same agents as the AI panel's answer it, on the same sign-in.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::chatgpt::{ChatGptRequest, Tools};
use crate::discover::{AgentId, find, finish};
use crate::event::AgentEvent;
use crate::turn::{Step, Turn, drop_parent_session};
use crate::{ClaudeRequest, Service, antigravity, claude, codex, opencode};

/// The AI that answers, with the model chosen for it.
#[derive(Clone)]
pub enum Asked {
    /// An agent installed on this computer. `cwd` is an empty folder of Nuzky's own.
    Installed {
        agent: AgentId,
        model: Option<String>,
        cwd: PathBuf,
    },
    ChatGpt {
        api: String,
        model: String,
        token: Arc<dyn Fn(bool) -> Result<String> + Send + Sync>,
    },
    ClaudeApi {
        service: Service,
        api: String,
        key: String,
        model: String,
    },
}

impl Asked {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Installed { agent, .. } => agent.name(),
            Self::ChatGpt { .. } => AgentId::ChatGpt.name(),
            Self::ClaudeApi { service, .. } => service.name(),
        }
    }
}

/// What the AI answers to `text` with `system` as its instructions; an error says why it did not within `timeout`.
pub fn ask(who: &Asked, system: &str, text: &str, timeout: Duration) -> Result<String> {
    let answer = match who {
        Asked::Installed { agent, model, cwd } => installed(*agent, model.as_deref(), cwd, system, text, timeout)?,
        Asked::ChatGpt { api, model, token } => in_nuzky(timeout, |emit| {
            let (api, model, token) = (api.clone(), model.clone(), token.clone());
            let (guide, prompt) = (system.to_owned(), text.into());
            let (tools, history, run) = (Value::Null, Arc::default(), Arc::new(NoTools));
            Turn::chatgpt(ChatGptRequest { api, model, effort: None, guide, tools, prompt, history, token, run }, emit)
        })?,
        Asked::ClaudeApi { service, api, key, model } => in_nuzky(timeout, |emit| {
            let (service, api, key, model) = (*service, api.clone(), key.clone(), model.clone());
            let (guide, prompt) = (system.to_owned(), text.into());
            let (tools, history, run) = (Value::Null, Arc::default(), Arc::new(NoTools));
            let effort = None;
            Turn::claude_api(
                ClaudeRequest { service, api, key, model, effort, guide, tools, prompt, history, run },
                emit,
            )
        })?,
    };
    if answer.trim().is_empty() {
        bail!("{} answered nothing", who.name());
    }
    Ok(answer)
}

struct NoTools;

impl Tools for NoTools {
    fn call(&self, name: &str, _: Value) -> Value {
        serde_json::json!({"isError": true, "content": [{"type": "text", "text": format!("There is no tool {name}.")}]})
    }

    fn end(&self) -> Result<()> {
        Ok(())
    }
}

/// Reads a line an agent prints.
type Read = dyn FnMut(&str) -> Vec<Step>;

fn installed(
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
    let (mut read, mut command, input, workspace): (Box<Read>, Command, String, Option<PathBuf>) = match agent {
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
        let errors = crate::turn::plain(&String::from_utf8_lossy(&output.stderr));
        bail!("{} failed: {}", agent.name(), errors.lines().last().unwrap_or("it said nothing"));
    }
    Ok(answer)
}

/// Runs a turn that answers in Nuzky and gives back its words.
fn in_nuzky(
    timeout: Duration,
    start: impl FnOnce(Box<dyn FnMut(AgentEvent) + Send>) -> Result<Turn>,
) -> Result<String> {
    let (send, events) = mpsc::channel();
    let send = Mutex::new(send);
    let turn = start(Box::new(move |event| drop(send.lock().unwrap().send(event))))?;
    let deadline = Instant::now() + timeout;
    let mut answer = String::new();
    loop {
        match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(AgentEvent::Text { text }) => answer.push_str(&text),
            Ok(AgentEvent::Done { .. }) => return Ok(answer),
            Ok(AgentEvent::Error { message, .. }) => bail!("{message}"),
            Ok(_) => {}
            Err(_) => {
                turn.stop();
                bail!("the AI did not answer in {} s", timeout.as_secs());
            }
        }
    }
}

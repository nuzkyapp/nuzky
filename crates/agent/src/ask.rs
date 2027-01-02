//! One question to the user's AI outside any conversation: text in, text out, without a tool, a project or a chat to
//! resume. The same agents as the AI panel's answer it, on the same sign-in.

#[cfg(not(any(target_os = "ios", target_os = "android")))]
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde_json::Value;

use crate::chatgpt::{ChatGptRequest, Tools};
use crate::event::AgentEvent;
use crate::turn::Turn;
use crate::{AgentId, ClaudeRequest, Service};

/// The AI that answers, with the model chosen for it.
#[derive(Clone)]
pub enum Asked {
    /// An agent installed on this computer. `cwd` is an empty folder of Nuzky's own.
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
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
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            Self::Installed { agent, .. } => agent.name(),
            Self::ChatGpt { .. } => AgentId::ChatGpt.name(),
            Self::ClaudeApi { service, .. } => service.name(),
        }
    }
}

/// What the AI answers to `text` with `system` as its instructions; an error says why it did not within `timeout`.
pub fn ask(who: &Asked, system: &str, text: &str, timeout: Duration) -> Result<String> {
    let answer = match who {
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        Asked::Installed { agent, model, cwd } => {
            crate::installed::answer(*agent, model.as_deref(), cwd, system, text, timeout)?
        }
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
                ClaudeRequest { service, api, key, model, effort, guide, tools, prompt, session: None, history, run },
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

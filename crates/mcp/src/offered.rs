//! The tools `nuzky mcp` lists to an agent of the panel that takes a changed list in the middle of a message: the ones
//! every request needs, and each other one once an answer names it, as `nuzky_agent`'s own turns offer them. A client
//! sends the list with every request. See docs/AI-ARCHITECTURE.md, What a request costs.
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use rmcp::{Peer, RoleServer, model::Tool};
use serde_json::Value;
use tokio::sync::Notify;

/// How long an answer that brings new tools waits for the agent to read the list again.
const READ_AGAIN: Duration = Duration::from_secs(2);
/// For the list to reach the agent before the answer, both of which go out on their own.
const LIST_FIRST: Duration = Duration::from_millis(100);

pub(crate) struct Offered {
    /// Where the conversation's list is kept, as each of its messages is served by a process of its own.
    file: PathBuf,
    names: Mutex<BTreeSet<String>>,
    listed: Notify,
}

impl Offered {
    /// The list the panel keeps for this conversation; none when it keeps none, and every tool is listed.
    pub(crate) fn of_the_conversation() -> Option<Offered> {
        let file = PathBuf::from(std::env::var_os(nuzky_agent::OFFERED_VAR)?);
        let names = std::fs::read_to_string(&file).ok()?.lines().map(str::to_owned).collect();
        Some(Offered { file, names: Mutex::new(names), listed: Notify::new() })
    }

    pub(crate) fn list(&self, tools: &[Tool]) -> Vec<Tool> {
        let names = self.names.lock().unwrap();
        let listed = tools.iter().filter(|tool| crate::ALWAYS.contains(&&*tool.name) || names.contains(&*tool.name));
        self.listed.notify_waiters();
        listed.cloned().collect()
    }

    /// Adds the tools the call and its answer name, and has the agent read the list before it gets the answer.
    pub(crate) async fn add(&self, tools: &[Tool], called: &str, answer: &Value, peer: &Peer<RoleServer>) {
        let known = tools.iter().map(|tool| &*tool.name).filter(|name| !crate::ALWAYS.contains(name));
        let mut found = nuzky_agent::tools_named(answer, known.clone());
        found.extend(known.filter(|name| *name == called));
        let listed = self.listed.notified();
        tokio::pin!(listed);
        {
            let mut names = self.names.lock().unwrap();
            // Under the lock `list` answers with too, so a list from before does not count.
            listed.as_mut().enable();
            let before = names.len();
            names.extend(found.into_iter().map(str::to_owned));
            if names.len() == before {
                return;
            }
            let kept = names.iter().map(|name| format!("{name}\n")).collect::<String>();
            // Without the file the next message lists every tool.
            if nuzky_agent::keep_offered(&self.file, &kept).is_err() {
                let _ = std::fs::remove_file(&self.file);
            }
        }
        if peer.notify_tool_list_changed().await.is_ok() && tokio::time::timeout(READ_AGAIN, listed).await.is_ok() {
            tokio::time::sleep(LIST_FIRST).await;
        }
    }
}

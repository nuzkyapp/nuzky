//! The tools each conversation of the panel's OpenCode and Gemini got so far, in a file `nuzky mcp` reads (`OFFERED_VAR`,
//! `GIVEN_VAR`).
use crate::installed::TurnRequest;
use crate::offer::named;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// The list of each conversation since Nuzky started, by the agent's own id of it.
static LISTS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Mutex::default);

/// Where the list of the turn's conversation is kept, as each message has a `nuzky mcp` of its own. None for a
/// conversation Nuzky lost track of, as after it was started again: it gets every tool, since it has read topics whose
/// tools it would miss.
pub(crate) fn list(req: &TurnRequest) -> Option<PathBuf> {
    if req.resume {
        return LISTS.lock().unwrap().get(&req.session).filter(|list| list.is_file()).cloned();
    }
    Some(req.cwd.join("offered-tools").join(&req.session))
}

/// Starts the list of a new conversation and adds the tools the message names, which `nuzky mcp` does not see.
pub(crate) fn start(req: &TurnRequest, list: Option<PathBuf>) -> std::io::Result<()> {
    let Some(list) = list else { return Ok(()) };
    std::fs::create_dir_all(req.cwd.join("offered-tools"))?;
    let mut names = if req.resume { std::fs::read_to_string(&list)? } else { String::new() };
    let tools = req.mcp.tools.as_array().into_iter().flatten().filter_map(|tool| tool["name"].as_str());
    for name in named(&Value::from(req.prompt.text.as_str()), tools) {
        if !names.lines().any(|known| known == name) {
            names += &format!("{name}\n");
        }
    }
    std::fs::write(list, names)
}

/// Where the list of a Gemini conversation is kept. One Nuzky lost track of starts an empty list: `nuzky mcp` then gives
/// a tool's definition again before the tool runs.
pub(crate) fn given(req: &TurnRequest) -> PathBuf {
    let known = LISTS.lock().unwrap().get(&req.session).cloned();
    known.unwrap_or_else(|| req.cwd.join("offered-tools").join(&req.session))
}

pub(crate) fn start_given(req: &TurnRequest) -> std::io::Result<()> {
    std::fs::create_dir_all(req.cwd.join("offered-tools"))?;
    let goes_on = req.resume && LISTS.lock().unwrap().contains_key(&req.session);
    if goes_on { Ok(()) } else { std::fs::write(given(req), "") }
}

pub(crate) fn remember(conversation: &str, list: &Path) {
    LISTS.lock().unwrap().insert(conversation.to_owned(), list.to_owned());
}

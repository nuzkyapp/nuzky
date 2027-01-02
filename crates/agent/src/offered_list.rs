//! The tools each conversation of the panel's OpenCode and Gemini got so far, in a file `nuzky mcp` reads (`OFFERED_VAR`,
//! `GIVEN_VAR`). It is kept in Nuzky's data, so a chat goes on with its tools after Nuzky was started again, and not with
//! the project's chats, whose folder keeps an empty project.
use crate::installed::TurnRequest;
use crate::offer::{keep_offered, named};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn folder(req: &TurnRequest) -> PathBuf {
    req.data.join("offered-tools")
}

fn create_folder(req: &TurnRequest) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder(req))
}

/// The file that names the list of `conversation`, the agent's own id of it, which may come only once the list is in use.
fn pointer(folder: &Path, conversation: &str) -> Option<PathBuf> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    (!conversation.is_empty() && conversation.chars().all(plain)).then(|| folder.join(format!("{conversation}.list")))
}

/// Where the list of the turn's conversation is kept, as each message has a `nuzky mcp` of its own. None for a
/// conversation without one, such as one from before Nuzky kept them: it gets every tool, since it has read topics whose
/// tools it would miss.
pub(crate) fn list(req: &TurnRequest) -> Option<PathBuf> {
    let folder = folder(req);
    if req.resume {
        let list = std::fs::read_to_string(pointer(&folder, &req.session)?).ok()?;
        return Some(folder.join(list)).filter(|list| list.is_file());
    }
    Some(folder.join(&req.session))
}

/// Starts the list of a new conversation and adds the tools the message names, which `nuzky mcp` does not see.
pub(crate) fn start(req: &TurnRequest, list: Option<PathBuf>) -> std::io::Result<()> {
    let Some(list) = list else { return Ok(()) };
    create_folder(req)?;
    let mut names = if req.resume { std::fs::read_to_string(&list)? } else { String::new() };
    let tools = req.mcp.tools.as_array().into_iter().flatten().filter_map(|tool| tool["name"].as_str());
    for name in named(&Value::from(req.prompt.text.as_str()), tools) {
        if !names.lines().any(|known| known == name) {
            names += &format!("{name}\n");
        }
    }
    keep_offered(&list, &names)
}

/// Where the list of a Gemini conversation is kept. One without a list starts an empty one: `nuzky mcp` then gives a
/// tool's definition again before the tool runs.
pub(crate) fn given(req: &TurnRequest) -> PathBuf {
    list(req).unwrap_or_else(|| folder(req).join(&req.session))
}

pub(crate) fn start_given(req: &TurnRequest) -> std::io::Result<()> {
    create_folder(req)?;
    if req.resume && list(req).is_some() { Ok(()) } else { keep_offered(&given(req), "") }
}

/// Without the pointer the conversation's next message gets every tool.
pub(crate) fn remember(conversation: &str, list: &Path) {
    if let (Some(folder), Some(name)) = (list.parent(), list.file_name())
        && let Some(pointer) = pointer(folder, conversation)
    {
        let _ = std::fs::write(pointer, name.as_encoded_bytes());
    }
}

//! Which of Nuzky's tools a request of the panel's own ChatGPT and Claude turns offers, and `nuzky mcp` to the panel's
//! OpenCode. Every request sends its tools
//! again, so it sends the ones every request needs (`_meta["nuzky/always"]`) and each other tool once the conversation
//! names it: in a guide topic the agent read, a message, a tool's answer or a call. See docs/AI-ARCHITECTURE.md, What a
//! request costs.
use crate::turn::TurnRequest;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// The tools of `catalog`, MCP's `tools/list`, that the next request of `conversation` offers, in catalog order.
pub(crate) fn offered(catalog: &Value, conversation: &[Value]) -> Vec<Value> {
    let mut words = HashSet::new();
    conversation.iter().for_each(|item| collect(item, &mut words));
    catalog
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| {
            tool["_meta"]["nuzky/always"] == true || tool["name"].as_str().is_some_and(|name| words.contains(name))
        })
        .cloned()
        .collect()
}

/// The tools of `names` that `answer`, a tool's result as JSON, names.
pub fn named<'a>(answer: &Value, names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut words = HashSet::new();
    collect(answer, &mut words);
    names.filter(|name| words.contains(name)).collect()
}

/// Set for `nuzky mcp`: the file with the tools the conversation got besides the ones every request needs, one name a
/// line. Without it every tool is listed.
pub const OFFERED_VAR: &str = "NUZKY_OFFERED_TOOLS";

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

pub(crate) fn remember(conversation: &str, list: &Path) {
    LISTS.lock().unwrap().insert(conversation.to_owned(), list.to_owned());
}

/// Every word of the conversation's text, a call's name included, leaving out reasoning, pictures and ids.
fn collect<'a>(value: &'a Value, words: &mut HashSet<&'a str>) {
    match value {
        Value::String(text) => {
            words
                .extend(text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|word| !word.is_empty()));
        }
        Value::Array(values) => values.iter().for_each(|value| collect(value, words)),
        Value::Object(object) => {
            let kind = object.get("type").and_then(Value::as_str);
            if matches!(kind, Some("reasoning" | "thinking" | "redacted_thinking" | "image" | "input_image")) {
                return;
            }
            for (key, value) in object {
                if !matches!(
                    key.as_str(),
                    "encrypted_content" | "signature" | "data" | "image_url" | "id" | "call_id" | "tool_use_id"
                ) {
                    collect(value, words);
                }
            }
        }
        _ => {}
    }
}

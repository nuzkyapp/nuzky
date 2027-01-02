//! Long answers in parts, for an agent whose client hands its model only short ones: Antigravity CLI keeps a longer one
//! in a file the AI panel's agent cannot open (docs/research/2026-12-24-gemini-long-answers.md). Every other client gets
//! each answer whole and is never offered `read_more`.
use std::sync::Mutex;

use anyhow::{Context, Result};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::given::Given;

/// Set by the AI panel for a client that hands on only answers up to this many bytes.
pub const LIMIT_VAR: &str = "NUZKY_ANSWER_BYTES";

pub(crate) const READ_MORE: &str = "read_more";

/// Room for the line that says which part it is, and for the one agy puts before a slow answer.
const NOTE_BYTES: usize = 500;

#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadMore {
    /// The number the first part gave the answer.
    answer: usize,
    /// From 1.
    part: usize,
}

pub(crate) fn tool() -> Result<Tool> {
    let mut schema = schemars::schema_for!(ReadMore).to_value();
    crate::slim(&mut schema);
    Ok(Tool::new(
        READ_MORE,
        "Read another part of an answer that came in parts. Read all of them, several calls in one step, before you act on the answer: until then Nuzky refuses edits.",
        schema.as_object().context("Tool schema must be an object")?.clone(),
    ))
}

/// The tools of a client that gets long answers in parts and definitions as it works, as `tool_list` lists them.
pub fn tool_list() -> Result<Value> {
    let mut tools = crate::tool_list()?;
    for own in [tool()?, crate::given::tool()?] {
        let mut own = serde_json::to_value(own)?;
        own["_meta"]["nuzky/always"] = Value::Bool(true);
        tools.as_array_mut().context("Tools must be a list")?.push(own);
    }
    Ok(tools)
}

struct Answer {
    of: String,
    parts: Vec<String>,
    unread: Vec<usize>,
    /// Whether edits wait until all of it is read; what the agent opened as a resource holds none back.
    holds_edits: bool,
    /// The tools it defines.
    gives: Vec<String>,
}

pub(crate) struct Parts {
    limit: usize,
    answers: Mutex<Vec<Answer>>,
    pub given: Option<Given>,
}

/// `text` cut into pieces of at most `most` bytes, after a line or a comma where one is near the end of the piece.
fn split(mut text: &str, most: usize) -> Vec<String> {
    let mut parts = Vec::new();
    while text.len() > most {
        let end = text.floor_char_boundary(most);
        let near = text.floor_char_boundary(end - end / 4);
        let cut = ['\n', ',', ' '].iter().find_map(|c| text[near..end].rfind(*c)).map_or(end, |at| near + at + 1);
        parts.push(text[..cut].to_owned());
        text = &text[cut..];
    }
    parts.push(text.to_owned());
    parts
}

fn list(parts: &[usize]) -> String {
    parts.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
}

impl Parts {
    pub fn from_env() -> Option<Parts> {
        let limit: usize = std::env::var(LIMIT_VAR).ok()?.parse().ok()?;
        (limit > 2 * NOTE_BYTES).then(|| Parts {
            limit,
            answers: Mutex::default(),
            given: Given::of_the_conversation(),
        })
    }

    fn read_whole(&self, defined: Vec<String>) {
        if let Some(given) = self.given.as_ref().filter(|_| !defined.is_empty()) {
            given.add(defined);
        }
    }

    /// `result`, which defines the tools `gives`, as it is when it fits, else its first part and how to read the others.
    pub fn first(&self, of: &str, mut result: CallToolResult, gives: Vec<String>) -> CallToolResult {
        let texts: Vec<&str> = result.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.as_str()).collect();
        let text = texts.join("\n");
        if text.len() <= self.limit - NOTE_BYTES {
            self.read_whole(gives);
            return result;
        }
        let parts = split(&text, self.limit - NOTE_BYTES);
        let count = parts.len();
        let mut answers = self.answers.lock().unwrap();
        let answer = answers.len() + 1;
        let first = format!(
            "[Nuzky] Part 1 of {count} of answer {answer}, which is too long to come at once. Before you act on it, read \
             parts 2 to {count} with {READ_MORE}, answer {answer}, all in one step. Each goes on exactly where the one \
             before it ends.\n\n{}",
            parts[0]
        );
        answers.push(Answer { of: of.to_owned(), parts, unread: (2..=count).collect(), holds_edits: true, gives });
        result.content.retain(|c| c.as_text().is_none());
        result.content.insert(0, ContentBlock::text(first));
        result.structured_content = None;
        result
    }

    /// What a resource says when it is too long: where its parts are. agy counts a resource's text with its JSON escapes,
    /// so no part comes along.
    pub fn resource(&self, uri: &str, text: String) -> String {
        if serde_json::to_string(&text).map_or(usize::MAX, |json| json.len()) <= self.limit - NOTE_BYTES {
            return text;
        }
        let parts = split(&text, self.limit - NOTE_BYTES);
        let count = parts.len();
        let mut answers = self.answers.lock().unwrap();
        let unread = (1..=count).collect();
        answers.push(Answer { of: uri.to_owned(), parts, unread, holds_edits: false, gives: Vec::new() });
        format!(
            "[Nuzky] {uri} is too long to come at once. Read parts 1 to {count} with {READ_MORE}, answer {}.",
            answers.len()
        )
    }

    pub fn read(&self, arguments: Value) -> CallToolResult {
        let failed = |message: String| CallToolResult::error(vec![ContentBlock::text(message)]);
        let ReadMore { answer, part } = match serde_json::from_value(arguments) {
            Ok(asked) => asked,
            Err(e) => return failed(format!("INVALID_ARGUMENTS: {e}")),
        };
        let mut answers = self.answers.lock().unwrap();
        let Some(kept) = answer.checked_sub(1).and_then(|i| answers.get_mut(i)) else {
            return failed(format!(
                "ANSWER_GONE: Nuzky keeps an answer's parts only while you answer one message, and there is no answer {answer} in this one. Call the tool that gave it again."
            ));
        };
        let count = kept.parts.len();
        let Some(text) = part.checked_sub(1).and_then(|i| kept.parts.get(i)) else {
            return failed(format!("INVALID_ARGUMENTS: answer {answer} has parts 1 to {count}"));
        };
        let text = format!("[Nuzky] Part {part} of {count} of answer {answer} ({}).\n\n{text}", kept.of);
        kept.unread.retain(|unread| *unread != part);
        if kept.unread.is_empty() {
            self.read_whole(std::mem::take(&mut kept.gives));
        }
        CallToolResult::success(vec![ContentBlock::text(text)])
    }

    /// Why `tool` may not run yet, with the tools the refusal defines: it would change something after an answer the
    /// agent has read only a part of, or the agent has not read what it does and takes.
    pub fn refuse(&self, tools: &[Tool], tool: &str, arguments: &Value) -> Option<(CallToolResult, Vec<String>)> {
        // They only close or take back what is already there, so an agent can always stop.
        let changes = !matches!(tool, "end_run" | "undo_run" | "undo_to" | "resolve_recovery")
            && crate::rules::find(tool).is_some_and(|rules| !rules.reads(arguments));
        let answers = self.answers.lock().unwrap();
        let waits = |a: &Answer| {
            !a.unread.is_empty() && (a.holds_edits && changes || a.gives.iter().any(|defined| defined == tool))
        };
        if let Some((i, answer)) = answers.iter().enumerate().find(|(_, a)| waits(a)) {
            let refused = CallToolResult::error(vec![ContentBlock::text(format!(
                "ANSWER_UNREAD: you have read only a part of what {} answered, so nothing was changed. Read answer {}, part {} with {READ_MORE}, then call {tool} again.",
                answer.of,
                i + 1,
                list(&answer.unread)
            ))]);
            return Some((refused, Vec::new()));
        }
        let refused = self.given.as_ref()?.refuse(tools, tool)?;
        Some((refused, vec![tool.to_owned()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_put_together_are_the_answer_and_each_fits() {
        let spoken = "Příliš žluťoučký kůň, úpěl ďábelské ódy.\n".repeat(900);
        for text in [spoken.as_str(), &"ř".repeat(20_001), &"{\"a\":1},".repeat(4_000)] {
            let parts = split(text, 1_001);
            assert_eq!(parts.concat(), text);
            assert!(parts.iter().all(|p| !p.is_empty() && p.len() <= 1_001));
        }
    }
}

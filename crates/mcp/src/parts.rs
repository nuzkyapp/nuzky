//! Long answers in parts, for an agent whose client hands its model only short ones: Antigravity CLI keeps a longer one
//! in a file the AI panel's agent cannot open (docs/research/2026-12-24-gemini-long-answers.md). Every other client gets
//! each answer whole and is never offered `read_more`.
use std::sync::Mutex;

use anyhow::{Context, Result};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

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

/// The tools of a client that gets long answers in parts, as `tool_list` lists them.
pub fn tool_list() -> Result<Value> {
    let mut tools = crate::tool_list()?;
    tools.as_array_mut().context("Tools must be a list")?.push(serde_json::to_value(tool()?)?);
    Ok(tools)
}

struct Answer {
    of: String,
    parts: Vec<String>,
    unread: Vec<usize>,
    /// Whether edits wait until all of it is read; what the agent opened as a resource holds none back.
    holds_edits: bool,
}

pub(crate) struct Parts {
    limit: usize,
    answers: Mutex<Vec<Answer>>,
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
        (limit > 2 * NOTE_BYTES).then(|| Parts { limit, answers: Mutex::default() })
    }

    /// `result` as it is when it fits, else its first part and how to read the others.
    pub fn first(&self, of: &str, mut result: CallToolResult) -> CallToolResult {
        let texts: Vec<&str> = result.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.as_str()).collect();
        let text = texts.join("\n");
        if text.len() <= self.limit - NOTE_BYTES {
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
        answers.push(Answer { of: of.to_owned(), parts, unread: (2..=count).collect(), holds_edits: true });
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
        answers.push(Answer { of: uri.to_owned(), parts, unread: (1..=count).collect(), holds_edits: false });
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
        CallToolResult::success(vec![ContentBlock::text(text)])
    }

    /// Why `tool` may not change anything yet: an answer the agent has read only a part of.
    pub fn refuse(&self, tool: &str, arguments: &Value) -> Option<CallToolResult> {
        // They only close or take back what is already there, so an agent can always stop.
        if matches!(tool, "end_run" | "undo_run" | "undo_to" | "resolve_recovery")
            || crate::rules::find(tool).is_none_or(|rules| rules.reads(arguments))
        {
            return None;
        }
        let answers = self.answers.lock().unwrap();
        let (i, answer) = answers.iter().enumerate().find(|(_, a)| a.holds_edits && !a.unread.is_empty())?;
        Some(CallToolResult::error(vec![ContentBlock::text(format!(
            "ANSWER_UNREAD: you have read only a part of what {} answered, so nothing was changed. Read answer {}, part {} with {READ_MORE}, then call {tool} again.",
            answer.of,
            i + 1,
            list(&answer.unread)
        ))]))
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

//! Which of Nuzky's tools the panel's own ChatGPT and Claude turns offer. A conversation starts with the ones every
//! request needs (`_meta["nuzky/always"]`) and gets each other tool once it needs it: with a guide topic whose work uses
//! it (`_meta["nuzky/topics"]`), when a message, a tool's answer or a call names it, or when the agent asks for it with
//! `use_tools`. `nuzky mcp` lists tools to the panel's OpenCode as it needs them too, by their names alone. See
//! docs/AI-ARCHITECTURE.md, Which tools a conversation gets.
use serde_json::{Value, json};
use std::collections::HashSet;

/// The turns' own function beside Nuzky's tools, with which the agent gets any tool it lacks.
pub(crate) const MORE: &str = "use_tools";
/// The name the provider's own web search has in `use_tools`.
pub(crate) const WEB: &str = "web_search";

/// The tools of `catalog`, MCP's `tools/list`, that `conversation` needs beyond the ones it starts with, in catalog
/// order.
pub fn needed<'a>(catalog: &'a Value, conversation: &[Value]) -> Vec<&'a str> {
    let seen = Seen::of(conversation);
    let asks = |tool: &Value| {
        tool["name"].as_str().is_some_and(|name| seen.words.contains(name))
            || tool["_meta"]["nuzky/topics"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|topic| topic.as_str().is_some_and(|topic| seen.topics.contains(topic)))
    };
    catalog
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| !always(tool) && asks(tool))
        .filter_map(|tool| tool["name"].as_str())
        .collect()
}

pub(crate) fn always(tool: &Value) -> bool {
    tool["_meta"]["nuzky/always"] == true
}

/// Whether the agent turned its web search on in `conversation`.
pub(crate) fn searches(conversation: &[Value]) -> bool {
    Seen::of(conversation).web
}

/// `use_tools` as MCP would list it.
pub(crate) fn more(provider: &str) -> Value {
    json!({
        "name": MORE,
        "description": format!("Get tools you do not have yet: the ones a topic, a message or an answer names, all you need in one call. You can call them from your next step. \"{WEB}\" is your web search, which runs on {provider}'s servers, for when the request needs something the project lacks that only the web has, such as a brand's logo or its colours."),
        "inputSchema": {
            "type": "object",
            "properties": {"names": {"type": "array", "items": {"type": "string"}}},
            "required": ["names"],
        },
    })
}

/// What `use_tools` answers.
pub(crate) fn given(catalog: &Value, arguments: &Value) -> String {
    let exists = |name: &str| name == WEB || catalog.as_array().into_iter().flatten().any(|tool| tool["name"] == name);
    let names: Vec<&str> = arguments["names"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let (known, unknown): (Vec<&str>, Vec<&str>) = names.into_iter().partition(|name| exists(name));
    let mut answer = Vec::new();
    if !known.is_empty() {
        answer.push(format!("Yours from your next step: {}.", known.join(", ")));
    }
    if !unknown.is_empty() {
        answer.push(format!("There is no tool named {}.", unknown.join(", ")));
    }
    if answer.is_empty() { "INVALID_ARGUMENTS: names lists the tools you need".to_owned() } else { answer.join(" ") }
}

/// The tools of `names` that `answer`, a tool's result as JSON, names.
pub fn named<'a>(answer: &Value, names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = Seen::default();
    seen.read(answer);
    names.filter(|name| seen.words.contains(*name)).collect()
}

/// Set for `nuzky mcp`: the file with the tools the conversation got besides the ones every request needs, one name a
/// line. Without it every tool is listed.
pub const OFFERED_VAR: &str = "NUZKY_OFFERED_TOOLS";

/// Set for `nuzky mcp` of an agent whose prompt defines only the tools every request needs: the file with the other
/// tools whose definitions the conversation has read, one name a line.
pub const GIVEN_VAR: &str = "NUZKY_GIVEN_TOOLS";

/// A tool of MCP's `tools/list` as text, for an agent that calls tools by name without having them as functions.
pub fn definition(tool: &Value) -> String {
    format!(
        "## {}\n{}\nArguments: {}",
        tool["name"].as_str().unwrap_or(""),
        tool["description"].as_str().unwrap_or(""),
        tool["inputSchema"]
    )
}

/// Writes that file whole or not at all: one cut short would keep from the agent tools it has read about.
pub fn keep_offered(file: &std::path::Path, names: &str) -> std::io::Result<()> {
    let new = file.with_extension("new");
    std::fs::write(&new, names)?;
    std::fs::rename(new, file)
}

/// What a conversation says about the tools it needs.
#[derive(Default)]
struct Seen {
    words: HashSet<String>,
    topics: HashSet<String>,
    /// The calls that read the guide: its text names many a tool only for a case that may never come.
    guides: HashSet<String>,
    web: bool,
}

impl Seen {
    fn of(conversation: &[Value]) -> Self {
        let mut seen = Self::default();
        conversation.iter().for_each(|item| seen.read(item));
        seen
    }

    /// Reads the text of a part of the conversation, leaving out Nuzky's own instructions, reasoning, pictures and ids.
    fn read(&mut self, value: &Value) {
        match value {
            Value::String(text) => self.text(text),
            Value::Array(values) => values.iter().for_each(|value| self.read(value)),
            Value::Object(object) => {
                let text = |key: &str| object.get(key).and_then(Value::as_str).unwrap_or_default();
                if matches!(text("role"), "developer" | "system") {
                    return;
                }
                match text("type") {
                    "reasoning" | "thinking" | "redacted_thinking" | "image" | "input_image" => return,
                    "function_call" | "tool_use" => {
                        let arguments = match object.get("arguments").and_then(Value::as_str) {
                            Some(json) => serde_json::from_str(json).unwrap_or_default(),
                            None => value["input"].clone(),
                        };
                        if text("name") == "get_guide" {
                            let call = if text("call_id").is_empty() { text("id") } else { text("call_id") };
                            self.guides.insert(call.to_owned());
                            return self.guide(&arguments);
                        }
                        self.web |= text("name") == MORE
                            && arguments["names"].as_array().is_some_and(|names| names.iter().any(|name| name == WEB));
                    }
                    "function_call_output" | "tool_result" => {
                        let call = format!("{}{}", text("call_id"), text("tool_use_id"));
                        if self.guides.contains(&call) {
                            return;
                        }
                    }
                    _ => {}
                }
                for (key, value) in object {
                    if !matches!(
                        key.as_str(),
                        "encrypted_content" | "signature" | "data" | "image_url" | "id" | "call_id" | "tool_use_id"
                    ) {
                        self.read(value);
                    }
                }
            }
            _ => {}
        }
    }

    /// Reads a text, of a tool's answer in JSON only the values: a field may be named like a tool, as rough_cut's
    /// "reframe" is, and a tool nobody asked for would change the start of the request and with it the provider's cache.
    fn text(&mut self, text: &str) {
        match serde_json::from_str(text) {
            Ok(answer @ (Value::Object(_) | Value::Array(_))) => self.values(&answer),
            _ => self.words.extend(
                text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .filter(|word| !word.is_empty())
                    .map(str::to_owned),
            ),
        }
    }

    fn values(&mut self, answer: &Value) {
        match answer {
            Value::String(text) => self.text(text),
            Value::Array(values) => values.iter().for_each(|value| self.values(value)),
            Value::Object(fields) => fields.values().for_each(|value| self.values(value)),
            _ => {}
        }
    }

    fn guide(&mut self, arguments: &Value) {
        let topics = arguments["topics"].as_array().into_iter().flatten().filter_map(Value::as_str);
        self.topics.extend(topics.map(str::to_owned));
        // Asking what an edit's fields mean comes before making it.
        if arguments["edits"].as_array().is_some_and(|edits| !edits.is_empty()) {
            self.topics.insert("edits".to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Value {
        json!([
            {"name": "get_guide", "_meta": {"nuzky/always": true}},
            {"name": "analyze", "_meta": {"nuzky/topics": ["cut", "zoom"]}},
            {"name": "rough_cut", "_meta": {"nuzky/topics": ["cut"]}},
            {"name": "get_waveform", "_meta": {"nuzky/topics": ["cut-steps"]}},
            {"name": "apply_edits", "_meta": {"nuzky/topics": ["edits"]}},
            {"name": "relink_media", "_meta": {"nuzky/topics": []}},
        ])
    }

    /// The same steps as ChatGPT's and as Claude's conversations keep them.
    fn conversations(name: &str, arguments: Value, answer: &str) -> [Vec<Value>; 2] {
        [
            vec![
                json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "Prefer rough_cut to apply_edits."}]}),
                json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Cut it"}]}),
                json!({"type": "function_call", "call_id": "c1", "name": name, "arguments": arguments.to_string()}),
                json!({"type": "function_call_output", "call_id": "c1", "output": answer}),
            ],
            vec![
                json!({"role": "user", "content": [{"type": "text", "text": "Cut it"}]}),
                json!({"role": "assistant", "content": [{"type": "tool_use", "id": "c1", "name": name, "input": arguments}]}),
                json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "c1", "content": [{"type": "text", "text": answer}]}]}),
            ],
        ]
    }

    #[test]
    fn a_topic_gives_the_tools_of_its_work_and_an_answer_or_use_tools_any_other() {
        let catalog = catalog();
        for (name, arguments, answer, tools) in [
            (
                "get_guide",
                json!({"topics": ["cut"]}),
                "Only when a file is missing, relink_media.",
                vec!["analyze", "rough_cut"],
            ),
            ("get_guide", json!({"topics": ["cut-steps"]}), "", vec!["get_waveform"]),
            ("get_guide", json!({"edits": ["trimClip"]}), "", vec!["apply_edits"]),
            ("get_state", json!({}), "Fix it with relink_media.", vec!["relink_media"]),
            (
                "begin_run",
                json!({}),
                r#"{"analyze": {"type": "image", "id": "a"}, "sound": {"error": "MEDIA_MISSING: relink_media finds it"}}"#,
                vec!["relink_media"],
            ),
            (MORE, json!({"names": ["relink_media", "get_waveform"]}), "", vec!["get_waveform", "relink_media"]),
        ] {
            for conversation in conversations(name, arguments.clone(), answer) {
                assert_eq!(needed(&catalog, &conversation), tools, "{conversation:?}");
                assert!(!searches(&conversation));
            }
        }
        for conversation in conversations(MORE, json!({"names": [WEB]}), "") {
            assert!(searches(&conversation) && needed(&catalog, &conversation).is_empty());
        }
    }
}

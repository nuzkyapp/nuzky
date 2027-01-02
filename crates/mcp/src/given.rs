//! The tool definitions the panel's Gemini gets as it works. Antigravity CLI calls every Nuzky tool by its name, so its
//! prompt holds only the tools every request needs; a guide topic brings those of its work, `use_tools` any other, and a
//! tool whose definition the conversation has not had is refused with it. See docs/AI-ARCHITECTURE.md, AI panel, Gemini.
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Context, Result};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

pub(crate) const USE_TOOLS: &str = "use_tools";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UseTools {
    names: Vec<String>,
}

pub(crate) fn tool() -> Result<Tool> {
    let mut schema = schemars::schema_for!(UseTools).to_value();
    crate::slim(&mut schema);
    Ok(Tool::new(
        USE_TOOLS,
        "Read what tools you do not have yet do and take, all you need in one call: the ones a topic, a message or an answer names.",
        schema.as_object().context("Tool schema must be an object")?.clone(),
    ))
}

pub(crate) struct Given {
    /// Where the conversation's list is kept, as each of its messages is served by a process of its own.
    file: PathBuf,
    names: Mutex<BTreeSet<String>>,
}

fn define(tools: &[Tool], names: &[String]) -> String {
    let defined = tools.iter().filter(|tool| names.iter().any(|name| *name == tool.name));
    defined
        .filter_map(|tool| serde_json::to_value(tool).ok())
        .map(|tool| nuzky_agent::tool_definition(&tool))
        .collect::<Vec<_>>()
        .join("\n\n")
}

impl Given {
    /// The list the panel keeps for this conversation; none when its prompt holds every tool.
    pub(crate) fn of_the_conversation() -> Option<Given> {
        let file = PathBuf::from(std::env::var_os(nuzky_agent::GIVEN_VAR)?);
        let names = std::fs::read_to_string(&file).unwrap_or_default().lines().map(str::to_owned).collect();
        Some(Given { file, names: Mutex::new(names) })
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        crate::ALWAYS.contains(&name) || self.names.lock().unwrap().contains(name)
    }

    /// The agent has read the definitions of `names` whole.
    pub(crate) fn add(&self, names: Vec<String>) {
        let mut known = self.names.lock().unwrap();
        known.extend(names);
        // Without the file the next message gives them again.
        let _ = std::fs::write(&self.file, known.iter().map(|name| format!("{name}\n")).collect::<String>());
    }

    /// What `use_tools` answers, with the tools it defines.
    pub(crate) fn asked(&self, tools: &[Tool], arguments: Value) -> (CallToolResult, Vec<String>) {
        let names = match serde_json::from_value::<UseTools>(arguments) {
            Ok(asked) if !asked.names.is_empty() => asked.names,
            _ => {
                let text = "INVALID_ARGUMENTS: names lists the tools you need";
                return (CallToolResult::error(vec![ContentBlock::text(text)]), Vec::new());
            }
        };
        let (known, unknown): (Vec<String>, Vec<String>) =
            names.into_iter().partition(|name| tools.iter().any(|tool| tool.name == *name));
        let mut answer = Vec::new();
        if !unknown.is_empty() {
            answer.push(format!("There is no tool named {}.", unknown.join(", ")));
        }
        if !known.is_empty() {
            answer.push(define(tools, &known));
        }
        (CallToolResult::success(vec![ContentBlock::text(answer.join("\n\n"))]), known)
    }

    /// Adds to what get_guide answered the tools its topics' work uses that the agent has not had.
    pub(crate) fn with_guide(&self, tools: &[Tool], arguments: &Value, result: &mut CallToolResult) -> Vec<String> {
        if result.is_error == Some(true) {
            return Vec::new();
        }
        let named = |key: &str| arguments[key].as_array().into_iter().flatten().filter_map(Value::as_str);
        // Asking what an edit's fields mean comes before making it.
        let edits = named("edits").next().map(|_| "edits");
        let topics: Vec<&str> = named("topics").chain(edits).collect();
        let needed = |name: &str| crate::guide::topics_of(name).iter().any(|topic| topics.contains(topic));
        let names: Vec<String> =
            tools.iter().map(|tool| tool.name.to_string()).filter(|name| needed(name) && !self.has(name)).collect();
        if !names.is_empty() {
            result.content.push(ContentBlock::text(format!("# The tools this work uses\n\n{}", define(tools, &names))));
        }
        names
    }

    /// Why `name` may not run yet, with its definition: the agent would be guessing what it does and takes.
    pub(crate) fn refuse(&self, tools: &[Tool], name: &str) -> Option<CallToolResult> {
        if self.has(name) || !tools.iter().any(|tool| tool.name == name) {
            return None;
        }
        Some(CallToolResult::error(vec![ContentBlock::text(format!(
            "TOOL_UNREAD: nothing was done, as you had not read what {name} does and takes. Read it here, then call it again.\n\n{}",
            define(tools, &[name.to_owned()])
        ))]))
    }
}

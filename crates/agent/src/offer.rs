//! Which of Nuzky's tools a request of the panel's own ChatGPT and Claude turns offers. Every request sends its tools
//! again, so it sends the ones every request needs (`_meta["nuzky/always"]`) and each other tool once the conversation
//! names it: in a guide topic the agent read, a message, a tool's answer or a call. See docs/AI-ARCHITECTURE.md, What a
//! request costs.
use serde_json::Value;
use std::collections::HashSet;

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

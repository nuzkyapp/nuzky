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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(tools: Vec<Value>) -> Vec<String> {
        tools.iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn a_tool_comes_once_the_conversation_names_it_and_stays() {
        let catalog = json!([
            {"name": "get_guide", "_meta": {"nuzky/always": true}},
            {"name": "edit_transcript"},
            {"name": "reframe"},
            {"name": "export_video"},
            {"name": "get_waveform"},
        ]);
        let first = [json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Cut it"}]})];
        assert_eq!(names(offered(&catalog, &first)), ["get_guide"]);
        let read = [
            first[0].clone(),
            json!({"type": "reasoning", "encrypted_content": "reframe", "summary": [{"type": "summary_text", "text": "export_video"}]}),
            json!({"type": "function_call", "call_id": "get_waveform", "name": "get_guide", "arguments": "{\"topics\":[\"cut\"]}"}),
            json!({"type": "function_call_output", "call_id": "get_waveform", "output": "4. Plan with `edit_transcript(dry_run: true)`."}),
        ];
        assert_eq!(names(offered(&catalog, &read)), ["get_guide", "edit_transcript"]);
        let claude = [
            json!({"role": "user", "content": [{"type": "text", "text": "Make it 9:16 with reframe"}]}),
            json!({"role": "assistant", "content": [
                {"type": "thinking", "thinking": "get_waveform", "signature": "export_video"},
                {"type": "tool_use", "id": "t1", "name": "export_video", "input": {"path": "a.mp4"}},
            ]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": [
                {"type": "image", "source": {"type": "base64", "data": "get_waveform"}},
            ]}]}),
        ];
        assert_eq!(names(offered(&catalog, &claude)), ["get_guide", "reframe", "export_video"]);
    }
}

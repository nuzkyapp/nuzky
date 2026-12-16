//! A JSON schema written out as compact type text, each shared type once. OpenAI's models get function
//! parameters with every `$ref` written out in place, so a type used in many places is paid for each time:
//! apply_edits' edits cost 52,000 tokens that way on every request, as text about a quarter of that.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

/// Replaces `property`, an array of one tagged union in `$defs`, with an array of objects whose description
/// spells out the union and the types it shares, and drops `$defs`. The server still checks every edit in full.
pub(crate) fn as_text(schema: &mut Value, property: &str) {
    let Some(union) = schema["properties"][property]["items"]["$ref"].as_str().and_then(def_name).map(str::to_owned)
    else {
        return;
    };
    let Some(Value::Object(defs)) = schema.as_object_mut().and_then(|root| root.remove("$defs")) else { return };
    let field = &mut schema["properties"][property];
    let variants = defs[&union]["oneOf"].as_array().cloned().unwrap_or_default();
    let mut text = Text { defs: &defs, uses: uses(&defs), named: BTreeSet::new(), stack: vec![union.clone()] };
    let mut description = field["description"].as_str().map(|d| format!("{d}\n")).unwrap_or_default();
    description.push_str(&format!("Each item is a {union}, one of:"));
    for variant in &variants {
        let (body, notes) = text.of(variant, "");
        let comment = notes.iter().map(|note| format!("\n// {note}")).collect::<String>();
        description.push_str(&format!("{comment}\n{body}"));
    }
    let mut declared = BTreeSet::new();
    while let Some(name) = text.named.iter().find(|name| !declared.contains(*name)).cloned() {
        text.stack = vec![name.clone()];
        let (body, notes) = text.of(&defs[&name], "");
        description.push_str(&format!("\n{name} = {body}{}", trailing(&notes)));
        declared.insert(name);
    }
    let tags: Vec<Value> =
        variants.iter().filter_map(|v| v["properties"]["type"]["const"].as_str().map(Value::from)).collect();
    *field = json!({
        "type": "array",
        "description": description,
        "items": {"type": "object", "properties": {"type": {"type": "string", "enum": tags}}, "required": ["type"]},
    });
}

fn def_name(reference: &str) -> Option<&str> {
    reference.strip_prefix("#/$defs/")
}

/// How many places refer to each definition, across all of them.
fn uses(defs: &Map<String, Value>) -> BTreeMap<String, usize> {
    fn walk(value: &Value, counts: &mut BTreeMap<String, usize>) {
        match value {
            Value::Object(object) => {
                if let Some(name) = object.get("$ref").and_then(Value::as_str).and_then(def_name) {
                    *counts.entry(name.to_owned()).or_default() += 1;
                }
                object.values().for_each(|value| walk(value, counts));
            }
            Value::Array(values) => values.iter().for_each(|value| walk(value, counts)),
            _ => {}
        }
    }
    let mut counts = BTreeMap::new();
    defs.values().for_each(|def| walk(def, &mut counts));
    counts
}

fn trailing(notes: &[String]) -> String {
    if notes.is_empty() { String::new() } else { format!(" // {}", notes.join(" ")) }
}

struct Text<'a> {
    defs: &'a Map<String, Value>,
    uses: BTreeMap<String, usize>,
    /// Types written once under their name; the others are written where they are used.
    named: BTreeSet<String>,
    stack: Vec<String>,
}

impl Text<'_> {
    /// One schema as a type starting on a line indented by `indent`, and what the comment of its field
    /// should say about it.
    fn of(&mut self, schema: &Value, indent: &str) -> (String, Vec<String>) {
        let mut notes: Vec<String> = note(schema).into_iter().collect();
        let text = if let Some(name) = schema["$ref"].as_str().and_then(def_name) {
            let shared = self.uses.get(name).copied().unwrap_or(0) > 1;
            if shared || self.stack.iter().any(|open| open == name) {
                self.named.insert(name.to_owned());
                name.to_owned()
            } else {
                self.stack.push(name.to_owned());
                let defs = self.defs;
                let (text, inner) = self.of(&defs[name], indent);
                self.stack.pop();
                notes.extend(inner);
                text
            }
        } else if let Some(value) = schema.get("const") {
            value.to_string()
        } else if let Some(values) = schema["enum"].as_array() {
            values.iter().map(Value::to_string).collect::<Vec<_>>().join(" | ")
        } else if let Some(variants) = schema["oneOf"].as_array().or(schema["anyOf"].as_array()) {
            let mut parts = Vec::new();
            for variant in variants {
                let (text, inner) = self.of(variant, indent);
                if variant.get("const").is_some() && !inner.is_empty() {
                    notes.push(format!("{text}: {}.", inner.join(" ").trim_end_matches('.')));
                } else {
                    notes.extend(inner);
                }
                parts.push(text);
            }
            parts.join(" | ")
        } else {
            let kinds: Vec<&str> = match &schema["type"] {
                Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
                Value::String(kind) => vec![kind.as_str()],
                _ => vec!["any"],
            };
            let mut parts = Vec::new();
            for kind in kinds {
                parts.push(match kind {
                    "array" if schema.get("items").is_some() => {
                        let (item, inner) = self.of(&schema["items"], indent);
                        notes.extend(inner);
                        if item.contains(" | ") { format!("({item})[]") } else { format!("{item}[]") }
                    }
                    "object" => self.object(schema, indent),
                    kind => kind.to_owned(),
                });
            }
            parts.join(" | ")
        };
        (text, notes)
    }

    fn object(&mut self, schema: &Value, indent: &str) -> String {
        let Some(properties) = schema["properties"].as_object() else {
            return match schema.get("additionalProperties").filter(|value| value.is_object()) {
                Some(value) => format!("{{[key: string]: {}}}", self.of(value, indent).0),
                None => "object".to_owned(),
            };
        };
        let required: BTreeSet<&str> =
            schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let deeper = format!("{indent}  ");
        let mut multiline = false;
        let mut fields = Vec::new();
        let tag_first = properties
            .iter()
            .filter(|(name, _)| *name == "type")
            .chain(properties.iter().filter(|(name, _)| *name != "type"));
        for (name, field) in tag_first {
            let (kind, notes) = self.of(field, &deeper);
            let optional = if required.contains(name.as_str()) { "" } else { "?" };
            multiline |= !notes.is_empty() || kind.contains('\n');
            fields.push(format!("{name}{optional}: {kind}{}", trailing(&notes)));
        }
        if multiline || fields.iter().map(String::len).sum::<usize>() > 100 {
            format!("{{\n{deeper}{}\n{indent}}}", fields.join(&format!("\n{deeper}")))
        } else {
            format!("{{{}}}", fields.join(", "))
        }
    }
}

/// A schema's description, default and bounds in one line.
fn note(schema: &Value) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(text) = schema["description"].as_str() {
        parts.push(text.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    if let Some(default) = schema.get("default").filter(|value| !value.is_null()) {
        parts.push(format!("Default {default}."));
    }
    for (key, word) in [("minimum", "Min"), ("maximum", "Max")] {
        if let Some(bound) = schema.get(key) {
            parts.push(format!("{word} {bound}."));
        }
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_edits_describes_every_edit_and_field_in_far_fewer_characters() {
        let raw = schemars::schema_for!(crate::params::Apply).to_value();
        let tools = crate::tool_list().unwrap();
        let apply = tools.as_array().unwrap().iter().find(|tool| tool["name"] == "apply_edits").unwrap();
        let edits = &apply["inputSchema"]["properties"]["edits"];
        let text = edits["description"].as_str().unwrap();
        let variants = raw["$defs"]["EditCmd"]["oneOf"].as_array().unwrap();
        let tags: Vec<&str> = variants.iter().map(|v| v["properties"]["type"]["const"].as_str().unwrap()).collect();
        assert_eq!(edits["items"]["properties"]["type"]["enum"], json!(tags));
        for variant in variants {
            let tag = variant["properties"]["type"]["const"].as_str().unwrap();
            assert!(text.contains(&format!("type: \"{tag}\"")), "{tag}");
            for field in variant["properties"].as_object().unwrap().keys() {
                assert!(text.contains(&format!("{field}:")) || text.contains(&format!("{field}?:")), "{tag}.{field}");
            }
        }
        for name in raw["$defs"].as_object().unwrap().keys() {
            let named = text.contains(&format!("\n{name} = "));
            assert_eq!(named, text.contains(&format!(": {name}")) || text.contains(&format!("{name}[]")), "{name}");
        }
        assert!(apply["inputSchema"].get("$defs").is_none());
        // As OpenAI's models get it, every type written out where it is used.
        fn inlined(value: &Value, defs: &Value) -> Value {
            match value {
                Value::Object(object) => match object.get("$ref").and_then(Value::as_str).and_then(def_name) {
                    Some(name) => inlined(&defs[name], defs),
                    None => object
                        .iter()
                        .filter(|(k, _)| *k != "$defs")
                        .map(|(k, v)| (k.clone(), inlined(v, defs)))
                        .collect(),
                },
                Value::Array(values) => values.iter().map(|v| inlined(v, defs)).collect(),
                other => other.clone(),
            }
        }
        let before = inlined(&raw, &raw["$defs"]).to_string().len();
        assert!(apply["inputSchema"].to_string().len() * 4 < before, "{before}");
    }
}

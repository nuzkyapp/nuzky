//! A JSON schema written out as compact type text, each shared type once. OpenAI's models get function
//! parameters with every `$ref` written out in place, so a type used in many places is paid for each time:
//! apply_edits' edits cost 52,000 tokens that way on every request. Its schema names the edits, a topic of the guide
//! brings the brief form of those it names, the fields alone, and `get_guide(edits)` gives an edit's or a type's full
//! text with what each field means.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

/// A type an agent only passes on as a tool gave it, so its fields stay out of brief text.
const PASSED_ON: &str = "Clip";

/// The names of the edits in `property`, an array of one tagged union in `$defs`.
pub(crate) fn tags(schema: &Value, property: &str) -> Vec<String> {
    let Some(union) = union_of(schema, property) else { return Vec::new() };
    let variants = schema["$defs"][&union]["oneOf"].as_array();
    variants.into_iter().flatten().filter_map(tag).map(str::to_owned).collect()
}

fn tag(variant: &Value) -> Option<&str> {
    variant["properties"]["type"]["const"].as_str()
}

/// The fields of each named edit of the union in `property` as brief text, one edit a line, and of the types they
/// share, each once.
pub(crate) fn fields(schema: &Value, property: &str, names: &[String]) -> String {
    let Some(union) = union_of(schema, property) else { return String::new() };
    let Some(defs) = schema["$defs"].as_object() else { return String::new() };
    let mut text = Text::new(defs, &union, true);
    let variants = defs[&union]["oneOf"].as_array().into_iter().flatten();
    let named = variants.filter(|variant| tag(variant).is_some_and(|tag| names.iter().any(|name| name == tag)));
    let lines: Vec<String> = named.map(|variant| text.of(variant, "").0).collect();
    format!("{}{}", lines.join("\n"), text.declare_named(&BTreeSet::new()))
}

/// An edit no topic names is spelled out in the schema when its fields are this short. The longer ones have tools of
/// their own, such as import_media.
const SHORT: usize = 250;

/// Replaces `property`, an array of one tagged union in `$defs`, with an array of objects that names the union's edits
/// and spells out only the short ones of `unnamed` as brief text, and drops `$defs`. The server still checks every edit
/// in full.
pub(crate) fn as_text(schema: &mut Value, property: &str, unnamed: &[String]) {
    let tags = tags(schema, property);
    let short = unnamed.iter().filter(|name| fields(schema, property, std::slice::from_ref(name)).len() <= SHORT);
    let text = fields(schema, property, &short.cloned().collect::<Vec<_>>());
    if schema.as_object_mut().and_then(|root| root.remove("$defs")).is_none() {
        return;
    }
    let field = &mut schema["properties"][property];
    let mut description = field["description"].as_str().map(|d| format!("{d}\n")).unwrap_or_default();
    description.push_str(
        "Each item is one edit: its type and its fields. A topic of the guide comes with the fields of every edit it \
         names; get_guide(edits: [names]) gives any other's, so read them before you first use one. Some edits no topic names:\n",
    );
    description.push_str(&text);
    *field = json!({
        "type": "array",
        "description": description,
        "items": {"type": "object", "properties": {"type": {"type": "string", "enum": tags}}, "required": ["type"]},
    });
}

/// Writes each property of a tool's schema that uses `$defs` as brief type text in its description and drops
/// `$defs`, as every `$ref` would otherwise be written out where it is used. The server still checks the arguments
/// against the full types.
pub(crate) fn brief_defs(schema: &mut Value) {
    let Some(Value::Object(defs)) = schema.as_object_mut().and_then(|root| root.remove("$defs")) else { return };
    let Some(properties) = schema["properties"].as_object_mut() else { return };
    for field in properties.values_mut() {
        if !field.to_string().contains("\"$ref\"") {
            continue;
        }
        let kinds = kinds(field, &defs);
        // OpenAI refuses a function whose array parameter has no `items`, so an array keeps the kind of its items.
        let items = items_of(field, &defs).map(|items| match kinds_value(&self::kinds(items, &defs)) {
            Some(kind) => json!({"type": kind}),
            None => json!({}),
        });
        let description = field.get("description").cloned();
        *field = match choices(field, &defs) {
            Some(values) => json!({"enum": values}),
            None => {
                let mut text = Text::new(&defs, "", true);
                let body = text.of(field, "").0;
                let declared = text.declare_named(&BTreeSet::new());
                let said = description.as_ref().and_then(Value::as_str).map(|d| format!("{d} ")).unwrap_or_default();
                json!({"description": format!("{said}Type: {body}{declared}")})
            }
        };
        if field.get("enum").is_some()
            && let Some(description) = description
        {
            field["description"] = description;
        }
        if let Some(kind) = kinds_value(&kinds) {
            field["type"] = kind;
        }
        if let Some(items) = items {
            field["items"] = items;
        }
    }
}

fn kinds_value(kinds: &[String]) -> Option<Value> {
    match kinds {
        [] => None,
        [one] => Some(json!(one)),
        many => Some(json!(many)),
    }
}

/// The items of the array a schema allows, following `$ref`s and variants.
fn items_of<'a>(schema: &'a Value, defs: &'a Map<String, Value>) -> Option<&'a Value> {
    if let Some(name) = schema["$ref"].as_str().and_then(def_name) {
        return items_of(defs.get(name)?, defs);
    }
    if let Some(items) = schema.get("items") {
        return Some(items);
    }
    let variants = schema["oneOf"].as_array().or(schema["anyOf"].as_array())?;
    variants.iter().find_map(|variant| items_of(variant, defs))
}

/// Every value a schema allows when it is a list of them, such as a preset's names, null included; none otherwise.
fn choices(schema: &Value, defs: &Map<String, Value>) -> Option<Vec<Value>> {
    if let Some(name) = schema["$ref"].as_str().and_then(def_name) {
        return choices(defs.get(name)?, defs);
    }
    if let Some(value) = schema.get("const") {
        return Some(vec![value.clone()]);
    }
    if let Some(values) = schema["enum"].as_array() {
        return Some(values.clone());
    }
    if schema["type"] == "null" {
        return Some(vec![Value::Null]);
    }
    let variants = schema["oneOf"].as_array().or(schema["anyOf"].as_array())?;
    let mut all = Vec::new();
    for variant in variants {
        all.extend(choices(variant, defs)?);
    }
    Some(all)
}

/// The JSON types a schema allows, following `$ref`s; none when one of its parts does not say.
fn kinds(schema: &Value, defs: &Map<String, Value>) -> Vec<String> {
    if let Some(name) = schema["$ref"].as_str().and_then(def_name) {
        return defs.get(name).map(|def| kinds(def, defs)).unwrap_or_default();
    }
    if let Some(variants) = schema["oneOf"].as_array().or(schema["anyOf"].as_array()) {
        let mut all = BTreeSet::new();
        for variant in variants {
            let some = kinds(variant, defs);
            if some.is_empty() {
                return Vec::new();
            }
            all.extend(some);
        }
        return all.into_iter().collect();
    }
    match &schema["type"] {
        Value::String(kind) => vec![kind.clone()],
        Value::Array(list) => list.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ if schema.get("const").is_some_and(Value::is_string) => vec!["string".to_owned()],
        _ if schema["enum"].as_array().is_some_and(|values| values.iter().all(Value::is_string)) => {
            vec!["string".to_owned()]
        }
        _ if schema.get("properties").is_some() => vec!["object".to_owned()],
        _ => Vec::new(),
    }
}

/// The full text of each named edit of the union in `property`, or of a type it uses, with what every field means,
/// in the order asked; an unknown name is an error naming the known ones.
pub(crate) fn full(schema: &Value, property: &str, names: &[String]) -> Result<String, String> {
    let union = union_of(schema, property).ok_or("no union")?;
    let defs = schema["$defs"].as_object().ok_or("no $defs")?;
    let variants = defs[&union]["oneOf"].as_array().cloned().unwrap_or_default();
    let mut parts = Vec::new();
    for name in names {
        let mut text = Text::new(defs, &union, false);
        if let Some(variant) = variants.iter().find(|variant| tag(variant) == Some(name.as_str())) {
            let (body, notes) = text.of(variant, "");
            let comment = notes.iter().map(|note| format!("// {note}\n")).collect::<String>();
            parts.push(format!("{comment}{body}"));
        } else if name != &union && defs.contains_key(name) {
            text.stack = vec![name.clone()];
            let (body, notes) = text.of(&defs[name], "");
            parts.push(format!("{name} = {body}{}", trailing(&notes)));
        } else {
            let mut known: Vec<String> = variants.iter().filter_map(tag).map(str::to_owned).collect();
            known.extend(defs.keys().filter(|def| *def != &union).cloned());
            return Err(format!("no edit or type {name:?}; they are {}", known.join(", ")));
        }
    }
    Ok(parts.join("\n"))
}

fn union_of(schema: &Value, property: &str) -> Option<String> {
    schema["properties"][property]["items"]["$ref"].as_str().and_then(def_name).map(str::to_owned)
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
    /// Fields alone, each object on one line, without what they mean.
    brief: bool,
}

impl<'a> Text<'a> {
    fn new(defs: &'a Map<String, Value>, union: &str, brief: bool) -> Self {
        Text { defs, uses: uses(defs), named: BTreeSet::new(), stack: vec![union.to_owned()], brief }
    }

    /// Each type written under its name, once, after what used it.
    fn declare_named(&mut self, declared: &BTreeSet<String>) -> String {
        let mut declared = declared.clone();
        let mut text = String::new();
        while let Some(name) = self.named.iter().find(|name| !declared.contains(*name)).cloned() {
            self.stack = vec![name.clone()];
            let defs = self.defs;
            let (body, notes) = match name.as_str() {
                PASSED_ON if self.brief => ("one as get_state(clip_ids) gives it".to_owned(), Vec::new()),
                _ => self.of(&defs[&name], ""),
            };
            let notes = if self.brief { String::new() } else { trailing(&notes) };
            text.push_str(&format!("\n{name} = {body}{notes}"));
            declared.insert(name);
        }
        text
    }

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
            if self.brief {
                let kind =
                    if optional.is_empty() { kind.as_str() } else { kind.strip_suffix(" | null").unwrap_or(&kind) };
                fields.push(format!("{name}{optional}: {kind}"));
                continue;
            }
            multiline |= !notes.is_empty() || kind.contains('\n');
            fields.push(format!("{name}{optional}: {kind}{}", trailing(&notes)));
        }
        if !self.brief && (multiline || fields.iter().map(String::len).sum::<usize>() > 100) {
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

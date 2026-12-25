mod capcut_open;
mod effects;
mod files;
mod headless;
mod ipc_bridge;
mod mcp_stdio;
mod reference;
mod slow_decoding;
mod timeline_export;
mod token_usage;
mod transcript;

use std::path::PathBuf;

use serde_json::{Value, json};

/// Asks for every clip of the project whole, by the ids of `state`.
fn every_clip(state: &Value) -> Value {
    let clips = state["tracks"].as_array().unwrap().iter().flat_map(|track| track["clips"].as_array().unwrap());
    json!({"clip_ids": clips.map(|clip| clip["id"].clone()).collect::<Vec<_>>()})
}

/// The answers of the tools by name. An agent reads the clips of get_state as [id, startUs, durationUs, text or
/// sourceInUs, other settings], with what many clips of a track share on the track, and get_transcript as
/// `transcript::by_name` says.
fn named(tool: &str, result: Value) -> Value {
    let mut result = transcript::by_name(tool, result);
    if tool == "get_state" {
        for track in result["tracks"].as_array_mut().unwrap() {
            let text = track["kind"] == "text";
            let shared: Vec<(String, Value)> = track
                .as_object()
                .unwrap()
                .iter()
                .filter_map(|(key, value)| Some((key.strip_prefix("shared_")?.to_owned(), value.clone())))
                .collect();
            let clips = track.get_mut("clips").and_then(Value::as_array_mut).into_iter().flatten();
            for clip in clips.filter(|clip| clip.is_array()) {
                let mut content = clip.get(4).cloned().unwrap_or(json!({}));
                let mut named = json!({"id": clip[0], "startUs": clip[1], "durationUs": clip[2]});
                for field in ["animIn", "animOut", "animLoop", "keyframes", "transitionIn", "effects", "layer"] {
                    if let Some(value) = content.as_object_mut().unwrap().remove(field) {
                        named[field] = value;
                    }
                }
                let given = content.as_object_mut().unwrap();
                given.entry("type").or_insert(json!(if text { "text" } else { "media" }));
                if !clip[3].is_null() {
                    given.insert(if text { "text" } else { "sourceInUs" }.into(), clip[3].clone());
                }
                for (field, value) in &shared {
                    given.entry(field.clone()).or_insert(value.clone());
                }
                named["content"] = content;
                *clip = named;
            }
        }
        if let Some(folder) = result["assets_folder"].as_str().map(PathBuf::from) {
            for asset in result["assets"].as_array_mut().unwrap() {
                let path = folder.join(asset["name"].as_str().unwrap());
                asset.as_object_mut().unwrap().entry("path").or_insert(json!(path));
            }
        }
    }
    result
}

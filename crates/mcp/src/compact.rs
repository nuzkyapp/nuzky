//! The project as an agent reads it: every value once, and nothing that says only what it starts as. It is written so on
//! the way out of a tool; plugins, the app and the command line get the project whole.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Number, Value, json};

/// A 32-bit number read as a 64-bit one is written 1.1699999570846558. Its shortest form, 1.17, reads as the same
/// 32-bit number, so that is what an agent gets and sends back.
pub(crate) fn numbers(value: &mut Value) {
    match value {
        Value::Number(number) if number.is_f64() => {
            if let Some(short) = number.as_f64().and_then(shortest) {
                *number = short;
            }
        }
        Value::Array(list) => list.iter_mut().for_each(numbers),
        Value::Object(map) => map.values_mut().for_each(numbers),
        _ => {}
    }
}

fn shortest(wide: f64) -> Option<Number> {
    const WHOLE: f64 = 9_007_199_254_740_992.0;
    if wide.fract() == 0.0 && wide.abs() < WHOLE {
        return Some(Number::from(wide as i64));
    }
    let narrow = wide as f32;
    if f64::from(narrow) != wide {
        return None;
    }
    let short: f64 = narrow.to_string().parse().ok()?;
    (short as f32 == narrow).then(|| Number::from_f64(short)).flatten()
}

pub(crate) fn says_nothing(value: &Value) -> bool {
    value.is_null() || value.as_array().is_some_and(Vec::is_empty)
}

/// Takes out of an answer what no agent uses: the epoch of the session, whose client a job is of, which only Nuzky asks,
/// and what a job has nothing to say about yet or says with its status.
pub(crate) fn spare(answer: &mut Value) {
    let Some(answer) = answer.as_object_mut() else { return };
    answer.remove("session_epoch");
    if answer.contains_key("job_id") && answer.remove("owner").is_some() {
        let over = answer.get("status").is_some_and(|status| status != "running");
        answer.retain(|field, value| match field.as_str() {
            "phase" | "progress" if over => false,
            "error" | "progress" | "remaining_s" | "result" | "run_id" => !value.is_null(),
            "cancel_requested" => *value == json!(true),
            _ => true,
        });
    }
    if let Some(export) = answer.get_mut("export") {
        spare(export);
    }
}

/// What a clip has in `field` until something is set there.
fn usual(field: &str) -> Option<Value> {
    Some(match field {
        "transform" => json!({"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0, "opacity": 1.0}),
        "volume" | "speed" => json!(1.0),
        "cleanVoice" => json!(false),
        "fadeInUs" | "fadeOutUs" => json!(0),
        _ => return None,
    })
}

pub(crate) fn is_usual(field: &str, value: &Value) -> bool {
    says_nothing(value)
        || usual(field).is_some_and(|usual| usual == *value)
        || field == "adjust" && value.as_object().is_some_and(|adjust| adjust.values().all(|v| v.as_f64() == Some(0.0)))
}

/// The settings many clips of a track have in common; the track gives the most common value as `shared_<field>`.
const SHARED: &[&str] = &["adjust", "assetId", "cleanVoice", "style", "transform", "volume"];

/// Turns the clips of every track into rows: `[id, startUs, durationUs, text or sourceInUs, the rest]`. The rest, left
/// out when empty, holds the clip's other settings by the names updateClip gives them.
pub(crate) fn rows(state: &mut Value) {
    for track in state["tracks"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        for flag in ["hidden", "muted", "keepInPlace"] {
            if track.get(flag) == Some(&json!(false)) {
                track.remove(flag);
            }
        }
        let text = track.get("kind").is_some_and(|kind| kind == "text");
        let Some(Value::Array(clips)) = track.remove("clips") else { continue };
        let mut clips: Vec<Map<String, Value>> = clips.into_iter().filter_map(flat).collect();
        for field in SHARED {
            if let Some(shared) = share(&mut clips, field) {
                track.insert(format!("shared_{field}"), shared);
            }
        }
        if text {
            track.insert("words_omitted".into(), json!(true));
        }
        track.insert("clips".into(), clips.into_iter().map(|clip| row(clip, text)).collect());
    }
}

/// The clip with its content's fields beside its own.
fn flat(clip: Value) -> Option<Map<String, Value>> {
    let Value::Object(mut clip) = clip else { return None };
    if let Some(Value::Object(content)) = clip.remove("content") {
        clip.extend(content);
    }
    Some(clip)
}

/// Takes the most common value of `field` out of the clips, where every clip has one: a shape beside pictures would
/// otherwise seem to have their file. Where a value is shared, a clip that has the usual one keeps it, as that is what
/// tells it apart.
fn share(clips: &mut [Map<String, Value>], field: &str) -> Option<Value> {
    let mut counts: BTreeMap<String, (usize, &Value)> = BTreeMap::new();
    for value in clips.iter().filter_map(|clip| clip.get(field)) {
        counts.entry(value.to_string()).or_insert((0, value)).0 += 1;
    }
    let shared = counts.into_values().max_by_key(|(count, _)| *count).filter(|(count, _)| *count > 1);
    let all_have_one = clips.iter().all(|clip| clip.contains_key(field));
    let shared = shared.map(|(_, value)| value.clone()).filter(|value| all_have_one && !is_usual(field, value));
    for clip in clips {
        let gone = clip.get(field).is_some_and(|value| match &shared {
            Some(shared) => value == shared,
            None => is_usual(field, value),
        });
        if gone {
            clip.remove(field);
        }
    }
    shared
}

fn row(mut clip: Map<String, Value>, text: bool) -> Value {
    let (kind, what) = if text { ("text", "text") } else { ("media", "sourceInUs") };
    if clip.get("type").is_some_and(|given| given == kind) {
        clip.remove("type");
    }
    clip.remove("words");
    let mut row: Vec<Value> =
        ["id", "startUs", "durationUs", what].map(|column| clip.remove(column).unwrap_or(Value::Null)).into();
    clip.retain(|field, value| SHARED.contains(&field.as_str()) || !is_usual(field, value));
    if !clip.is_empty() {
        row.push(Value::Object(clip));
    }
    Value::Array(row)
}

/// Media files that lie in one folder give it once, as `assets_folder`, and leave out a path that is that folder and
/// their name.
pub(crate) fn share_folder(state: &mut Value) {
    let Some(assets) = state["assets"].as_array_mut() else { return };
    let folder = |asset: &Value| -> Option<String> {
        let path = Path::new(asset["path"].as_str()?);
        let named = path.file_name()?.to_str()? == asset["name"].as_str()?;
        Some(path.parent()?.to_str()?.to_owned()).filter(|folder| named && !folder.is_empty())
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for folder in assets.iter().filter_map(folder) {
        *counts.entry(folder).or_default() += 1;
    }
    let shared = counts.into_iter().max_by_key(|(_, count)| *count).filter(|(_, count)| *count > 1);
    for asset in assets.iter_mut() {
        let same = shared.as_ref().is_some_and(|(shared, _)| folder(asset).as_ref() == Some(shared));
        let Some(asset) = asset.as_object_mut() else { continue };
        if same {
            asset.remove("path");
        }
        if asset.get("rotation") == Some(&json!(0)) {
            asset.remove("rotation");
        }
    }
    if let Some((folder, _)) = shared {
        state["assets_folder"] = json!(folder);
    }
}

/// Every file a clip names: what it plays, the picture behind it and those in its graphic.
fn files_of(clip: &Value, out: &mut std::collections::HashSet<String>) {
    match clip {
        Value::Object(map) => {
            out.extend(map.get("assetId").and_then(Value::as_str).map(str::to_owned));
            map.values().for_each(|value| files_of(value, out));
        }
        Value::Array(list) => list.iter().for_each(|value| files_of(value, out)),
        _ => {}
    }
}

/// What a read of only some clips leaves out of the project, as it is there without a filter: the files none of the clips
/// play and what is about no clip.
pub(crate) fn keep_what_clips_need(state: &mut Value) {
    let mut used = std::collections::HashSet::new();
    for clip in state["tracks"].as_array().into_iter().flatten().flat_map(|t| t["clips"].as_array()).flatten() {
        files_of(clip, &mut used);
    }
    let mut omitted = Vec::new();
    if let Some(assets) = state["assets"].as_array_mut() {
        let all = assets.len();
        assets.retain(|asset| asset["id"].as_str().is_some_and(|id| used.contains(id)));
        if assets.len() < all {
            omitted.push(format!("{} other assets", all - assets.len()));
        }
    }
    let Some(object) = state.as_object_mut() else { return };
    for field in ["script", "template", "thumbnails", "reel_candidates", "imported"] {
        if object.remove(field).is_some_and(|value| !says_nothing(&value)) {
            omitted.push(field.to_owned());
        }
    }
    if !omitted.is_empty() {
        object.insert("omitted".into(), json!(format!("{}: read them without range and clip_ids", omitted.join(", "))));
    }
}

/// While the tracks take more than `tracks` characters or the whole state more than `whole`, the track with the longest
/// clips, text tracks first, gives how many there are and from when to when instead of them.
pub(crate) fn omit_clips_over(state: &mut Value, tracks: usize, whole: usize) {
    while state["tracks"].to_string().len() > tracks || state.to_string().len() > whole {
        let longest = state["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, track)| track["clips"].as_array().is_some_and(|clips| !clips.is_empty()))
            .max_by_key(|(_, track)| (track["kind"] == "text", track["clips"].to_string().len()))
            .map(|(index, _)| index);
        let Some(track) = longest.and_then(|index| state["tracks"][index].as_object_mut()) else { return };
        let Some(Value::Array(clips)) = track.remove("clips") else { return };
        let from = clips.iter().filter_map(|clip| clip[1].as_i64()).min();
        let to = clips.iter().filter_map(|clip| Some(clip[1].as_i64()? + clip[2].as_i64()?)).max();
        track.insert("clips_omitted".into(), json!(clips.len()));
        track.insert("clips_between_us".into(), json!([from, to]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_read_as_the_same() {
        let wide: Vec<f32> = vec![1.17, 0.1, -0.333_333_34, 1.0, 0.0, 1e-7, 16_777_216.0, 3.4e38, f32::MIN_POSITIVE];
        let mut value = serde_json::to_value(&wide).unwrap();
        numbers(&mut value);
        assert_eq!(value[0].to_string(), "1.17");
        assert_eq!(value[3].to_string(), "1");
        assert_eq!(serde_json::from_value::<Vec<f32>>(value).unwrap(), wide);
        let exact = json!([29.970_029_970_029_97, 9_007_199_254_740_993_i64]);
        let mut same = exact.clone();
        numbers(&mut same);
        assert_eq!(same, exact, "a 64-bit number and a whole one stay as they are");
    }
}

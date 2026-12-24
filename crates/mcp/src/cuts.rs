//! The main track's clips as get_cuts lists them: each with its source, the words heard over it and what is shown
//! above it. A file for the user names every value of every cut; an agent reads a page of rows.
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::{Result, ensure};
use nuzky_engine::{
    Project,
    edit::MAIN_TRACK,
    model::{Clip, ClipContent, TrackKind},
    speech::TimelineWord,
};
use serde_json::{Map, Value, json};

/// Every clip of the main track in timeline order, or the ones in `clip_ids`. A cut's words are the ones that start
/// within it, so each word belongs to one cut. Overlays are the clips of the shown picture and text tracks over it,
/// captions left out as they repeat the words.
pub(crate) fn list(project: &Project, words: &[TimelineWord], clip_ids: Option<&[String]>) -> Result<Vec<Value>> {
    let main = project.tracks.iter().find(|track| track.id == MAIN_TRACK);
    let mut clips: Vec<&Clip> = main.into_iter().flat_map(|track| &track.clips).collect();
    clips.sort_by_key(|clip| clip.start_us);
    for id in clip_ids.into_iter().flatten() {
        ensure!(clips.iter().any(|clip| &clip.id == id), "INVALID_ARGUMENTS: {id} is not a clip of the main track");
    }
    let overlays: Vec<_> = project
        .tracks
        .iter()
        .filter(|track| {
            track.id != MAIN_TRACK && track.kind != TrackKind::Audio && !track.hidden && !track.is_captions()
        })
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id.as_str(), clip)))
        .collect();
    let cuts = clips
        .iter()
        .enumerate()
        .filter(|(_, clip)| clip_ids.is_none_or(|ids| ids.contains(&clip.id)))
        .map(|(index, clip)| {
            let (start, end) = (clip.start_us, clip.end_us());
            let from = words.partition_point(|word| word.start_us < start);
            let to = words.partition_point(|word| word.start_us < end).max(from);
            let heard = &words[from..to];
            let mut cut = json!({
                "index": index,
                "clip_id": clip.id,
                "start_us": start,
                "end_us": end,
                "words": (!heard.is_empty()).then(|| [from, to - 1]),
                "text": heard.iter().map(|word| word.text.trim()).collect::<Vec<_>>().join(" "),
            });
            describe(project, clip, &mut cut);
            cut["overlays"] = overlays
                .iter()
                .filter(|(_, over)| over.start_us < end && over.end_us() > start)
                .map(|(track, over)| {
                    let mut overlay = json!({"clip_id": over.id, "track_id": track, "type": kind(&over.content),
                        "start_us": over.start_us, "end_us": over.end_us()});
                    describe(project, over, &mut overlay);
                    overlay
                })
                .collect();
            cut
        })
        .collect();
    Ok(cuts)
}

/// The cuts of `list` from the first on as an agent reads them, up to about `most` characters, and how many those are.
/// `cuts` are rows `[index, clip_id, start_us, end_us, source_in_us, words, text, the rest]`, where the rest, left out
/// when empty, holds the file unless it is `shared_asset_id`, `source_out_us` unless the clip plays as fast as it was
/// recorded, and the ids of the `overlays` over it. Those are rows `[clip_id, track_id, type, start_us, end_us, text or
/// asset_id, source_in_us, source_out_us]`, each once however many cuts it lies over. `files` names every file.
pub(crate) fn page(cuts: &[Value], most: usize) -> (Map<String, Value>, usize) {
    let (mut rows, mut overlays, mut files) = (Vec::new(), Vec::new(), Map::new());
    let mut listed: Vec<&Value> = Vec::new();
    let mut size = 0;
    for cut in cuts {
        let over = cut["overlays"].as_array().map_or(&[][..], Vec::as_slice);
        let new: Vec<&Value> = over.iter().filter(|over| !listed.contains(&&over["clip_id"])).collect();
        let new_rows: Vec<Value> = new.iter().map(|over| overlay(over)).collect();
        let (row, rest) = row(cut, over);
        size += row.to_string().len() + rest.to_string().len() + json!(new_rows).to_string().len();
        if !rows.is_empty() && size > most {
            break;
        }
        for file in new.iter().copied().chain([cut]).filter(|clip| !clip["asset_id"].is_null()) {
            files.insert(file["asset_id"].as_str().unwrap_or_default().to_owned(), file["asset_name"].clone());
        }
        listed.extend(new.iter().map(|over| &over["clip_id"]));
        overlays.extend(new_rows);
        rows.push((row, rest));
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for id in rows.iter().filter_map(|(_, rest)| rest["asset_id"].as_str()) {
        *counts.entry(id).or_default() += 1;
    }
    let shared = counts.into_iter().max_by_key(|(_, count)| *count).map(|(id, _)| json!(id));
    let count = rows.len();
    let rows = rows.into_iter().map(|(mut row, mut rest)| {
        let given = rest.as_object_mut().filter(|rest| rest.get("asset_id") == shared.as_ref());
        if let Some(rest) = given {
            rest.remove("asset_id");
        }
        if rest.as_object().is_some_and(|rest| !rest.is_empty()) {
            row.as_array_mut().into_iter().for_each(|row| row.push(rest.clone()));
        }
        row
    });
    let mut page = Map::from_iter([("cuts".to_owned(), rows.collect()), ("files".to_owned(), Value::Object(files))]);
    if let Some(shared) = shared {
        page.insert("shared_asset_id".into(), shared);
    }
    if !overlays.is_empty() {
        page.insert("overlays".into(), Value::Array(overlays));
    }
    (page, count)
}

fn row(cut: &Value, over: &[Value]) -> (Value, Value) {
    let columns = ["index", "clip_id", "start_us", "end_us", "source_in_us", "words", "text"];
    let row = columns.map(|column| cut.get(column).cloned().unwrap_or(Value::Null));
    let mut rest = Map::new();
    if !cut["asset_id"].is_null() {
        rest.insert("asset_id".into(), cut["asset_id"].clone());
        let length = |from: &str, to: &str| Some(cut[to].as_i64()? - cut[from].as_i64()?);
        if length("source_in_us", "source_out_us") != length("start_us", "end_us") {
            rest.insert("source_out_us".into(), cut["source_out_us"].clone());
        }
    }
    if !over.is_empty() {
        rest.insert("overlays".into(), over.iter().map(|over| over["clip_id"].clone()).collect());
    }
    (json!(row), Value::Object(rest))
}

fn overlay(over: &Value) -> Value {
    let mut row: Vec<Value> =
        ["clip_id", "track_id", "type", "start_us", "end_us"].map(|column| over[column].clone()).into();
    if over["asset_id"].is_null() {
        row.extend(over.get("text").cloned());
    } else {
        row.extend(["asset_id", "source_in_us", "source_out_us"].map(|column| over[column].clone()));
    }
    Value::Array(row)
}

/// Changes whenever any listed cut does, so a cursor of an older list is refused.
pub(crate) fn fingerprint(cuts: &[Value]) -> String {
    let mut hash = DefaultHasher::new();
    for cut in cuts {
        cut.to_string().hash(&mut hash);
    }
    format!("{:016x}", hash.finish())
}

fn kind(content: &ClipContent) -> &'static str {
    match content {
        ClipContent::Media { .. } => "media",
        ClipContent::Text { .. } => "text",
        ClipContent::Adjustment { .. } => "adjustment",
        ClipContent::Shape { .. } => "shape",
        ClipContent::Graphic { .. } => "graphic",
    }
}

/// The file a media clip plays and the part of it, or the words a text clip shows.
fn describe(project: &Project, clip: &Clip, into: &mut Value) {
    match &clip.content {
        ClipContent::Media { asset_id, source_in_us, speed, .. } => {
            into["asset_id"] = json!(asset_id);
            into["asset_name"] = json!(project.assets.iter().find(|asset| &asset.id == asset_id).map(|a| &a.name));
            into["source_in_us"] = json!(source_in_us);
            into["source_out_us"] = json!(source_in_us + (clip.duration_us as f64 * f64::from(*speed)).round() as i64);
        }
        ClipContent::Text { text, .. } => into["text"] = json!(text),
        _ => {}
    }
}

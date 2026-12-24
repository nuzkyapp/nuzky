//! What apply_edits tells the agent about its batch: where each clip is now, and every value that is not as the batch
//! asked. What the agent sent and Nuzky took as it was is only counted.

use std::collections::{BTreeMap, HashMap, HashSet};

use nuzky_engine::{
    Project,
    edit::EditOutcome,
    model::{Clip, ClipContent, Track},
};
use serde_json::{Map, Value, json};

use crate::compact::{says_nothing, usual};

/// More clips than this are given as how many and where on each track.
const MAX_ROWS: usize = 24;
/// Values Nuzky set that take more than this are left out, with the clips that have them named.
const MAX_CHARS: usize = 2_500;
/// A part of a graphic's scene longer than this is named without its value.
const MAX_SCENE_CHARS: usize = 300;
/// Fields that follow from others the answer gives, or that no agent sets.
const NOT_TOLD: &[&str] =
    &["type", "id", "startUs", "durationUs", "sourceInUs", "sceneUs", "offsetUs", "words", "cues", "reading"];

/// The values one edit asks for.
#[derive(Default)]
struct Asked<'a> {
    /// By where the clip keeps them, such as `style.color`.
    at: HashMap<String, Vec<&'a Value>>,
    /// By their name alone, for `updateGraphic.set`, whose paths are not the scene's.
    named: HashMap<&'a str, Vec<&'a Value>>,
    /// Lists and objects, which an edit may call otherwise than the clip does.
    parts: Vec<&'a Value>,
}

impl<'a> Asked<'a> {
    fn of(edit: &'a Value) -> Self {
        let mut asked = Self::default();
        asked.read("", edit);
        asked
    }

    fn read(&mut self, at: &str, value: &'a Value) {
        match value {
            Value::Object(map) => {
                for (key, value) in map.iter().filter(|(_, value)| !value.is_null()) {
                    // Inside these an edit carries clips as the project keeps them.
                    let inside = match key.as_str() {
                        "content" | "clip" | "clips" | "segments" => String::new(),
                        "shapeStyle" => "style".into(),
                        key if at.is_empty() => key.to_owned(),
                        key => format!("{at}.{key}"),
                    };
                    self.at.entry(inside.clone()).or_default().push(value);
                    self.named.entry(key.rsplit('.').next().unwrap_or(key)).or_default().push(value);
                    if value.is_object() || value.is_array() {
                        self.parts.push(value);
                    }
                    self.read(&inside, value);
                }
            }
            Value::Array(list) => {
                for (k, value) in list.iter().enumerate() {
                    self.read(&if at.is_empty() { String::new() } else { format!("{at}[{k}]") }, value);
                }
            }
            _ => {}
        }
    }
}

fn strings<'a>(value: &'a Value, out: &mut HashSet<&'a str>) {
    match value {
        Value::String(text) => {
            out.insert(text);
        }
        Value::Array(list) => list.iter().for_each(|value| strings(value, out)),
        Value::Object(map) => map.values().for_each(|value| strings(value, out)),
        _ => {}
    }
}

fn flat(clip: &Clip) -> Value {
    let mut clip = serde_json::to_value(clip).unwrap_or_default();
    if let Some(content) = clip.as_object_mut().and_then(|clip| clip.remove("content"))
        && let (Some(clip), Value::Object(content)) = (clip.as_object_mut(), content)
    {
        clip.extend(content);
    }
    if let Some(style) = clip["style"].as_object_mut() {
        style.remove("evenLines");
    }
    clip
}

/// A clip as one is before anything is set on it.
fn new_clip() -> Value {
    let mut clip = json!({"type": "media", "adjust": nuzky_engine::model::Adjust::default()});
    for field in ["transform", "volume", "speed", "cleanVoice", "fadeInUs", "fadeOutUs"] {
        clip[field] = usual(field).unwrap_or_default();
    }
    clip
}

fn same(a: &Value, b: &Value) -> bool {
    let nothing = |value: &Value| says_nothing(value) || *value == json!(false);
    a == b || nothing(a) && nothing(b)
}

/// What a clip had: itself before the batch, or for a new one any of what it may have come from.
enum Was<'a> {
    Itself(&'a Value),
    Any(Vec<&'a Value>),
}

impl<'a> Was<'a> {
    fn values(&self) -> &[&'a Value] {
        match self {
            Was::Itself(value) => std::slice::from_ref(value),
            Was::Any(values) => values,
        }
    }

    fn inside<K: serde_json::value::Index + Copy>(&self, key: K) -> Was<'a> {
        match self {
            Was::Itself(value) => Was::Itself(&value[key]),
            Was::Any(values) => Was::Any(values.iter().map(|value| &value[key]).collect()),
        }
    }
}

/// Puts in `out` each value of `now` that none of `asked` asks for and that differs from what the clip had in `was`, or
/// that is not what was asked for there.
fn unasked(at: &str, now: &Value, was: &Was, asked: &[&Asked], out: &mut Map<String, Value>) {
    if NOT_TOLD.contains(&at) {
        return;
    }
    let here: Vec<&Value> = asked.iter().filter_map(|asked| asked.at.get(at)).flatten().copied().collect();
    let part = now.is_object() || now.is_array();
    let elsewhere = asked.iter().any(|asked| {
        part && asked.parts.contains(&now)
            || at.starts_with("scene.")
                && at.rsplit('.').next().and_then(|name| asked.named.get(name)).is_some_and(|sent| sent.contains(&now))
    });
    if here.contains(&now) || elsewhere || here.is_empty() && was.values().iter().any(|was| same(was, now)) {
        return;
    }
    let beside: Vec<&Value> = was.values().iter().copied().chain(here.iter().copied()).collect();
    match now {
        Value::Object(map) if beside.iter().any(|value| value.is_object()) => {
            for (key, value) in map {
                let at = if at.is_empty() { key.clone() } else { format!("{at}.{key}") };
                unasked(&at, value, &was.inside(key.as_str()), asked, out);
            }
            if let Was::Itself(was) = was {
                for (key, value) in was.as_object().into_iter().flatten() {
                    if !map.contains_key(key) && !same(value, &Value::Null) {
                        let at = if at.is_empty() { key.clone() } else { format!("{at}.{key}") };
                        unasked(&at, &Value::Null, &Was::Itself(value), asked, out);
                    }
                }
            }
        }
        Value::Array(list)
            if beside.iter().any(|value| {
                value.as_array().is_some_and(|beside| beside.len() == list.len() && beside.iter().all(Value::is_object))
            }) =>
        {
            for (k, value) in list.iter().enumerate() {
                unasked(&format!("{at}[{k}]"), value, &was.inside(k), asked, out);
            }
        }
        now if at.starts_with("scene") && now.to_string().len() > MAX_SCENE_CHARS => {
            out.insert(at.to_owned(), json!("set by Nuzky; read it with get_state(clip_ids)"));
        }
        now => {
            out.insert(at.to_owned(), now.clone());
        }
    }
}

fn row(track: &Track, clip: &Clip) -> Value {
    let mut row = vec![json!(clip.id), json!(track.id), json!(clip.start_us), json!(clip.duration_us)];
    if let Some(source) = source_in(clip).filter(|source| *source != 0) {
        row.push(json!(source));
    }
    Value::Array(row)
}

fn source_in(clip: &Clip) -> Option<i64> {
    match &clip.content {
        ClipContent::Media { source_in_us, .. } => Some(*source_in_us),
        _ => None,
    }
}

/// Whether `piece` can be a part of `whole`, as after a cut through it.
fn part_of(whole: &Clip, piece: &Clip) -> bool {
    match (&whole.content, &piece.content) {
        (
            ClipContent::Media { asset_id, source_in_us, speed, .. },
            ClipContent::Media { asset_id: of, source_in_us: from, .. },
        ) => {
            let length = (whole.duration_us as f64 * f64::from(*speed)) as i64;
            asset_id == of && (*source_in_us..=source_in_us + length).contains(from)
        }
        (ClipContent::Text { text, .. }, ClipContent::Text { text: part, .. }) => text.contains(part.as_str()),
        _ => false,
    }
}

/// Values Nuzky set, and the clips it set them on.
type Set<'a> = (Map<String, Value>, Vec<(&'a Track, &'a Clip)>);

fn lies<'a>(track: &'a Track, clip: &Clip) -> (&'a str, i64, i64) {
    (&track.id, clip.start_us, clip.end_us())
}

/// `[track_id, how many clips, startUs of the first, end of the last]` for each track.
fn on_tracks<'a>(clips: impl Iterator<Item = (&'a str, i64, i64)>) -> Value {
    let mut tracks: Vec<(&str, usize, i64, i64)> = Vec::new();
    for (track, start, end) in clips {
        match tracks.iter_mut().find(|on| on.0 == track) {
            Some(on) => *on = (track, on.1 + 1, on.2.min(start), on.3.max(end)),
            None => tracks.push((track, 1, start, end)),
        }
    }
    json!(tracks)
}

/// `asked`: the batch as the agent sent it; `added` edits were put before it.
pub(crate) fn told(before: &Project, after: &Project, outcome: &EditOutcome, asked: &Value, added: usize) -> Value {
    let edits: Vec<Asked> = asked.as_array().into_iter().flatten().map(Asked::of).collect();
    let mut names: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, edit) in asked.as_array().into_iter().flatten().enumerate() {
        let mut said = HashSet::new();
        strings(edit, &mut said);
        said.into_iter().for_each(|name| names.entry(name).or_default().push(k));
    }
    let mut made: HashMap<&str, usize> = HashMap::new();
    for (k, ids) in outcome.selected_by.iter().enumerate().skip(added) {
        ids.iter().for_each(|id| {
            made.entry(id).or_insert(k - added);
        });
    }
    let old: HashMap<&str, (&Track, &Clip)> =
        before.tracks_beside(after).flat_map(|t| t.clips.iter().map(move |c| (c.id.as_str(), (t, c)))).collect();
    let fresh = new_clip();

    let mut created: Vec<(usize, Value)> = Vec::new();
    let mut changed: Vec<Value> = Vec::new();
    let mut shifted: Vec<(&Track, &Clip)> = Vec::new();
    let mut moved: Vec<(Value, i64, i64)> = Vec::new();
    let mut as_sent = 0;
    let mut set: BTreeMap<String, Set> = BTreeMap::new();
    for track in after.tracks_beside(before) {
        let mut goes_on = false;
        for clip in &track.clips {
            let went_on = std::mem::take(&mut goes_on);
            let id = clip.id.as_str();
            let was = old.get(id).copied();
            if was.is_some_and(|(t, c)| t.id == track.id && c == clip) {
                continue;
            }
            let by_name = names.get(id).map(Vec::as_slice).unwrap_or_default();
            if let Some((t, c)) = was
                && t.id == track.id
                && by_name.is_empty()
                && *clip == (Clip { start_us: clip.start_us, ..c.clone() })
            {
                let by = clip.start_us - c.start_us;
                match moved.last_mut().filter(|last| went_on && last.2 == by) {
                    Some(last) => last.1 += 1,
                    None => moved.push((json!([track.id, id, clip.start_us]), 1, by)),
                }
                goes_on = true;
                shifted.push((track, clip));
                continue;
            }
            let mut about: Vec<usize> = by_name.to_vec();
            about.extend(names.get(track.id.as_str()).into_iter().flatten());
            about.extend(made.get(id));
            if about.is_empty() && was.is_none() {
                about = (0..edits.len()).collect();
            }
            let asks: Vec<&Asked> = about.iter().map(|k| &edits[*k]).collect();
            let now = flat(clip);
            let like: Vec<Value> = match was {
                Some((_, c)) => vec![flat(c)],
                None => {
                    // A piece, a copy or a frame of a clip has what that clip had.
                    let named = old
                        .iter()
                        .filter(|(id, _)| names.get(*id).is_some_and(|by| by.iter().any(|k| about.contains(k))));
                    let whole = before.tracks_beside(after).filter(|t| t.id == track.id).flat_map(|t| &t.clips);
                    let whole = whole.filter(|c| part_of(c, clip)).take(1);
                    named.map(|(_, (_, c))| *c).chain(whole).map(flat).chain([fresh.clone()]).collect()
                }
            };
            let had = if was.is_some() { Was::Itself(&like[0]) } else { Was::Any(like.iter().collect()) };
            let mut values = Map::new();
            unasked("", &now, &had, &asks, &mut values);
            let quiet = values.is_empty();
            if !quiet {
                set.entry(json!(values).to_string()).or_insert_with(|| (values, Vec::new())).1.push((track, clip));
            }
            match was {
                None => created.push((made.get(id).copied().unwrap_or(usize::MAX), row(track, clip))),
                Some((t, c)) => {
                    let place = |t: &Track, c: &Clip| (t.id.clone(), c.start_us, c.duration_us, source_in(c));
                    if place(t, c) != place(track, clip) {
                        changed.push(row(track, clip));
                    } else if quiet {
                        as_sent += 1;
                    }
                }
            }
        }
    }
    // In the order of the edits that made them, so the agent knows which is which.
    created.sort_by_key(|(edit, _)| *edit);
    let created: Vec<Value> = created.into_iter().map(|(_, row)| row).collect();
    let moved: Vec<Value> = moved
        .into_iter()
        .map(|(mut run, clips, by)| {
            run.as_array_mut().into_iter().for_each(|run| run.extend([json!(clips), json!(by)]));
            run
        })
        .collect();

    let mut told = json!({});
    for (field, rows) in [("created", created), ("changed", changed)] {
        if rows.len() <= MAX_ROWS {
            told[field] = json!(rows);
        } else {
            told[format!("{field}_on")] = on_tracks(
                rows.iter()
                    .filter_map(|row| Some((row[1].as_str()?, row[2].as_i64()?, row[2].as_i64()? + row[3].as_i64()?))),
            );
        }
    }
    if moved.len() > MAX_ROWS {
        told["moved_on"] = on_tracks(shifted.iter().map(|(track, clip)| lies(track, clip)));
    } else if !moved.is_empty() {
        told["moved"] = json!(moved);
    }
    if as_sent > 0 {
        told["changed_as_sent"] = json!(as_sent);
    }
    let (asked_gone, gone): (Vec<&String>, Vec<&String>) =
        outcome.removed.iter().partition(|id| names.contains_key(id.as_str()));
    if !gone.is_empty() {
        told["removed"] = json!(gone);
    }
    if !asked_gone.is_empty() {
        told["removed_as_sent"] = json!(asked_gone.len());
    }
    let (mut chars, mut also) = (0, Vec::new());
    let mut set: Vec<_> = set.into_values().collect();
    set.sort_by_key(|(_, clips)| std::cmp::Reverse(clips.len()));
    let set: Vec<Value> = set
        .into_iter()
        .filter_map(|(values, clips)| {
            let ids = || clips.iter().map(|(_, clip)| clip.id.as_str());
            let group = if clips.len() <= MAX_ROWS {
                json!([values, ids().collect::<Vec<_>>()])
            } else {
                json!([values, on_tracks(clips.iter().map(|(track, clip)| lies(track, clip)))])
            };
            chars += group.to_string().len();
            if chars > MAX_CHARS {
                also.extend(ids());
                return None;
            }
            Some(group)
        })
        .collect();
    if !set.is_empty() {
        told["set_by_nuzky"] = json!(set);
    }
    if !also.is_empty() {
        told["set_by_nuzky_omitted"] = json!(also);
    }
    told
}

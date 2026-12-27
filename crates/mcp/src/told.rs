//! What apply_edits tells the agent about its batch: where each clip is now, and every value that is not as the batch
//! asked. Each clip is compared with what it would be had Nuzky done exactly as it was told, so a value it limited, chose
//! or ignored comes out as a difference. What is as it was sent is only counted.

use std::collections::{BTreeMap, HashMap, HashSet};

use nuzky_engine::{
    Project,
    edit::{AnimationSlot, EditCmd, EditOutcome},
    graphics::scene,
    model::{Animation, Clip, ClipContent, Track, Transform},
};
use serde_json::{Map, Value, json};

use crate::compact::is_usual;

/// More clips than this are given as how many and where on each track.
const MAX_ROWS: usize = 24;
/// Values Nuzky set that take more than this are left out, with the clips that have them named.
const MAX_CHARS: usize = 2_500;
/// A part of a graphic's scene longer than this is named without its value.
const MAX_SCENE_CHARS: usize = 300;
/// How many clips a new one is compared with to find the one it came from.
const MAX_ORIGINS: usize = 6;
/// Fields that follow from others the answer gives, or that no agent sets.
const NOT_TOLD: &[&str] =
    &["type", "id", "startUs", "durationUs", "sourceInUs", "sceneUs", "offsetUs", "words", "cues", "reading"];
/// What a clip has beside its content.
const OF_THE_CLIP: &[&str] = &[
    "id",
    "startUs",
    "durationUs",
    "animIn",
    "animOut",
    "animLoop",
    "keyframes",
    "transitionIn",
    "effects",
    "layer",
    "reading",
];

type Fields = Map<String, Value>;

/// What an edit asks of a clip: a whole field, parts of one that keeps the rest, or places in a graphic's scene.
enum Wish {
    Whole(&'static str, Value),
    Parts(&'static str, Value),
    Places(BTreeMap<String, Value>),
}

/// The fields of updateClip by the name the clip keeps them under.
fn clip_field(name: &str) -> Option<&'static str> {
    const NAMES: &[&str] = &[
        "transform",
        "volume",
        "text",
        "style",
        "speed",
        "keepPitch",
        "reverse",
        "ramp",
        "adjust",
        "fadeInUs",
        "fadeOutUs",
        "cleanVoice",
        "dereverb",
        "normalize",
        "leveler",
        "shape",
        "duckDb",
        "voiceEffect",
        "equalizer",
        "room",
        "mono",
        "background",
        "eyeContact",
        "flipHorizontal",
        "flipVertical",
        "stabilize",
        "enhance",
        "log",
        "lut",
        "chromaKey",
        "cutout",
    ];
    if name == "shapeStyle" { Some("style") } else { NAMES.iter().copied().find(|known| *known == name) }
}

fn value(of: &impl serde::Serialize) -> Value {
    serde_json::to_value(of).unwrap_or_default()
}

/// What `edit` asks of `clip`; `made`: this edit put the clip there.
fn wishes(edit: &EditCmd, clip: &Clip, made: bool) -> Vec<Wish> {
    use Wish::{Parts, Whole};
    let given = |field: &'static str, given: Option<Value>| given.map(|value| Whole(field, value));
    match edit {
        EditCmd::UpdateClip { clip_id, .. } if *clip_id == clip.id => {
            let Value::Object(fields) = value(edit) else { return Vec::new() };
            let sent = fields.into_iter().filter(|(_, value)| !value.is_null());
            // A shape without corners, border and shadow is how one is taken off.
            let plain = value(&nuzky_engine::model::Shape::default());
            let sent = sent.map(|(name, value)| if value == plain { (name, Value::Null) } else { (name, value) });
            sent.filter_map(|(name, value)| Some(Whole(clip_field(&name)?, value))).collect()
        }
        EditCmd::SetAnimation { clip_id, slot, animation } if *clip_id == clip.id => {
            let field = if matches!(slot, AnimationSlot::In) { "animIn" } else { "animOut" };
            vec![Whole(field, value(animation))]
        }
        EditCmd::SetLoop { clip_id, r#loop } if *clip_id == clip.id => vec![Whole("animLoop", value(r#loop))],
        EditCmd::SetTransition { clip_id, transition } if *clip_id == clip.id => {
            vec![Whole("transitionIn", value(transition))]
        }
        EditCmd::SetKeyframes { clip_id, keyframes } if *clip_id == clip.id => {
            let mut keyframes = keyframes.clone();
            keyframes.sort_by_key(|key| key.t_us);
            vec![Whole("keyframes", value(&keyframes))]
        }
        EditCmd::SetEffects { clip_id, effects } if *clip_id == clip.id => vec![Whole("effects", value(effects))],
        EditCmd::ReplaceClip { clip_id, asset_id, .. } if *clip_id == clip.id => {
            vec![Whole("assetId", json!(asset_id))]
        }
        EditCmd::UpdateGraphic { clip_id, scene, set, values, .. } if *clip_id == clip.id => {
            let places = set.clone().map(Wish::Places);
            let values = values.as_ref().map(|values| Parts("values", value(values)));
            given("scene", scene.clone()).into_iter().chain(places).chain(values).collect()
        }
        EditCmd::RestyleTrack { style, transform, .. } => {
            let style = style.as_ref().map(|style| Parts("style", value(style)));
            let transform = transform.as_ref().map(|transform| Parts("transform", without_null(value(transform))));
            style.into_iter().chain(transform).collect()
        }
        EditCmd::AddClip { asset_id, .. } if made => vec![Whole("assetId", json!(asset_id))],
        EditCmd::AddOverlay { asset_id, transform, anim_in, anim_out, .. }
        | EditCmd::AddPictureInPicture { asset_id, transform, anim_in, anim_out, .. }
            if made =>
        {
            [Whole("assetId", json!(asset_id))].into_iter().chain(placed(transform, anim_in, anim_out)).collect()
        }
        EditCmd::AddSticker { asset_id, transform, .. } if made => {
            let place = given("transform", transform.as_ref().map(value));
            [Whole("assetId", json!(asset_id))].into_iter().chain(place).collect()
        }
        EditCmd::AddText { text, style, transform, anim_in, anim_out, .. } if made => {
            let text = [Whole("text", json!(text)), Whole("style", value(style))];
            text.into_iter().chain(placed(transform, anim_in, anim_out)).collect()
        }
        EditCmd::AddShape { kind, style, transform, .. } if made => [
            given("kind", Some(value(kind))),
            given("style", style.as_ref().map(value)),
            given("transform", transform.as_ref().map(value)),
        ]
        .into_iter()
        .flatten()
        .collect(),
        EditCmd::AddGraphic { scene, values, transform, .. } if made => [
            given("scene", Some(scene.clone())),
            given("values", values.as_ref().map(value)),
            given("transform", transform.as_ref().map(value)),
        ]
        .into_iter()
        .flatten()
        .collect(),
        EditCmd::AddAdjustment { adjust, effects, .. } if made => {
            let effects = given("effects", effects.as_ref().map(value));
            given("adjust", adjust.as_ref().map(value)).into_iter().chain(effects).collect()
        }
        EditCmd::AddCaptions { segments, style, anim_in, anim_out, transform, .. }
        | EditCmd::ReplaceCaptions { segments, style, anim_in, anim_out, transform, .. }
            if made =>
        {
            let said = match &clip.content {
                ClipContent::Text { text, .. } => segments.iter().find(|segment| segment.text == *text),
                _ => None,
            };
            let place = transform.as_ref().map(|transform| Parts("transform", without_null(value(transform))));
            [Whole("style", value(style)), Whole("animIn", value(anim_in)), Whole("animOut", value(anim_out))]
                .into_iter()
                .chain(said.map(|segment| Whole("text", json!(segment.text))))
                .chain(place)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Where a new clip goes and how it moves, of what its edit gave.
fn placed(
    transform: &Option<Transform>,
    anim_in: &Option<Animation>,
    anim_out: &Option<Animation>,
) -> impl Iterator<Item = Wish> {
    let fields = [
        ("transform", transform.as_ref().map(value)),
        ("animIn", anim_in.as_ref().map(value)),
        ("animOut", anim_out.as_ref().map(value)),
    ];
    fields.into_iter().filter_map(|(field, value)| Some(Wish::Whole(field, value?)))
}

fn without_null(mut patch: Value) -> Value {
    if let Some(patch) = patch.as_object_mut() {
        patch.retain(|_, value| !value.is_null());
    }
    patch
}

/// The clip's fields and its content's together, as the project saves them.
fn flat(clip: &Clip) -> Fields {
    let Value::Object(mut fields) = value(clip) else { return Map::new() };
    if let Some(Value::Object(content)) = fields.remove("content") {
        fields.extend(content);
    }
    if let Some(style) = fields.get_mut("style").and_then(Value::as_object_mut) {
        style.remove("evenLines");
    }
    fields
}

/// `fields` as the project would save them: without what no such clip has and what is as it starts.
fn saved(fields: Fields) -> Fields {
    let (own, content): (Fields, Fields) =
        fields.clone().into_iter().partition(|(name, _)| OF_THE_CLIP.contains(&name.as_str()));
    let mut clip = own;
    clip.insert("content".into(), Value::Object(content));
    serde_json::from_value::<Clip>(Value::Object(clip)).map_or(fields, |clip| flat(&clip))
}

/// A clip like `clip` before anything is set on it.
fn new_like(clip: &Clip) -> Fields {
    let empty = |kind: &str| json!({"id": "", "startUs": 0, "durationUs": 0, "type": kind});
    let mut fields = match &clip.content {
        ClipContent::Media { .. } => json!({"assetId": "", "sourceInUs": 0}),
        ClipContent::Text { .. } => json!({"text": "", "style": {"fontSize": 0.0, "color": ""}}),
        ClipContent::Adjustment { .. } => json!({}),
        ClipContent::Shape { kind, style, .. } => json!({"kind": kind, "style": style}),
        ClipContent::Graphic { .. } => json!({"scene": {}, "sceneUs": 0}),
    };
    if let (Some(fields), Value::Object(shared)) =
        (fields.as_object_mut(), empty(value(&clip.content)["type"].as_str().unwrap_or_default()))
    {
        fields.extend(shared);
    }
    let Value::Object(fields) = fields else { return Map::new() };
    let mut fields = saved(fields);
    if let ClipContent::Shape { .. } = &clip.content {
        fields.remove("style");
    }
    fields
}

/// Whether a clip without `field` ignores `asked`: a video clip would keep it.
fn ignored(field: &str, asked: &Value) -> bool {
    let video = json!({"id": "", "startUs": 0, "durationUs": 0, "type": "media", "assetId": "", "sourceInUs": 0});
    let Value::Object(mut video) = video else { return false };
    if ["text", "style"].contains(&field) {
        return true;
    }
    video.insert(field.to_owned(), asked.clone());
    saved(video).get(field).is_some_and(|kept| !is_usual(field, kept) && *kept != json!(0.0) && *kept != json!(false))
}

/// Every value of `now` that differs from `then`, by its path; what is gone is null.
fn differences(at: &str, then: &Value, now: &Value, out: &mut Fields) {
    if then == now {
        return;
    }
    match (then, now) {
        (Value::Object(then), Value::Object(now)) => {
            for key in then.keys().chain(now.keys().filter(|key| !then.contains_key(*key))) {
                let at = if at.is_empty() { key.clone() } else { format!("{at}.{key}") };
                differences(&at, then.get(key).unwrap_or(&Value::Null), now.get(key).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(then), Value::Array(now)) if then.len() == now.len() && now.iter().all(Value::is_object) => {
            for (k, (then, now)) in then.iter().zip(now).enumerate() {
                differences(&format!("{at}[{k}]"), then, now, out);
            }
        }
        (_, now) => {
            out.insert(at.to_owned(), now.clone());
        }
    }
}

/// What about `clip` is not as `edits` asked, had it been `then` before them.
fn not_as_asked(then: Fields, clip: &Clip, edits: &[(&EditCmd, bool)]) -> Fields {
    let mut then = then;
    let mut asked = Vec::new();
    for (edit, made) in edits {
        for wish in wishes(edit, clip, *made) {
            match wish {
                Wish::Whole(field, value) => {
                    asked.push(field);
                    then.insert(field.into(), value);
                }
                Wish::Parts(field, parts) => {
                    let whole = then.entry(field).or_insert_with(|| json!({}));
                    if let (Some(whole), Value::Object(parts)) = (whole.as_object_mut(), parts) {
                        whole.extend(parts);
                    }
                }
                Wish::Places(places) => {
                    for (path, value) in places {
                        // The engine refused the whole batch if a path were wrong.
                        let _ = scene::set(then.entry("scene").or_insert_with(|| json!({})), &path, value);
                    }
                }
            }
        }
    }
    let sent = then.clone();
    let then = saved(then);
    let now = flat(clip);
    let mut out = Map::new();
    differences("", &Value::Object(then), &Value::Object(now.clone()), &mut out);
    for field in asked {
        if !now.contains_key(field)
            && !out.contains_key(field)
            && !sent[field].is_null()
            && ignored(field, &sent[field])
        {
            out.insert(field.into(), Value::Null);
        }
    }
    let as_source = |path: &str, value: &Value| {
        edits.iter().any(|(edit, _)| match edit {
            EditCmd::PasteAttributes { source, .. } => {
                let pointer = format!("/{}", path.replace(['.', '['], "/").replace(']', ""));
                Value::Object(flat(&source.clip)).pointer(&pointer).unwrap_or(&Value::Null) == value
            }
            _ => false,
        })
    };
    out.retain(|path, value| {
        !NOT_TOLD.contains(&path.split(['.', '[']).next().unwrap_or(path)) && !as_source(path, value)
    });
    for (path, value) in &mut out {
        if path.starts_with("scene") && value.to_string().len() > MAX_SCENE_CHARS {
            *value = json!("set by Nuzky; read it with get_state(clip_ids)");
        }
    }
    let gave_cues = edits.iter().any(|(edit, _)| {
        matches!(edit, EditCmd::AddGraphic { cues: Some(_), .. } | EditCmd::UpdateGraphic { cues: Some(_), .. })
    });
    if let ClipContent::Graphic { cues, .. } = &clip.content
        && gave_cues
    {
        let loose: Vec<&str> = cues.iter().filter(|cue| cue.asset_id.is_empty()).map(|cue| cue.name.as_str()).collect();
        if !loose.is_empty() {
            out.insert("cues".into(), json!(format!("nothing plays at {}, so no cut moves them", loose.join(", "))));
        }
    }
    out
}

/// Whether `edit` puts something new on the timeline, rather than a piece or a copy of what is there.
fn puts_new(edit: &EditCmd) -> bool {
    matches!(
        edit,
        EditCmd::AddClip { .. }
            | EditCmd::AddOverlay { .. }
            | EditCmd::AddPictureInPicture { .. }
            | EditCmd::AddSticker { .. }
            | EditCmd::AddText { .. }
            | EditCmd::AddShape { .. }
            | EditCmd::AddGraphic { .. }
            | EditCmd::AddAdjustment { .. }
            | EditCmd::AddCaptions { .. }
            | EditCmd::ReplaceCaptions { .. }
    )
}

/// Whether both show the same thing, as the pieces of one clip do.
fn alike(a: &Clip, b: &Clip) -> bool {
    match (&a.content, &b.content) {
        (ClipContent::Media { asset_id: a, .. }, ClipContent::Media { asset_id: b, .. }) => a == b,
        (ClipContent::Text { style: a, .. }, ClipContent::Text { style: b, .. }) => a == b,
        (ClipContent::Shape { kind: a, style: x, .. }, ClipContent::Shape { kind: b, style: y, .. }) => {
            a == b && x == y
        }
        (ClipContent::Graphic { scene: a, .. }, ClipContent::Graphic { scene: b, .. }) => a == b,
        (ClipContent::Adjustment { adjust: a, .. }, ClipContent::Adjustment { adjust: b, .. }) => a == b,
        _ => false,
    }
}

/// The clips a new one may have come from, as they were before the batch and are after it: never one made beside it,
/// which would hide what Nuzky chose for both, and none for an edit that puts something new there.
fn origins<'a>(
    before: &'a Project,
    after: &'a Project,
    track: &Track,
    clip: &Clip,
    edit: Option<&'a EditCmd>,
    named: &HashSet<&str>,
    made: &HashMap<String, usize>,
) -> Vec<&'a Clip> {
    let clips = || before.tracks_beside(after).chain(after.tracks_beside(before));
    if edit.is_some_and(puts_new) {
        return Vec::new();
    }
    let carried: Vec<&Clip> = match edit {
        Some(EditCmd::PasteClips { clips, .. }) => clips.iter().map(|copied| &copied.clip).collect(),
        Some(EditCmd::ReplaceMainClips { clips }) => clips.iter().collect(),
        _ => Vec::new(),
    };
    let sources =
        clips().flat_map(|track| &track.clips).filter(|c| !made.contains_key(&c.id) && named.contains(c.id.as_str()));
    let wholes = clips().filter(|t| t.id == track.id).flat_map(|t| &t.clips);
    let wholes = wholes.filter(|c| !made.contains_key(&c.id) && part_of(c, clip));
    let all: Vec<&Clip> = carried.into_iter().chain(sources).chain(wholes).collect();
    let mut same = all.iter().copied().filter(|origin| origin.content == clip.content).peekable();
    if same.peek().is_some() { same.take(MAX_ORIGINS).collect() } else { all.into_iter().take(MAX_ORIGINS).collect() }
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

/// Whether `edit` asked for `gone`, a clip of `track`, to go.
fn asked_away(edit: &EditCmd, track: &Track, gone: &Clip) -> bool {
    match edit {
        EditCmd::DeleteClips { clip_ids } => clip_ids.contains(&gone.id),
        EditCmd::ReplaceCaptions { track_id, ranges, .. } => {
            let within = |at: i64| {
                ranges.as_ref().is_none_or(|ranges| ranges.iter().any(|r| (r.start_us..r.end_us).contains(&at)))
            };
            *track_id == track.id && within(gone.start_us)
        }
        _ => false,
    }
}

/// Whether `edit` says where the clip `id` goes or how long it is, so the answer says where it is even when a limit
/// left it as it was.
fn places(edit: &EditCmd, id: &str) -> bool {
    match edit {
        EditCmd::TrimClip { clip_id, .. }
        | EditCmd::MoveClip { clip_id, .. }
        | EditCmd::ReplaceClip { clip_id, .. } => clip_id == id,
        EditCmd::MoveClips { clip_ids, .. } => clip_ids.iter().any(|named| named == id),
        _ => false,
    }
}

/// The canvas as it is, when the batch asked for another.
fn canvas_not_as_asked(after: &Project, asked: &[EditCmd]) -> Option<Value> {
    // Another timeline, which the batch may have opened since, has a canvas of its own.
    if asked.iter().any(crate::tools::on_timelines) {
        return None;
    }
    let set = asked.iter().rev().find(|edit| matches!(edit, EditCmd::SetCanvas { .. }))?;
    let (set, canvas) = (value(set), value(&after.canvas));
    let fields = ["width", "height", "background", "backgroundBlur", "fps"];
    let limited = fields.iter().filter(|field| !set[**field].is_null() && set[**field] != canvas[**field]);
    let limited: Fields = limited.map(|field| ((*field).to_owned(), canvas[*field].clone())).collect();
    (!limited.is_empty()).then_some(Value::Object(limited))
}

/// `asked`: the batch as the agent sent it; `added` edits were put before it.
pub(crate) fn told(before: &Project, after: &Project, outcome: &EditOutcome, asked: &[EditCmd], added: usize) -> Value {
    let sent: Vec<Value> = asked.iter().map(value).collect();
    let names: Vec<HashSet<&str>> = sent
        .iter()
        .map(|edit| {
            let mut said = HashSet::new();
            strings(edit, &mut said);
            said
        })
        .collect();
    let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, said) in names.iter().enumerate() {
        said.iter().for_each(|name| by_name.entry(name).or_default().push(k));
    }
    let made_by = |id: &str| outcome.made_by.get(id).and_then(|edit| edit.checked_sub(added));
    let old: HashMap<&str, (&Track, &Clip)> =
        before.tracks_beside(after).flat_map(|t| t.clips.iter().map(move |c| (c.id.as_str(), (t, c)))).collect();

    let restyles: Vec<(usize, &str)> = asked
        .iter()
        .enumerate()
        .filter_map(|(k, edit)| match edit {
            EditCmd::RestyleTrack { track_id, .. } => Some((k, track_id.as_str())),
            _ => None,
        })
        .collect();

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
            let named = by_name.get(id);
            let same = was.is_some_and(|(t, c)| t.id == track.id && c == clip);
            let made = made_by(id);
            let mut about: Vec<usize> = named.into_iter().flatten().copied().collect();
            about.extend(
                restyles
                    .iter()
                    .filter(|(k, styled)| match (was, made) {
                        (Some((t, _)), _) => t.id == *styled,
                        (None, Some(made)) => made < *k && track.id == *styled,
                        (None, None) => false,
                    })
                    .map(|(k, _)| *k),
            );
            about.extend(made);
            about.sort_unstable();
            about.dedup();
            if same && about.is_empty() {
                continue;
            }
            if let Some((t, c)) = was
                && !same
                && t.id == track.id
                && named.is_none()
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
            let mut edits: Vec<(&EditCmd, bool)> = about.iter().map(|k| (&asked[*k], made == Some(*k))).collect();
            let values = match was {
                Some((_, c)) => not_as_asked(flat(c), clip, &edits),
                None => {
                    let edit = made;
                    let none = HashSet::new();
                    let from = origins(
                        before,
                        after,
                        track,
                        clip,
                        edit.map(|k| &asked[k]),
                        edit.map_or(&none, |k| &names[k]),
                        &outcome.made_by,
                    );
                    // A piece of a clip the batch itself put there is as the edit that put it there asked.
                    if from.is_empty()
                        && let Some(cut) = edit.filter(|k| !puts_new(&asked[*k]))
                    {
                        let beside = track.clips.iter().filter(|other| other.id != clip.id && alike(other, clip));
                        let put = beside.filter_map(|other| made_by(&other.id));
                        let put = put.filter(|k| *k < cut && puts_new(&asked[*k])).max();
                        edits.extend(put.map(|k| (&asked[k], true)));
                    }
                    let mut fields: Vec<Fields> = from.into_iter().map(flat).collect();
                    if fields.is_empty() {
                        fields.push(new_like(clip));
                    }
                    let fields = fields.into_iter();
                    let told = fields.map(|then| not_as_asked(then, clip, &edits));
                    told.min_by_key(Map::len).unwrap_or_default()
                }
            };
            let quiet = values.is_empty();
            if !quiet {
                set.entry(json!(values).to_string()).or_insert_with(|| (values, Vec::new())).1.push((track, clip));
            }
            match was {
                None => created.push((made.unwrap_or(usize::MAX), row(track, clip))),
                Some((t, c)) => {
                    let place = |t: &Track, c: &Clip| (t.id.clone(), c.start_us, c.duration_us, source_in(c));
                    if place(t, c) != place(track, clip) || edits.iter().any(|(edit, _)| places(edit, id)) {
                        changed.push(row(track, clip));
                    } else if quiet && !same {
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
    let gone: Vec<(&Track, &Clip)> = outcome.removed.iter().filter_map(|id| old.get(id.as_str()).copied()).collect();
    let (asked_gone, gone): (Vec<_>, Vec<_>) =
        gone.into_iter().partition(|(track, clip)| asked.iter().any(|edit| asked_away(edit, track, clip)));
    if gone.len() > MAX_ROWS {
        told["removed_on"] = on_tracks(gone.iter().map(|(track, clip)| lies(track, clip)));
    } else if !gone.is_empty() {
        told["removed"] = json!(gone.iter().map(|(_, clip)| &clip.id).collect::<Vec<_>>());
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
    if let Some(canvas) = canvas_not_as_asked(after, asked) {
        told["canvas_set_by_nuzky"] = canvas;
    }
    if !set.is_empty() {
        told["set_by_nuzky"] = json!(set);
    }
    if !also.is_empty() {
        told["set_by_nuzky_omitted"] = json!(also);
    }
    told
}

//! How each cut of a plan will look and sound, before it is made: only the cuts with a problem, each in a line of text
//! with what fixes it, and the punch-ins that hide the jumps of a speaker cut in one shot.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nuzky_engine::{
    Project,
    check::{MOVED, OTHER_PICTURE},
    edit::{EditCmd, MAIN_TRACK, TimeRange},
    model::{Clip, ClipContent, Transform},
    speech::{TimelineWord, Word, is_heard, map_words},
};
use nuzky_vision::joins::Join;
use serde_json::{Value, json};

use crate::{inputs, waveform};

/// How much closer a punch-in is: enough to read as another framing rather than a jump.
pub const PUNCH: f64 = 1.15;
/// A stretch between two changes of framing shorter than this would flicker.
const SHORTEST_PUNCH_US: i64 = 900_000;
/// After this long closer up, the next cut goes back to the clip's own framing, though it shows nothing itself.
const LONGEST_PUNCH_US: i64 = 8_000_000;
/// With no cut to go back at for this long, the jump stays: half a minute closer up is another video.
const NO_RETURN_US: i64 = 25_000_000;
/// A cut is quiet when the sound right at it is this far under the speech around it, or within `ROOM_DB` of the
/// quietest moment there, as a noisy room or street never gets quieter.
const QUIET_DB: f64 = 20.0;
const ROOM_DB: f64 = 6.0;
/// A cut this close to the speech around it goes through the voice. The edges are already where it is quietest, so an
/// agent has nothing to gain from hearing one that is only not silent.
const VOICE_DB: f64 = 10.0;

// Set on 108 pairs of frames that an editor's eye judged without seeing the numbers (docs/AI-ARCHITECTURE.md).
/// The head jumps this share of the picture's width.
const HEAD: f32 = 0.0175;

/// What a cut does to the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// Nothing a viewer notices.
    Smooth,
    /// The same shot with the speaker elsewhere.
    Jump,
    /// Another picture.
    Shot,
}

pub fn look(join: &Join) -> Look {
    let grows = join.grows.map_or(0.0, |g| g.ln().abs());
    if join.changed >= OTHER_PICTURE {
        Look::Shot
    } else if join.moves.is_some_and(|m| m >= HEAD)
        || grows >= 0.12
        || join.turn.is_some_and(|t| t >= 0.15)
        || join.changed >= MOVED
    {
        Look::Jump
    } else {
        Look::Smooth
    }
}

/// The cuts of the main track between two pieces of footage, where the picture can jump.
pub fn picture_cuts(project: &Project) -> Vec<i64> {
    let Some(main) = project.tracks.iter().find(|t| t.id == MAIN_TRACK) else { return Vec::new() };
    main.clips
        .windows(2)
        .filter(|pair| pair[0].end_us() == pair[1].start_us && pair[1].transition_in.is_none())
        .filter(|pair| footage(&pair[0]) && footage(&pair[1]) && !waveform::plays_on(&pair[0], &pair[1]))
        .map(|pair| pair[1].start_us)
        .collect()
}

/// The times of `after`'s picture cuts that `before` does not have, told by what plays on their two sides: the user's
/// own cuts are not the plan's to change.
pub fn new_cuts(before: &Project, after: &Project) -> Vec<i64> {
    let sides = |project: &Project| -> Vec<(i64, [(String, i64); 2])> {
        let Some(main) = project.tracks.iter().find(|t| t.id == MAIN_TRACK) else { return Vec::new() };
        let times = picture_cuts(project);
        main.clips
            .windows(2)
            .filter(|pair| times.contains(&pair[1].start_us))
            .filter_map(|pair| Some((pair[1].start_us, [plays(&pair[0], true)?, plays(&pair[1], false)?])))
            .collect()
    };
    let known = sides(before);
    // Splitting a clip that plays at another speed rounds where it stops.
    let frame = 1_000_000 / i64::from(after.canvas.fps.max(1));
    let same = |a: &(String, i64), b: &(String, i64)| a.0 == b.0 && (a.1 - b.1).abs() <= frame;
    sides(after)
        .into_iter()
        .filter(|(_, [out, into])| !known.iter().any(|(_, [o, i])| same(o, out) && same(i, into)))
        .map(|(t, _)| t)
        .collect()
}

/// The file a clip plays and where in it the clip starts or, `at_end`, stops.
fn plays(clip: &Clip, at_end: bool) -> Option<(String, i64)> {
    let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { return None };
    let played = if at_end { (clip.duration_us as f64 * f64::from(*speed)).round() as i64 } else { 0 };
    Some((asset_id.clone(), source_in_us + played))
}

fn footage(clip: &Clip) -> bool {
    matches!(clip.content, ClipContent::Media { .. })
}

/// What a cut does to the picture, where only the `new` ones may change the framing. Two clips already drawn at another
/// size are a change of framing someone made, so it stands as another shot does.
fn planned(project: &Project, join: &Join, new: &[i64]) -> Look {
    let scale = |clip: &Clip| match &clip.content {
        ClipContent::Media { transform, .. } => transform.scale,
        _ => 1.0,
    };
    let zoomed = project.tracks.iter().find(|t| t.id == MAIN_TRACK).is_some_and(|main| {
        main.clips
            .windows(2)
            .any(|p| p[1].start_us == join.t_us && (scale(&p[0]) / scale(&p[1]).max(1e-3) - 1.0).abs() > 0.01)
    });
    match look(join) {
        _ if zoomed => Look::Shot,
        Look::Jump if !new.contains(&join.t_us) => Look::Smooth,
        look => look,
    }
}

/// Where a punch-in hides the jumps among `joins`: at each jump the framing changes between the clips' own and one
/// closer up, and stays until the next. A cut that shows nothing keeps the framing, unless it has been closer up for
/// `LONGEST_PUNCH_US`, and another shot starts in its own. Each stretch is its start, its end and where the speaker's
/// face is.
fn punched(project: &Project, joins: &[Join], new: &[i64]) -> Vec<(i64, i64, [f32; 2])> {
    let end = project.tracks.iter().find(|t| t.id == MAIN_TRACK).and_then(|t| t.clips.last()).map_or(0, Clip::end_us);
    let looks: Vec<(&Join, Look)> = joins.iter().map(|j| (j, planned(project, j, new))).collect();
    let mut close: Option<[f32; 2]> = None;
    let mut since = 0;
    let mut stretches: Vec<(i64, i64, [f32; 2])> = Vec::new();
    for (i, (join, look)) in looks.iter().enumerate() {
        let changes = looks[i + 1..].iter().find(|(_, l)| *l != Look::Smooth).map_or(end, |(j, _)| j.t_us);
        let back = looks[i + 1..]
            .iter()
            .find(|(j, l)| *l != Look::Smooth || j.t_us - join.t_us >= LONGEST_PUNCH_US)
            .map_or(end, |(j, _)| j.t_us);
        let turned = match look {
            Look::Shot => None,
            Look::Smooth if join.t_us - since < LONGEST_PUNCH_US => close,
            Look::Smooth => None,
            Look::Jump if join.t_us - since < SHORTEST_PUNCH_US || changes - join.t_us < SHORTEST_PUNCH_US => close,
            Look::Jump if close.is_some() => None,
            Look::Jump if back - join.t_us > NO_RETURN_US => None,
            Look::Jump => join.at,
        };
        if turned != close {
            since = join.t_us;
        }
        close = turned;
        if let Some(at) = close {
            let next = looks.get(i + 1).map_or(end, |(j, _)| j.t_us);
            match stretches.last_mut() {
                Some(last) if last.1 == join.t_us && last.2 == at => last.1 = next,
                _ => stretches.push((join.t_us, next, at)),
            }
        }
    }
    stretches
}

/// The edits that hide the jumps among `joins`, on whole clips and around the speaker's face.
pub fn hide_jumps(project: &Project, joins: &[Join], new: &[i64], scale: f64) -> Vec<EditCmd> {
    let Some(main) = project.tracks.iter().find(|t| t.id == MAIN_TRACK) else { return Vec::new() };
    let stretches = punched(project, joins, new);
    let inside = |clip: &Clip| stretches.iter().find(|(a, b, _)| *a <= clip.start_us && clip.end_us() <= *b);
    main.clips
        .iter()
        .filter_map(|clip| Some((clip, inside(clip)?.2)))
        .flat_map(|(clip, at)| closer(clip, at, scale))
        .collect()
}

/// What an agent reads about the cuts of a plan: how many there are and only those with a problem. `words` are the
/// planned timeline's, which `hide_jumps` counts by; it offers those zooms at `punch`, or none for a style that never
/// zooms.
pub fn forecast(
    project: &Project,
    sound: Vec<(i64, Heard)>,
    joins: &[Join],
    new: &[i64],
    words: &[TimelineWord],
    punch: Option<f64>,
) -> Value {
    let picture = picture_cuts(project);
    let times = |kind: Heard| -> Vec<String> {
        sound.iter().filter(|(_, heard)| *heard == kind).map(|(t, _)| seconds(*t)).collect()
    };
    let (running, together) = (times(Heard::Voice), times(Heard::RunTogether));
    let split = |(t, heard): &(i64, Heard)| match heard {
        Heard::Split(fix) => Some(format!("{} s {fix}", seconds(*t))),
        Heard::Voice | Heard::RunTogether => None,
    };
    let mut problems: Vec<String> = sound.iter().filter_map(split).collect();
    if !running.is_empty() {
        problems.push(format!("sound runs through the cut at {} s; hear it", running.join(", ")));
    }
    let jumps: Vec<String> =
        joins.iter().filter(|j| planned(project, j, new) == Look::Jump).map(|j| seconds(j.t_us)).collect();
    let mut answer = json!({"count": new.len()});
    if !together.is_empty() {
        answer["run_together"] = json!(format!(
            "at {} s the speaker runs the words on both sides of the cut into each other, so no quieter place leaves the same words; each kept word plays whole, so these cuts are done",
            together.join(", ")
        ));
    }
    if !joins.is_empty() && joins.len() < picture.len() {
        answer["looked_at_first"] = json!(joins.len());
    }
    if !jumps.is_empty() {
        problems.push(format!("the speaker jumps at {} s", jumps.join(", ")));
        let zooms: Vec<Value> = punched(project, joins, new)
            .into_iter()
            .filter_map(|(start, end, _)| {
                let punch = punch?;
                let inside = |w: &TimelineWord| (start..end).contains(&((w.start_us + w.end_us) / 2));
                let (from, to) = (words.iter().position(inside)?, words.iter().rposition(inside)?);
                Some(json!({"from": from, "to": to, "scale": punch}))
            })
            .collect();
        if !zooms.is_empty() {
            answer["hide_jumps"] = json!(zooms);
        }
    }
    if !problems.is_empty() {
        answer["problems"] = json!(problems);
    }
    answer
}

fn seconds(t: i64) -> String {
    format!("{:.2}", t as f64 / 1e6)
}

/// `clip` drawn `scale` times larger around the point `at` of the canvas, an offset from its centre as a transform's.
fn closer(clip: &Clip, at: [f32; 2], scale: f64) -> Vec<EditCmd> {
    let ClipContent::Media { transform, .. } = &clip.content else { return Vec::new() };
    let zoomed = |t: &Transform| Transform {
        x: at[0] + (t.x - at[0]) * scale as f32,
        y: at[1] + (t.y - at[1]) * scale as f32,
        scale: t.scale * scale as f32,
        ..t.clone()
    };
    let update = json!({"type": "updateClip", "clipId": clip.id, "transform": zoomed(transform)});
    let mut edits: Vec<EditCmd> = serde_json::from_value(update).into_iter().collect();
    if !clip.keyframes.is_empty() {
        let mut keyframes = clip.keyframes.clone();
        for key in &mut keyframes {
            key.transform = zoomed(&key.transform);
        }
        edits.push(EditCmd::SetKeyframes { clip_id: clip.id.clone(), keyframes });
    }
    edits
}

/// How far an edge of a cut moves to find quiet.
const SETTLE_US: i64 = 250_000;
/// What a cut must still take after its edges moved, to be worth making.
const SHORTEST_CUT_US: i64 = 150_000;

/// Whether the sound of every heard file is prepared, so its level can be read.
fn sound_ready(project: &Project, cache: &Path) -> bool {
    let heard = crate::transcript::heard_assets(project);
    project
        .assets
        .iter()
        .filter(|a| heard.contains(&a.id) && nuzky_engine::audio::has_audio(a))
        .all(|a| nuzky_engine::audio::pcm_path(cache, a).exists())
}

fn percentile(levels: &[f64], percent: usize) -> f64 {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len().saturating_sub(1) * percent / 100).copied().unwrap_or(0.0)
}

/// How loud the speech among `levels` is.
fn loud_level(levels: &[f64]) -> f64 {
    percentile(levels, 95)
}

/// The loudest level that is quiet beside `levels`.
fn quiet_level(levels: &[f64]) -> f64 {
    (loud_level(levels) - QUIET_DB).max(levels.iter().copied().fold(f64::INFINITY, f64::min) + ROOM_DB)
}

/// `ranges` with each edge that lies in sound moved to the nearest quiet moment beside it, or else the quietest: word
/// times end before a drawn out word does and start after a breath. An edge only moves into what the cut takes, so
/// nothing more goes, and never reaches one of `words`, a hesitation of `gone` or the join of two clips.
pub fn settled(
    project: &Project,
    words: &[TimelineWord],
    gone: &[TimeRange],
    ranges: Vec<TimeRange>,
    cache: &Path,
) -> Vec<TimeRange> {
    if !sound_ready(project, cache) {
        return ranges;
    }
    let end = project.duration_us();
    let joined = |t: i64| {
        t <= 0 || t >= end || project.tracks.iter().flat_map(|t| &t.clips).any(|c| c.start_us == t || c.end_us() == t)
    };
    let said: Vec<(i64, i64)> =
        words.iter().map(|w| (w.start_us, w.end_us)).chain(gone.iter().map(|g| (g.start_us, g.end_us))).collect();
    // `into` is where the rest of the cut lies: 1 after the edge, -1 before it.
    let quiet = |t: i64, into: i64| {
        if joined(t) {
            return t;
        }
        let low = said.iter().map(|w| w.1).filter(|&e| e <= t).max().unwrap_or(0).max(t - SETTLE_US);
        let high = said.iter().map(|w| w.0).filter(|&s| s >= t).min().unwrap_or(end).min(t + SETTLE_US);
        let clips = || project.tracks.iter().flat_map(|t| &t.clips).filter(|c| footage(c));
        let edges = || clips().flat_map(|c| [c.start_us, c.end_us()]);
        let low = edges().filter(|&e| e <= t).max().unwrap_or(0).max(low);
        let high = edges().filter(|&e| e >= t).min().unwrap_or(end).min(high);
        let (low, high) = if into > 0 { (t, high) } else { (low, t) };
        let from = (t - 300_000).max(0);
        let Ok(levels) = inputs::speech_levels(project, cache, from, (t + 300_000).min(end)) else { return t };
        let limit = quiet_level(&levels);
        let at = |i: usize| from + i as i64 * inputs::LEVEL_BLOCK_US;
        let here = ((t - from) / inputs::LEVEL_BLOCK_US) as usize;
        if levels.get(here).is_none_or(|l| *l <= limit) {
            return t;
        }
        let reach = || (0..levels.len()).filter(|&i| (low..=high).contains(&at(i)));
        let quietest =
            || reach().min_by(|&a, &b| levels[a].total_cmp(&levels[b])).filter(|&i| levels[i] <= levels[here] - 3.0);
        reach().filter(|&i| levels[i] <= limit).min_by_key(|&i| i.abs_diff(here)).or_else(quietest).map_or(t, at)
    };
    ranges
        .into_iter()
        .map(|r| {
            let moved = TimeRange { start_us: quiet(r.start_us, 1), end_us: quiet(r.end_us, -1) };
            if moved.end_us - moved.start_us >= SHORTEST_CUT_US { moved } else { r }
        })
        .collect()
}

/// Whether `level` is a voice beside `levels`, rather than only not silent.
fn in_voice(level: f64, levels: &[f64]) -> bool {
    level > quiet_level(levels) && level > loud_level(levels) - VOICE_DB
}

/// `delete` with each range that would cut through a voice moved along the words to where the same text goes between two
/// quiet moments: of "And one is, and one is" either "And one is" or "one is, and" can go, and what is left reads the
/// same. A range without such a place stays, and ranges that touch are one cut, so they move as one.
pub fn in_quiet(project: &Project, words: &[TimelineWord], delete: &[[usize; 2]], cache: &Path) -> Vec<[usize; 2]> {
    let unknown = delete.iter().any(|&[from, to]| from > to || to >= words.len());
    if unknown || !sound_ready(project, cache) {
        return delete.to_vec();
    }
    let mut sorted = delete.to_vec();
    sorted.sort_unstable();
    let mut moved: Vec<[usize; 2]> = Vec::new();
    for [from, to] in sorted {
        match moved.last_mut() {
            Some(last) if from <= last[1] + 1 => last[1] = last[1].max(to),
            _ => moved.push([from, to]),
        }
    }
    let end = project.duration_us();
    let mut speech = inputs::Speech::of(project, cache);
    // Whether a voice fills all of the gap before the word `i`, so no edge there lies in quiet.
    let mut voiced = |i: usize| {
        let (Some(before), Some(after)) = (i.checked_sub(1).and_then(|b| words.get(b)), words.get(i)) else {
            return false;
        };
        if before.clip_id != after.clip_id {
            return false;
        }
        let (a, b) = (before.end_us.min(after.start_us), after.start_us.max(before.end_us));
        let from = (a - BESIDE_US).max(0);
        let Ok(power) = speech.power(from, (b + BESIDE_US).min(end)) else { return false };
        let levels = inputs::levels(&power);
        let block = |t: i64| ((t - from) / inputs::LEVEL_BLOCK_US) as usize;
        let quietest = levels[block(a).min(levels.len())..(block(b) + 1).min(levels.len())]
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        quietest.is_finite() && in_voice(quietest, &levels)
    };
    let same = |a: usize, b: usize| {
        words.get(a).zip(words.get(b)).is_some_and(|(a, b)| a.clip_id == b.clip_id && a.text.trim() == b.text.trim())
    };
    let mut clear = |[from, to]: [usize; 2]| !voiced(from) && !voiced(to + 1);
    for i in 0..moved.len() {
        let [from, to] = moved[i];
        if clear([from, to]) {
            continue;
        }
        // Up to words that go anyway: beside them the two would be one cut, and past them other words would be left.
        let free = |&[a, b]: &[usize; 2]| moved.iter().enumerate().all(|(j, &[c, d])| j == i || d + 1 < a || b + 1 < c);
        let earlier = (1..=from).map(|k| [from - k, to - k]).take_while(|r| same(r[0], r[1] + 1) && free(r));
        let later = (1..words.len() - to).map(|k| [from + k, to + k]).take_while(|r| same(r[0] - 1, r[1]) && free(r));
        let mut places: Vec<_> = earlier.chain(later).collect();
        places.sort_by_key(|r| r[0].abs_diff(from));
        if let Some(place) = places.into_iter().find(|&r| clear(r)) {
            moved[i] = place;
        }
    }
    moved
}

/// How much sound on each side of a pause says how loud the speech and the room are: enough to hold a word, however
/// much of the pause a slow pace keeps.
const BESIDE_US: i64 = 1_000_000;

const SAME_SENTENCE_GAP_US: i64 = 200_000;
const LONGER_THAN_A_CLICK_US: i64 = 60_000;
const LISTENED_PAST_AN_EDGE_US: i64 = SAME_SENTENCE_GAP_US + LONGER_THAN_A_CLICK_US;
const ROOM_BESIDE_UNWRITTEN_WORDS_US: i64 = 80_000;

/// Pauses each thread listens to at least; an hour of talk has hundreds, and the Transcript panel waits for them.
const LEAST_PER_THREAD: usize = 8;

/// What `ranges` cut once no pause among them is cut in the middle of a voice, such as an "uh" recognition did not
/// write, or words it left out: the louder edge moves further into the pause until both sides meet in quiet that lasts
/// (`SAME_SENTENCE_GAP_US`), or else clear of the voice, and `None` is a pause without room for that, which stays whole. A range
/// that takes one of `words` or a hesitation of `gone` was chosen, so it is cut as asked. Only the clips that say the
/// words are heard, so music beside them is no voice.
pub fn clear_of_voice(
    project: &Project,
    words: &[TimelineWord],
    gone: &[TimeRange],
    ranges: &[TimeRange],
    cache: &Path,
) -> Vec<Option<TimeRange>> {
    if !sound_ready(project, cache) {
        return ranges.iter().copied().map(Some).collect();
    }
    let end = project.duration_us();
    let speaks: HashSet<&str> = words.iter().map(|w| w.clip_id.as_str()).collect();
    let mut speaking = project.clone();
    for track in &mut speaking.tracks {
        track.clips.retain(|c| speaks.contains(c.id.as_str()));
    }
    let spans: Vec<(i64, i64)> =
        speaking.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.start_us, c.end_us())).collect();
    let edges = || spans.iter().flat_map(|&(start, end)| [start, end]);
    let level = |sound: &[f64]| 10.0 * (sound.iter().sum::<f64>() / sound.len() as f64).max(1e-12).log10();
    let clear = |speech: &mut inputs::Speech, r: TimeRange| {
        let takes = |start: i64, end: i64| start < r.end_us && r.start_us < end;
        if words.iter().any(|w| takes(w.start_us, w.end_us)) || gone.iter().any(|g| takes(g.start_us, g.end_us)) {
            return Some(r);
        }
        let (from, to) = ((r.start_us - BESIDE_US).max(0), (r.end_us + BESIDE_US).min(end));
        let (Ok(before), Ok(after)) = (speech.power(from, r.start_us), speech.power(r.end_us, to)) else {
            return Some(r);
        };
        // Where no clip speaks there is no room to hear either, only the silence of the mix.
        let heard = |power: &[f64], from: i64| -> Vec<f64> {
            let times = (0..).map(|i| from + i * inputs::LEVEL_BLOCK_US);
            let speaks = |t: i64| spans.iter().any(|&(start, end)| start <= t && t < end);
            inputs::levels(&power.iter().zip(times).filter(|&(_, t)| speaks(t)).map(|(p, _)| *p).collect::<Vec<_>>())
        };
        let beside = [heard(&before, from), heard(&after, r.end_us)].concat();
        let quiet = (loud_level(&beside) - QUIET_DB).max(percentile(&beside, 10) + ROOM_DB);
        let outside = quiet.max(loud_level(&beside) - VOICE_DB);
        let resumes = |levels: &[f64]| {
            levels.iter().filter(|&&l| l > outside).count() as i64 * inputs::LEVEL_BLOCK_US >= LONGER_THAN_A_CLICK_US
        };
        let mut soon = |from: i64, to: i64| speech.power(from, to).is_ok_and(|power| resumes(&inputs::levels(&power)));
        let clear_edges = || level(&[&before[before.len() - 2..], &after[..2]].concat()) <= outside;
        if beside.is_empty()
            || clear_edges()
                && !soon(r.start_us, (r.start_us + LISTENED_PAST_AN_EDGE_US).min(r.end_us))
                && !soon((r.end_us - LISTENED_PAST_AN_EDGE_US).max(r.start_us), r.end_us)
        {
            return Some(r);
        }
        let Ok(power) = speech.power(from, to) else { return Some(r) };
        let block = |t: i64| (((t - from).max(0) / inputs::LEVEL_BLOCK_US) as usize).min(power.len());
        let time = |i: usize| from + i as i64 * inputs::LEVEL_BLOCK_US;
        let (first, last) = (block(r.start_us), block(r.end_us));
        // No edge leaves its clip, or a sliver of it would stay beside the cut.
        let furthest = edges().filter(|&e| e >= r.start_us).min().map_or(last, block).min(last);
        let nearest = edges().filter(|&e| e <= r.end_us).max().map_or(first, block).max(first);
        let (mut a, mut b, mut outside_voice) = (first, last, None);
        let levels = inputs::levels(&power);
        let soon = (LISTENED_PAST_AN_EDGE_US / inputs::LEVEL_BLOCK_US) as usize;
        let (mut left_voice, mut right_voice) = (false, false);
        let with_room = |r: TimeRange, left: bool, right: bool| {
            let spare = r.end_us - r.start_us - SHORTEST_CUT_US;
            let room = ROOM_BESIDE_UNWRITTEN_WORDS_US.min(spare / (i64::from(left) + i64::from(right)).max(1));
            let latest_start = time(furthest).max(r.start_us);
            let earliest_end = time(nearest).min(r.end_us);
            TimeRange {
                start_us: if left { (r.start_us + room).min(latest_start) } else { r.start_us },
                end_us: if right { (r.end_us - room).max(earliest_end) } else { r.end_us },
            }
        };
        loop {
            let range = TimeRange {
                start_us: if a == first { r.start_us } else { time(a) },
                end_us: if b == last { r.end_us } else { time(b) },
            };
            if range.end_us - range.start_us < SHORTEST_CUT_US {
                return outside_voice;
            }
            let (ends, starts) = (level(&power[a - 2..a]), level(&power[b..b + 2]));
            let (left_moves, right_moves) = (a < furthest, b > nearest);
            // A take that breaks off in its voice where its clip ends did so before, so only the other side counts.
            let met = match (ends >= starts, left_moves, right_moves) {
                (true, true, _) | (false, _, true) => level(&[&power[a - 2..a], &power[b..b + 2]].concat()),
                (true, false, _) => starts,
                (false, _, false) => ends,
            };
            let ends_early = left_moves && resumes(&levels[a..(a + soon).min(b)]);
            let starts_late = right_moves && resumes(&levels[b.saturating_sub(soon).max(a)..b]);
            let lasts = !ends_early && !starts_late;
            (left_voice, right_voice) = (left_voice || ends_early, right_voice || starts_late);
            let untouched = (a, b) == (first, last);
            if lasts && (met <= quiet || untouched && met <= outside) {
                return Some(with_room(range, left_voice, right_voice));
            }
            if lasts && met <= outside {
                outside_voice.get_or_insert(with_room(range, left_voice, right_voice));
            }
            let left_first = if ends_early != starts_late { ends_early } else { ends >= starts };
            if left_moves && (left_first || !right_moves) {
                a += 1;
            } else if right_moves {
                b -= 1;
            } else {
                return Some(outside_voice.unwrap_or(range));
            }
        }
    };
    let clear_all = |ranges: &[TimeRange]| -> Vec<Option<TimeRange>> {
        let mut speech = inputs::Speech::of(&speaking, cache);
        ranges.iter().map(|r| clear(&mut speech, *r)).collect()
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let share = ranges.len().div_ceil(threads).max(LEAST_PER_THREAD);
    std::thread::scope(|scope| {
        let parts: Vec<_> = ranges.chunks(share).map(|part| scope.spawn(|| clear_all(part))).collect();
        parts.into_iter().flat_map(|part| part.join().expect("listening to a pause panicked")).collect()
    })
}

/// What is wrong with the sound of a cut.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// It takes part of a word; what fixes it.
    Split(String),
    /// A voice runs through it that no word accounts for, such as an "uh" recognition did not write.
    Voice,
    /// Its voice is two words said without a pause, cut between them.
    RunTogether,
}

/// Two words this close were said without a pause.
const NO_PAUSE_US: i64 = 50_000;

/// Whether the clips that meet at `t` stop and start between two words said without a pause; only the sides in
/// `loud`, before and after the cut, count.
fn between_joined_words(project: &Project, sources: &HashMap<String, Vec<Word>>, t: i64, loud: [bool; 2]) -> bool {
    let joined = |asset: &str, at: i64| {
        sources.get(asset).is_some_and(|said| {
            said.windows(2).any(|pair| {
                pair[1].start_us - pair[0].end_us <= NO_PAUSE_US
                    && (at - pair[0].end_us).abs().min((at - pair[1].start_us).abs()) <= NO_PAUSE_US
            })
        })
    };
    let mut clips =
        project.tracks.iter().flat_map(|track| track.clips.iter().filter(|clip| is_heard(project, track, clip)));
    clips.all(|clip| {
        let ends = loud[0] && clip.end_us() == t;
        let starts = loud[1] && clip.start_us == t;
        !(ends || starts)
            || (!nuzky_engine::retime::is_retimed(clip)
                && (!ends || plays(clip, true).is_some_and(|(asset, at)| joined(&asset, at)))
                && (!starts || plays(clip, false).is_some_and(|(asset, at)| joined(&asset, at))))
    })
}

/// The cuts of `project` that take part of a word or have a voice running through them. `estimated` word times do not
/// say where one word stops and the next begins.
pub fn sound(
    project: &Project,
    sources: &HashMap<String, Vec<Word>>,
    words: &[TimelineWord],
    cache: &Path,
    estimated: bool,
) -> Vec<(i64, Heard)> {
    let listed = |v: &Value| {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_str())
            .map(|w| format!("\"{w}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let ready = sound_ready(project, cache);
    waveform::split_words(project, sources, words)
        .into_iter()
        .filter_map(|cut| {
            let t = cut["t_us"].as_i64()?;
            let (split, kept) = (listed(&cut["split_words"]), listed(&cut["kept_words"]));
            if !split.is_empty() {
                let fix = if kept.is_empty() { "trim it away".to_owned() } else { format!("keep {kept} whole") };
                return Some((t, Heard::Split(format!("takes part of {split}; {fix}"))));
            }
            let (from, to) = ((t - 300_000).max(0), (t + 300_000).min(project.duration_us()));
            // Nothing is joined where the video starts or ends.
            if t <= 0 || t >= project.duration_us() {
                return None;
            }
            let levels = ready.then(|| inputs::speech_levels(project, cache, from, to).ok()).flatten()?;
            let here = (((t - from) / inputs::LEVEL_BLOCK_US) as usize).min(levels.len().checked_sub(1)?);
            if !in_voice(levels[here], &levels) {
                return None;
            }
            let loud = [here.saturating_sub(2), here + 2].map(|i| levels.get(i).is_some_and(|l| in_voice(*l, &levels)));
            let joined = !estimated && loud.contains(&true) && between_joined_words(project, sources, t, loud);
            Some((t, if joined { Heard::RunTogether } else { Heard::Voice }))
        })
        .collect()
}

/// The heard clips on both sides of each of `cuts`, in the fields a trimClip of them takes.
pub fn beside(project: &Project, cuts: &[i64]) -> Vec<Value> {
    let clips: Vec<&Clip> = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().filter(|clip| is_heard(project, track, clip)))
        .filter(|clip| cuts.iter().any(|t| clip.end_us() == *t || clip.start_us == *t))
        .collect();
    let fields = |clip: &&Clip| {
        json!({"clipId": clip.id, "startUs": clip.start_us, "durationUs": clip.duration_us,
            "sourceInUs": plays(clip, false).map(|(_, from)| from)})
    };
    clips.iter().map(fields).collect()
}

/// The trims after which none of the cuts at `times` takes part of a word: a word among `words` plays whole and any
/// other goes, so the words and their captions stay as they are. In the order to apply them; a cut no trim mends has none.
pub fn mend(
    project: &Project,
    sources: &HashMap<String, Vec<Word>>,
    words: &[TimelineWord],
    times: &[i64],
) -> Vec<EditCmd> {
    let split = |project: &Project, words: &[TimelineWord]| -> Vec<i64> {
        let cuts = waveform::split_words(project, sources, words);
        let split = cuts.iter().filter(|cut| cut["split_words"].as_array().is_some_and(|words| !words.is_empty()));
        split.filter_map(|cut| cut["t_us"].as_i64()).collect()
    };
    let same = |after: &[TimelineWord]| {
        let said = |words: &[TimelineWord]| -> Vec<_> {
            words.iter().map(|w| (w.asset_id.clone(), w.source_start_us)).collect()
        };
        said(after) == said(words)
    };
    let (mut mended, mut edits) = (project.clone(), Vec::new());
    let mut left = split(project, words);
    // From the last, so a trim moves none of the cuts still to mend.
    for t in left.clone().into_iter().rev().filter(|t| times.contains(t)) {
        let trims = whole_words(&mended, sources, words, t);
        let mut tried = mended.clone();
        if trims.is_empty() || trims.iter().any(|trim| tried.apply(trim.clone()).is_err()) {
            continue;
        }
        let after = map_words(&tried, sources);
        let still = split(&tried, &after);
        if same(&after) && still.len() < left.len() {
            (mended, left) = (tried, still);
            edits.extend(trims);
        }
    }
    edits
}

/// The trims that move the edges at `t` out of the words they lie in, with the silence a cut keeps beside a word.
fn whole_words(
    project: &Project,
    sources: &HashMap<String, Vec<Word>>,
    words: &[TimelineWord],
    t: i64,
) -> Vec<EditCmd> {
    let mut trims = Vec::new();
    for clip in project.tracks.iter().flat_map(|track| track.clips.iter().filter(|c| is_heard(project, track, c))) {
        let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { continue };
        let Some(said) = sources.get(asset_id).filter(|_| !nuzky_engine::retime::is_retimed(clip)) else { continue };
        let speed = f64::from(*speed);
        let out = source_in_us + (clip.duration_us as f64 * speed).round() as i64;
        let crossed = |at: i64| said.iter().position(|w| w.start_us < at && at < w.end_us);
        let kept = |i: usize| {
            words
                .iter()
                .any(|w| w.clip_id == clip.id && w.asset_id == *asset_id && w.source_start_us == said[i].start_us)
        };
        let trim = |start_us: i64, duration_us: i64, source_in_us: Option<i64>| EditCmd::TrimClip {
            clip_id: clip.id.clone(),
            start_us,
            duration_us,
            source_in_us,
        };
        if clip.start_us == t
            && let Some(i) = crossed(*source_in_us)
        {
            let first = if kept(i) { i } else { i + 1 };
            let before = first.checked_sub(1).map_or(0, |b| said[b].end_us);
            let Some(word) = said.get(first).filter(|word| word.start_us < out) else { continue };
            let from = (word.start_us - crate::transcript::BEFORE_WORD_US).max(before).min(word.start_us);
            let later = ((from - source_in_us) as f64 / speed).round() as i64;
            trims.insert(0, trim(t + later, clip.duration_us - later, Some(from)));
        }
        if clip.end_us() == t
            && let Some(i) = crossed(out)
        {
            let Some(last) = (if kept(i) { Some(i) } else { i.checked_sub(1) }) else { continue };
            let after = said.get(last + 1).map_or(i64::MAX, |next| next.start_us);
            let to = (said[last].end_us + crate::transcript::AFTER_WORD_US).min(after).max(said[last].end_us);
            let longer = ((to - out) as f64 / speed).round() as i64;
            trims.push(trim(clip.start_us, clip.duration_us + longer, None));
        }
    }
    trims
}

/// The picture of at most this many cuts is looked at, about 20 s of work, so a client never gives up on an hour's cut;
/// a phone draws them one after another.
pub const MOST_PICTURES: usize = if cfg!(any(target_os = "ios", target_os = "android")) { 80 } else { 240 };

/// How the first `MOST_PICTURES` cuts of the main track look, which needs the face models.
pub fn picture(project: &Project, cancel: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<Vec<Join>> {
    let mut times = picture_cuts(project);
    times.truncate(MOST_PICTURES);
    let models = nuzky_analysis::models_dir();
    if times.is_empty() {
        return Ok(Vec::new());
    }
    anyhow::ensure!(
        nuzky_vision::models::require(nuzky_vision::models::EYES, &models).is_ok(),
        "the face models are not on this device, so nobody looked at the picture of the cuts"
    );
    nuzky_vision::joins::joins(project, &times, &models, cancel, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::speech::map_words;

    fn join(t_us: i64, moves: f32, changed: f32) -> Join {
        Join { t_us, at: Some([0.1, -0.1]), moves: Some(moves), grows: Some(1.0), turn: Some(0.0), changed }
    }

    /// The fixture's take cut at every second into clips that skip a little of it.
    fn cut() -> (Project, Vec<TimelineWord>) {
        let (mut project, sources) = crate::transcript::tests::fixture();
        let ranges =
            (1..8).map(|k| json!({"startUs": k * 1_000_000, "endUs": k * 1_000_000 + 50_000})).collect::<Vec<_>>();
        let edit = json!({"type": "rippleDeleteRanges", "ranges": ranges});
        project.apply(serde_json::from_value(edit).unwrap()).unwrap();
        let words = map_words(&project, &sources);
        (project, words)
    }

    #[test]
    fn a_jump_changes_the_framing_and_a_smooth_cut_or_another_shot_does_not() {
        assert_eq!(look(&join(0, 0.005, 0.05)), Look::Smooth);
        assert_eq!(look(&join(0, 0.05, 0.1)), Look::Jump);
        assert_eq!(look(&join(0, 0.002, 0.3)), Look::Jump);
        assert_eq!(look(&join(0, 0.05, 0.8)), Look::Shot);
        let (project, words) = cut();
        let times = picture_cuts(&project);
        assert!(times.len() >= 5, "{times:?}");
        let joins: Vec<Join> = times
            .iter()
            .zip([0.05, 0.005, 0.05, 0.05, 0.05])
            .zip([0.1, 0.05, 0.1, 0.1, 0.9])
            .map(|((t, moves), changed)| join(*t, moves, changed))
            .collect();
        // Closer from the first jump over the smooth cut to the second jump, wide, then closer up to the other shot.
        let closer: Vec<(i64, i64)> = punched(&project, &joins, &times).iter().map(|s| (s.0, s.1)).collect();
        assert_eq!(closer, [(times[0], times[2]), (times[3], times[4])]);
        let edits = hide_jumps(&project, &joins, &times, PUNCH);
        let mut hidden = project.clone();
        for edit in edits {
            hidden.apply(edit).unwrap();
        }
        let scales: Vec<f32> = hidden.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { transform, .. } => transform.scale,
                _ => 0.0,
            })
            .collect();
        assert_eq!(scales[..6], [1.0, 1.15, 1.15, 1.0, 1.15, 1.0]);
        let answer = forecast(&project, vec![(1_000_000, Heard::Voice)], &joins, &times, &words, Some(PUNCH));
        assert_eq!(answer["hide_jumps"].as_array().unwrap().len(), 2, "{answer}");
        assert_eq!(answer["problems"].as_array().unwrap().len(), 2, "{answer}");
    }

    #[test]
    fn cuts_that_were_there_before_keep_their_framing() {
        let (project, _) = cut();
        let times = picture_cuts(&project);
        assert_eq!(new_cuts(&project, &project), Vec::<i64>::new());
        assert_eq!(new_cuts(&crate::transcript::tests::fixture().0, &project), times);
        let joins: Vec<Join> = times.iter().map(|t| join(*t, 0.05, 0.1)).collect();
        assert!(hide_jumps(&project, &joins, &[], PUNCH).is_empty());
        // The user zoomed the clip after the first cut, which another cut then shortened.
        let mut zoomed = project.clone();
        let ClipContent::Media { transform, .. } = &mut zoomed.tracks[0].clips[1].content else { panic!() };
        transform.scale = 1.2;
        assert_eq!(planned(&zoomed, &joins[0], &times), Look::Shot);
    }

    /// "And one, And one so … we" with a pause after the first "one" and after "so".
    #[test]
    fn a_cut_moves_to_quiet_words_run_together_are_no_problem_and_a_split_word_comes_with_its_trims() {
        let (mut project, _) = crate::transcript::tests::fixture();
        project.assets[0].id = "run-together".into();
        let ClipContent::Media { asset_id, .. } = &mut project.tracks[0].clips[0].content else { panic!() };
        *asset_id = "run-together".into();
        let said = [("And", 500, 900), ("one", 900, 1_300), ("And", 1_800, 2_200), ("one", 2_200, 2_600)];
        let said = said.into_iter().chain([("so", 2_600, 3_000), ("we", 3_500, 3_900)]);
        let words: Vec<Word> = said
            .map(|(text, from, to)| Word {
                start_us: from * 1_000,
                end_us: to * 1_000,
                text: text.into(),
                probability: 0.9,
            })
            .collect();
        let channels = nuzky_engine::model::CHANNELS;
        let mut samples = vec![0f32; 10 * 48_000 * channels];
        for word in &words {
            let at = |us: i64| (us * 48 / 1_000) as usize * channels;
            samples[at(word.start_us)..at(word.end_us)].fill(0.1);
        }
        let cache = std::env::temp_dir().join(format!("nuzky-run-together-{}", std::process::id()));
        let pcm = nuzky_engine::audio::pcm_path(&cache, &project.assets[0]);
        std::fs::create_dir_all(pcm.parent().unwrap()).unwrap();
        std::fs::write(&pcm, samples.iter().flat_map(|s| s.to_ne_bytes()).collect::<Vec<u8>>()).unwrap();
        let sources = HashMap::from([("run-together".to_owned(), words)]);
        let listed = map_words(&project, &sources);

        assert_eq!(in_quiet(&project, &listed, &[[1, 2]], &cache), [[0, 1]], "the same words are left");
        assert_eq!(in_quiet(&project, &listed, &[[4, 4]], &cache), [[4, 4]], "no other place leaves them");
        assert_eq!(in_quiet(&project, &listed, &[[1, 1], [0, 0]], &cache), [[0, 1]], "ranges that touch are one cut");
        let heard = |from: i64, to: i64, estimated: bool| {
            let mut cut = project.clone();
            let edit = json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": from, "endUs": to}]});
            cut.apply(serde_json::from_value(edit).unwrap()).unwrap();
            sound(&cut, &sources, &map_words(&cut, &sources), &cache, estimated)
        };
        assert_eq!(heard(2_600_000, 3_400_000, false), [(2_600_000, Heard::RunTogether)]);
        assert_eq!(heard(2_600_000, 3_400_000, true), [(2_600_000, Heard::Voice)]);
        assert_eq!(heard(1_300_000, 1_800_000, false), []);

        let mut split = project.clone();
        let id = split.tracks[0].clips[0].id.clone();
        for (start, duration, source) in [(600_000, 9_400_000, Some(600_000)), (0, 3_200_000, None)] {
            let trim =
                EditCmd::TrimClip { clip_id: id.clone(), start_us: start, duration_us: duration, source_in_us: source };
            split.apply(trim).unwrap();
        }
        let left = map_words(&split, &sources);
        let parts = |project: &Project| sound(project, &sources, &map_words(project, &sources), &cache, false).len();
        assert_eq!(parts(&split), 2, "the first word lost its start and the last its end");
        for edit in mend(&split, &sources, &left, &[0, 3_200_000]) {
            split.apply(edit).unwrap();
        }
        assert_eq!(parts(&split), 0);
        assert_eq!(map_words(&split, &sources).len(), left.len());
        std::fs::remove_dir_all(cache).unwrap();
    }
}

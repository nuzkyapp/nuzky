//! Puts together what several agents made on copies of one project. Each copy began as the same `base`, so a change is
//! what differs from it. The picture's cut is shared: nothing a copy did to the timing of the main track comes over.

use anyhow::{Context, Result};
use nuzky_engine::Project;
use nuzky_engine::edit::{MAIN_TRACK, TimeRange};
use nuzky_engine::model::{Clip, ClipContent, Track, TrackKind};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Sound longer than this is music or ambience, which the agent with the whole video lays under all of it.
const MUSIC_US: i64 = 8_000_000;

/// One agent's finished copy, and the part of the timeline that was its to change; None is all of it.
pub struct Part {
    pub name: String,
    pub range: Option<TimeRange>,
    pub project: Project,
}

pub struct Merged {
    pub project: Project,
    /// What did not come over, in words for the agent that checks the whole video.
    pub left_out: Vec<String>,
}

fn overlap(clip: &Clip, start_us: i64, end_us: i64) -> i64 {
    clip.end_us().min(end_us) - clip.start_us.max(start_us)
}

fn free(clips: &[Clip], clip: &Clip) -> bool {
    clips.iter().all(|other| overlap(other, clip.start_us, clip.end_us()) <= 0)
}

/// What the main track plays when, with a clip split in two counted as one.
fn cut(project: &Project) -> Vec<(String, i64, i64, i64, u32, bool)> {
    let mut out: Vec<(String, i64, i64, i64, u32, bool)> = Vec::new();
    for clip in project.tracks.iter().filter(|t| t.id == MAIN_TRACK).flat_map(|t| &t.clips) {
        let ClipContent::Media { asset_id, source_in_us, speed, reverse, ramp, .. } = &clip.content else {
            out.push((clip.id.clone(), clip.start_us, clip.end_us(), 0, 0, false));
            continue;
        };
        if let Some(last) = out.last_mut()
            && last.0 == *asset_id
            && last.2 == clip.start_us
            && last.4 == speed.to_bits()
            && !reverse
            && !last.5
            && ramp.is_empty()
            && (last.3 + ((last.2 - last.1) as f64 * f64::from(*speed)) as i64 - source_in_us).abs() < 2_000
        {
            last.2 = clip.end_us();
            continue;
        }
        let shaped = *reverse || !ramp.is_empty();
        out.push((asset_id.clone(), clip.start_us, clip.end_us(), *source_in_us, speed.to_bits(), shaped));
    }
    out
}

fn same_cut(a: &Project, b: &Project) -> bool {
    let (a, b) = (cut(a), cut(b));
    a.len() == b.len()
        && a.iter().zip(&b).all(|(a, b)| {
            a.0 == b.0
                && a.4 == b.4
                && a.5 == b.5
                && [(a.1, b.1), (a.2, b.2), (a.3, b.3)].iter().all(|(a, b)| (a - b).abs() < 2_000)
        })
}

/// The project's fields apart from its media, tracks and name.
fn rest(project: &Project) -> Result<serde_json::Map<String, Value>> {
    let Value::Object(mut fields) = serde_json::to_value(project)? else { anyhow::bail!("A project is an object") };
    for key in ["assets", "tracks", "name", "version"] {
        fields.remove(key);
    }
    Ok(fields)
}

/// `project` with media the merged one already has, such as the same sound added twice, under the id it has there.
fn with_known_media(project: &Project, merged: &Project) -> Result<Project> {
    let mut json = serde_json::to_string(project)?;
    for asset in &project.assets {
        if merged.asset(&asset.id).is_none()
            && let Some(known) = merged.assets.iter().find(|a| a.path == asset.path && a.part == asset.part)
        {
            json = json.replace(&format!("\"{}\"", asset.id), &format!("\"{}\"", known.id));
        }
    }
    Ok(serde_json::from_str(&json)?)
}

/// What both made of `base`: a field only one of them changed is that one's, and one both changed is `mine`.
fn both(base: &Value, mine: &Value, theirs: &Value) -> Value {
    if theirs == base || mine == theirs {
        return mine.clone();
    }
    if mine == base {
        return theirs.clone();
    }
    let (Value::Object(b), Value::Object(m), Value::Object(t)) = (base, mine, theirs) else { return mine.clone() };
    let keys: HashSet<&String> = b.keys().chain(m.keys()).chain(t.keys()).collect();
    // A field left out reads as null, which every optional field takes as none.
    let part = |of: &serde_json::Map<String, Value>, key: &String| of.get(key).cloned().unwrap_or(Value::Null);
    let merged = keys.into_iter().map(|key| (key.clone(), both(&part(b, key), &part(m, key), &part(t, key))));
    Value::Object(merged.filter(|(_, value)| !value.is_null()).collect())
}

struct Merge<'a> {
    base: &'a Project,
    project: Project,
    /// Clips of the base an agent already changed.
    changed: HashSet<String>,
    /// Tracks agents added, each with the base track it lies over.
    added: Vec<(String, Option<String>)>,
    sound_has_an_owner: bool,
    left_out: Vec<String>,
}

impl Merge<'_> {
    fn leave_out(&mut self, part: &Part, what: &str, clip: &Clip) {
        self.left_out.push(format!(
            "{}: {what} at {:.1}–{:.1} s",
            part.name,
            clip.start_us as f64 / 1e6,
            clip.end_us() as f64 / 1e6
        ));
    }

    /// Whether a clip the agent added is its to add.
    fn allowed(&mut self, part: &Part, kind: TrackKind, clip: &Clip) -> bool {
        let Some(range) = part.range else { return true };
        if kind == TrackKind::Audio && self.sound_has_an_owner && clip.duration_us > MUSIC_US {
            self.leave_out(part, "music, which another agent makes", clip);
            return false;
        }
        let middle = clip.start_us + clip.duration_us / 2;
        let inside = (range.start_us..range.end_us).contains(&middle);
        if !inside {
            self.leave_out(part, "something outside its part", clip);
        }
        inside
    }

    /// Two agents changed `clip` in place, such as one its look and one its position: both changes stay. False when it
    /// is no longer one clip, or would lie over another.
    fn merge_clip(&mut self, on: &Track, clip: &Clip, theirs: &Clip) -> bool {
        let Some(track) = self.project.tracks.iter_mut().find(|t| t.id == on.id) else { return false };
        let Some(at) = track.clips.iter().position(|c| c.id == clip.id) else { return false };
        let json = |clip: &Clip| serde_json::to_value(clip).unwrap_or_default();
        let merged = both(&json(clip), &json(&track.clips[at]), &json(theirs));
        let Ok(merged) = serde_json::from_value::<Clip>(merged) else { return false };
        let mine = track.clips.remove(at);
        let fits = free(&track.clips, &merged);
        track.clips.insert(at, if fits { merged } else { mine });
        fits
    }

    /// What the agent did to a track the base has: clips changed, split, removed or added.
    fn known_track(&mut self, part: &Part, before: &Track, after: Option<&Track>) {
        let own = |clip: &Clip| part.range.is_none_or(|r| overlap(clip, r.start_us, r.end_us) * 2 >= clip.duration_us);
        let nothing = Vec::new();
        let clips = after.map_or(&nothing, |t| &t.clips);
        let base_ids: HashSet<&str> = before.clips.iter().map(|c| c.id.as_str()).collect();
        // A new clip is a piece of the base clip it covers most, or an addition where the base had none.
        let mut pieces: HashMap<&str, Vec<Clip>> = HashMap::new();
        let mut additions = Vec::new();
        for clip in clips {
            if base_ids.contains(clip.id.as_str()) {
                pieces.entry(clip.id.as_str()).or_default().push(clip.clone());
                continue;
            }
            let covered = before
                .clips
                .iter()
                .map(|b| (overlap(b, clip.start_us, clip.end_us()), b))
                .filter(|(shared, _)| *shared > 0)
                .max_by_key(|(shared, _)| *shared);
            match covered {
                Some((_, b)) => pieces.entry(b.id.as_str()).or_default().push(clip.clone()),
                None => additions.push(clip.clone()),
            }
        }
        for clip in &before.clips {
            let now = pieces.remove(clip.id.as_str()).unwrap_or_default();
            if now.len() == 1 && now[0] == *clip {
                continue;
            }
            if !own(clip) {
                self.leave_out(part, "a change outside its part", clip);
                continue;
            }
            if !self.changed.insert(clip.id.clone()) {
                if let [theirs] = now.as_slice()
                    && self.merge_clip(before, clip, theirs)
                {
                    continue;
                }
                self.leave_out(part, "a change to a clip another agent changed too", clip);
                continue;
            }
            let Some(track) = self.project.tracks.iter_mut().find(|t| t.id == before.id) else { continue };
            track.clips.retain(|c| c.id != clip.id);
            let (fits, not): (Vec<_>, Vec<_>) = now.into_iter().partition(|c| free(&track.clips, c));
            track.clips.extend(fits);
            track.clips.sort_by_key(|c| c.start_us);
            for clip in not {
                self.leave_out(part, "a clip that lies over another agent's", &clip);
            }
        }
        for clip in additions {
            if !self.allowed(part, before.kind, &clip) {
                continue;
            }
            let Some(track) = self.project.tracks.iter_mut().find(|t| t.id == before.id) else { continue };
            if free(&track.clips, &clip) {
                track.clips.push(clip);
                track.clips.sort_by_key(|c| c.start_us);
            } else {
                self.new_track(
                    Track { id: nuzky_engine::edit::new_id(), clips: vec![clip], ..before.clone() },
                    Some(before.id.clone()),
                );
            }
        }
        if let Some(after) = after
            && let Some(track) = self.project.tracks.iter_mut().find(|t| t.id == before.id)
        {
            let settings = |t: &Track| Track { id: String::new(), clips: Vec::new(), ..t.clone() };
            if settings(after) != settings(before) && settings(track) == settings(before) {
                *track = Track { id: track.id.clone(), clips: std::mem::take(&mut track.clips), ..after.clone() };
            }
        }
    }

    /// A track an agent added, over `under`: its clips join another agent's track of the same kind there while they
    /// lie apart, so the timeline does not grow a row per agent.
    fn new_track(&mut self, track: Track, under: Option<String>) {
        let same = |t: &Track| Track { id: String::new(), clips: Vec::new(), ..t.clone() };
        for (id, over) in &self.added {
            if *over == under
                && let Some(kin) = self.project.tracks.iter_mut().find(|t| t.id == *id)
                && same(kin) == same(&track)
                && track.clips.iter().all(|c| free(&kin.clips, c))
            {
                kin.clips.extend(track.clips);
                kin.clips.sort_by_key(|c| c.start_us);
                return;
            }
        }
        let place = |id: &str| self.project.tracks.iter().position(|t| t.id == id);
        let last = self.added.iter().filter(|(_, over)| *over == under).filter_map(|(id, _)| place(id)).max();
        let at = last.or_else(|| under.as_deref().and_then(place)).map_or(0, |at| at + 1);
        self.added.push((track.id.clone(), under));
        self.project.tracks.insert(at, track);
    }

    fn take(&mut self, part: &Part) -> Result<()> {
        let theirs = with_known_media(&part.project, &self.project)?;
        let keeps_cut = same_cut(self.base, &theirs);
        if !keeps_cut {
            self.left_out.push(format!("{}: its changes to the cut of the video", part.name));
        }
        for before in &self.base.tracks {
            if before.id != MAIN_TRACK || keeps_cut {
                self.known_track(part, before, theirs.tracks.iter().find(|t| t.id == before.id));
            }
        }
        let mut under = None;
        for track in &theirs.tracks {
            if self.base.tracks.iter().any(|t| t.id == track.id) {
                under = Some(track.id.clone());
                continue;
            }
            let mut track = track.clone();
            track.clips.retain(|clip| self.allowed(part, track.kind, clip));
            if !track.clips.is_empty() {
                self.new_track(track, under.clone());
            }
        }
        let used = |id: &str, tracks: &[Track]| {
            serde_json::to_string(tracks).is_ok_and(|json| json.contains(&format!("\"{id}\"")))
        };
        for asset in &theirs.assets {
            if self.project.asset(&asset.id).is_none()
                && self.base.asset(&asset.id).is_none()
                && used(&asset.id, &self.project.tracks)
            {
                self.project.assets.push(asset.clone());
            }
        }
        self.fields(&theirs)
    }

    /// Everything else a project holds: the first agent that changed a field wins. The frame's shape stays.
    fn fields(&mut self, theirs: &Project) -> Result<()> {
        let (before, after, mut now) = (rest(self.base)?, rest(theirs)?, rest(&self.project)?);
        let shape = |p: &Project| (p.canvas.width, p.canvas.height, p.canvas.fps);
        let keys: HashSet<&String> = before.keys().chain(after.keys()).collect();
        let mut changed = false;
        for key in keys {
            if before.get(key) == after.get(key)
                || now.get(key) != before.get(key)
                || (key == "canvas" && shape(theirs) != shape(self.base))
            {
                continue;
            }
            changed = true;
            match after.get(key) {
                Some(value) => now.insert(key.clone(), value.clone()),
                None => now.remove(key),
            };
        }
        if changed {
            let mut whole = serde_json::to_value(&self.project)?;
            let object = whole.as_object_mut().context("A project is an object")?;
            object.retain(|key, _| ["assets", "tracks", "name", "version"].contains(&key.as_str()));
            object.extend(now);
            self.project = serde_json::from_value(whole)?;
        }
        Ok(())
    }
}

/// `base` with what each part changed. A part that would leave the project invalid is left out whole.
pub fn merge(base: &Project, parts: &[Part]) -> Result<Merged> {
    let mut merge = Merge {
        base,
        project: base.clone(),
        changed: HashSet::new(),
        added: Vec::new(),
        sound_has_an_owner: parts.iter().any(|part| part.range.is_none()),
        left_out: Vec::new(),
    };
    for part in parts {
        let kept = (merge.project.clone(), merge.changed.clone(), merge.added.clone());
        if let Err(error) = merge.take(part).and_then(|()| nuzky_session::validate(&merge.project)) {
            log::warn!("Leaving out the work of {}: {error:#}", part.name);
            (merge.project, merge.changed, merge.added) = kept;
            merge.left_out.push(format!("{}: all of its work, as it did not fit with the others'", part.name));
        }
    }
    Ok(Merged { project: merge.project, left_out: merge.left_out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const S: i64 = 1_000_000;

    fn title(id: &str, start_s: i64, secs: i64) -> Value {
        json!({"id": id, "startUs": start_s * S, "durationUs": secs * S, "content": {"type": "text", "text": id, "style": nuzky_engine::edit::caption_presets()[0].style}})
    }

    fn footage(id: &str, start_s: i64, secs: i64, source_s: i64) -> Value {
        json!({"id": id, "startUs": start_s * S, "durationUs": secs * S,
            "content": {"type": "media", "assetId": "talk", "sourceInUs": source_s * S}})
    }

    fn song(id: &str, asset: &str, start_s: i64, secs: i64) -> Value {
        json!({"id": id, "startUs": start_s * S, "durationUs": secs * S,
            "content": {"type": "media", "assetId": asset, "sourceInUs": 0}})
    }

    fn asset(id: &str, kind: &str, path: &str) -> Value {
        let path = format!("{}{path}", if cfg!(windows) { "C:" } else { "" });
        json!({"id": id, "name": id, "path": path, "kind": kind, "durationUs": 100 * S, "width": if kind == "audio" { 0 } else { 1080 },
            "height": if kind == "audio" { 0 } else { 1920 }, "fps": if kind == "audio" { 0.0 } else { 30.0 }, "hasAudio": true})
    }

    fn track(id: &str, kind: &str, clips: Vec<Value>) -> Value {
        json!({"id": id, "kind": kind, "clips": clips})
    }

    fn project(assets: Vec<Value>, tracks: Vec<Value>) -> Project {
        let mut whole = serde_json::to_value(Project::new("t")).unwrap();
        whole["assets"] = json!([vec![asset("talk", "video", "/talk.mp4")], assets].concat());
        whole["tracks"] = json!(tracks);
        let project = serde_json::from_value(whole).unwrap();
        nuzky_session::validate(&project).unwrap();
        project
    }

    fn main_track() -> Value {
        track("main", "video", vec![footage("a", 0, 20, 0), footage("b", 20, 20, 30)])
    }

    fn captions() -> Value {
        let mut captions = track("captions", "text", vec![title("c1", 0, 5), title("c2", 25, 5)]);
        captions["name"] = json!("Captions");
        captions
    }

    fn part(name: &str, range: Option<(i64, i64)>, project: Project) -> Part {
        let range = range.map(|(a, b)| TimeRange { start_us: a * S, end_us: b * S });
        Part { name: name.into(), range, project }
    }

    fn ids(project: &Project, track: &str) -> Vec<String> {
        project.tracks.iter().find(|t| t.id == track).unwrap().clips.iter().map(|c| c.id.clone()).collect()
    }

    #[test]
    fn two_halves_and_the_sound_come_together_on_as_few_tracks_as_one_author_would_use() {
        let base = project(vec![], vec![main_track(), captions()]);
        // The first splits its clip for a zoom, the second restyles a caption of its half.
        let mut zoomed =
            track("main", "video", vec![footage("a", 0, 8, 0), footage("a2", 8, 12, 8), footage("b", 20, 20, 30)]);
        zoomed["clips"][1]["content"]["transform"] =
            json!({"x": 0.0, "y": 0.0, "scale": 1.3, "rotation": 0.0, "opacity": 1.0});
        let first = project(
            vec![asset("w1", "audio", "/whoosh.wav")],
            vec![
                zoomed,
                captions(),
                track("g1", "text", vec![title("t1", 3, 4)]),
                track("fx1", "audio", vec![song("s1", "w1", 3, 1)]),
            ],
        );
        let mut moved = captions();
        moved["clips"][1]["content"]["text"] = json!("moved");
        let second = project(
            vec![asset("w2", "audio", "/whoosh.wav")],
            vec![
                main_track(),
                moved,
                track("g2", "text", vec![title("t2", 30, 4)]),
                track("fx2", "audio", vec![song("s2", "w2", 30, 1)]),
            ],
        );
        let sound = project(
            vec![asset("m", "audio", "/music.mp3")],
            vec![main_track(), captions(), track("music", "audio", vec![song("song", "m", 0, 40)])],
        );
        let merged = merge(
            &base,
            &[part("One", Some((0, 20)), first), part("Two", Some((20, 40)), second), part("Sound", None, sound)],
        )
        .unwrap();
        assert!(merged.left_out.is_empty(), "{:?}", merged.left_out);
        let made = merged.project;
        assert_eq!(ids(&made, "main"), ["a", "a2", "b"]);
        assert_eq!(ids(&made, "g1"), ["t1", "t2"], "titles share a track");
        assert_eq!(ids(&made, "fx1"), ["s1", "s2"], "so do sound effects");
        assert_eq!(ids(&made, "music"), ["song"]);
        assert_eq!(made.tracks.len(), 5);
        assert_eq!(made.assets.len(), 3, "the same whoosh is one asset");
        let text = serde_json::to_value(&made.tracks.iter().find(|t| t.id == "captions").unwrap().clips[1]).unwrap();
        assert_eq!(text["content"]["text"], "moved");
    }

    #[test]
    fn nobody_cuts_the_video_leaves_its_part_or_writes_over_another() {
        let base = project(vec![], vec![main_track(), captions()]);
        let cut = project(
            vec![asset("m", "audio", "/music.mp3")],
            vec![
                track("main", "video", vec![footage("a", 0, 15, 0), footage("b", 15, 20, 30)]),
                captions(),
                track("g", "text", vec![title("mine", 2, 2), title("theirs", 30, 2)]),
                track("m", "audio", vec![song("song", "m", 0, 30)]),
            ],
        );
        let mut restyled = captions();
        restyled["clips"][0]["content"]["text"] = json!("not mine");
        let other = project(vec![], vec![main_track(), restyled]);
        let sound = project(vec![], vec![main_track(), captions()]);
        let merged = merge(
            &base,
            &[part("One", Some((0, 20)), cut), part("Two", Some((20, 40)), other), part("Sound", None, sound)],
        )
        .unwrap();
        assert_eq!(cut_of(&merged.project), cut_of(&base));
        assert_eq!(ids(&merged.project, "g"), ["mine"]);
        assert_eq!(merged.project.tracks[1], base.tracks[1]);
        assert!(merged.project.tracks.iter().all(|t| t.id != "m"));
        assert_eq!(merged.left_out.len(), 4, "{:?}", merged.left_out);
    }

    #[test]
    fn a_caption_one_agent_moves_and_another_restyles_keeps_both() {
        let base = project(vec![], vec![main_track(), captions()]);
        let (mut moved, mut styled) = (captions(), captions());
        moved["clips"][0]["content"]["transform"] =
            json!({"x": 0.0, "y": -0.2, "scale": 1.0, "rotation": 0.0, "opacity": 1.0});
        for clip in styled["clips"].as_array_mut().unwrap() {
            clip["content"]["style"]["color"] = json!("#ffd60a");
        }
        let parts = [
            part("One", Some((0, 20)), project(vec![], vec![main_track(), moved])),
            part("Captions", None, project(vec![], vec![main_track(), styled])),
        ];
        let merged = merge(&base, &parts).unwrap();
        assert!(merged.left_out.is_empty(), "{:?}", merged.left_out);
        let clips = serde_json::to_value(&merged.project.tracks[1].clips).unwrap();
        assert_eq!(clips[0]["content"]["transform"]["y"], json!(-0.2f32));
        assert!(clips.as_array().unwrap().iter().all(|clip| clip["content"]["style"]["color"] == "#ffd60a"), "{clips}");
    }

    fn cut_of(project: &Project) -> Vec<(String, i64, i64, i64, u32, bool)> {
        cut(project)
    }
}

//! What an agent's run changed, in a few plain lines, from the project before and after it.
//! The panel shows them under the run, so the user sees exactly what happened without
//! trusting the agent's own account.

use nuzky_engine::Project;
use nuzky_engine::edit::MAIN_TRACK;
use nuzky_engine::model::{
    Background, Clip, ClipContent, Crop, Cutout, Keyframe, Mask, ReelStatus, ShapeKind, Thumbnail, ThumbnailFormat,
    Track, TrackKind, language_name,
};
use nuzky_engine::recap::{count, duration_text};
use nuzky_engine::retime::Retime;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunChange {
    pub text: String,
    /// Clips of the project after the run that the line is about, to select them.
    pub clip_ids: Vec<String>,
    /// Where on the timeline to look.
    pub at_us: Option<i64>,
    /// The timeline the line is about, once the project has more than one, to open it first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline_id: Option<String>,
}

fn line(text: String, clips: &[&Clip]) -> RunChange {
    RunChange {
        text,
        clip_ids: clips.iter().map(|c| c.id.clone()).collect(),
        at_us: clips.iter().map(|c| c.start_us).min(),
        timeline_id: None,
    }
}

fn secs(us: i64) -> String {
    format!("{:.1} s", us as f64 / 1e6)
}

fn quote(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = flat.chars().take(40).collect();
    if short.len() < flat.len() { format!("“{short}…”") } else { format!("“{short}”") }
}

/// Lines for captions added, removed, made again or restyled: the speech's, or with `language` their translation.
fn caption_lines(out: &mut Vec<RunChange>, before: &[Clip], after: &[Clip], language: Option<&str>) {
    let (one, many) = match language {
        Some(name) => (format!("{name} caption"), format!("{name} captions")),
        None => ("caption".to_owned(), "captions".to_owned()),
    };
    let new: Vec<&Clip> = after.iter().filter(|c| !before.iter().any(|b| b.id == c.id)).collect();
    if before.is_empty() && !after.is_empty() {
        out.push(line(format!("Added {}", count(after.len(), &one, &many)), &after.iter().collect::<Vec<_>>()));
    } else if !before.is_empty() && after.is_empty() {
        out.push(RunChange {
            text: format!("Removed the {many}"),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    } else if !new.is_empty() && new.len() == after.len() {
        let again = match language {
            Some(name) => format!("Translated the captions into {name} again"),
            None => "Made the captions again".to_owned(),
        };
        out.push(line(format!("{again}: {} instead of {}", after.len(), before.len()), &new));
    } else {
        let style = |c: &Clip| match &c.content {
            ClipContent::Text { style, .. } => Some(style.clone()),
            ClipContent::Media { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => None,
        };
        let restyled: Vec<&Clip> =
            after.iter().filter(|c| before.iter().any(|b| b.id == c.id && style(b) != style(c))).collect();
        if !restyled.is_empty() {
            out.push(line(format!("Restyled {}", count(restyled.len(), &one, &many)), &restyled));
        }
    }
}

/// Source time a media clip plays: [in, in + duration × speed).
fn source(clip: &Clip) -> Option<(&str, i64, i64)> {
    match &clip.content {
        ClipContent::Media { asset_id, source_in_us, speed, .. } => {
            Some((asset_id, *source_in_us, source_in_us + (clip.duration_us as f64 * *speed as f64).round() as i64))
        }
        ClipContent::Text { .. }
        | ClipContent::Adjustment { .. }
        | ClipContent::Shape { .. }
        | ClipContent::Graphic { .. } => None,
    }
}

/// Merged source ranges each asset plays on the main track.
fn coverage(project: &Project) -> HashMap<String, Vec<(i64, i64)>> {
    let mut map: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
    for clip in project.tracks.iter().filter(|t| t.id == MAIN_TRACK).flat_map(|t| &t.clips) {
        if let Some((asset, a, b)) = source(clip) {
            map.entry(asset.to_owned()).or_default().push((a, b));
        }
    }
    for ranges in map.values_mut() {
        ranges.sort();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for &(a, b) in ranges.iter() {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        *ranges = merged;
    }
    map
}

/// Parts of `before` not in `after`, ignoring slivers under a frame that rounding leaves.
fn removed(before: &[(i64, i64)], after: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for &(a, b) in before {
        let mut at = a;
        for &(c, d) in after.iter().filter(|(c, d)| *d > a && *c < b) {
            if c > at {
                out.push((at, c));
            }
            at = at.max(d);
        }
        if at < b {
            out.push((at, b));
        }
    }
    out.retain(|(a, b)| b - a >= 20_000);
    out
}

/// What a cut took out of the main track: the lengths, the source passages it removed from each file, and the
/// files it dropped altogether.
pub struct Cut {
    pub before_us: i64,
    pub after_us: i64,
    pub passages: HashMap<String, Vec<(i64, i64)>>,
    pub gone_assets: Vec<String>,
}

pub fn cut(before: &Project, after: &Project) -> Cut {
    let (was, now) = (coverage(before), coverage(after));
    let mut cut = Cut {
        before_us: before.duration_us(),
        after_us: after.duration_us(),
        passages: HashMap::new(),
        gone_assets: Vec::new(),
    };
    for (asset, ranges) in was {
        match now.get(&asset) {
            None => cut.gone_assets.push(asset),
            Some(left) => {
                let ranges = removed(&ranges, left);
                if !ranges.is_empty() {
                    cut.passages.insert(asset, ranges);
                }
            }
        }
    }
    cut.gone_assets.sort();
    cut
}

/// Whether `new` can be what a cut left of `old`: what stays of a clip whose start goes gets a new id.
fn rest_of(old: &Clip, new: &Clip) -> bool {
    match (&old.content, &new.content) {
        (ClipContent::Graphic { scene: a, .. }, ClipContent::Graphic { scene: b, .. }) => a == b,
        (a, b) => match (source(old), source(new)) {
            (Some((was, a0, a1)), Some((is, b0, b1))) => was == is && a0 < b1 && b0 < a1,
            _ => a == b,
        },
    }
}

/// The clip of the earlier project that a clip of the later one comes from: the same clip, or
/// the one playing most of the same source (a split piece gets a new id).
fn origins<'a>(before: &'a Project, after: &'a Project) -> Vec<(&'a Clip, Option<&'a Clip>)> {
    let old: HashMap<&str, &Clip> = before.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.id.as_str(), c)).collect();
    let media: Vec<&Clip> = before.tracks.iter().flat_map(|t| &t.clips).filter(|c| source(c).is_some()).collect();
    let kept: HashSet<&str> = after.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.as_str()).collect();
    after
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
        .map(|(track, clip)| {
            let origin = old.get(clip.id.as_str()).copied().or_else(|| {
                let Some((asset, a, b)) = source(clip) else {
                    let mut there = before.tracks.iter().filter(|t| t.id == track.id).flat_map(|t| &t.clips);
                    return there.find(|c| !kept.contains(c.id.as_str()) && rest_of(c, clip));
                };
                media
                    .iter()
                    .filter_map(|c| {
                        let (asset2, c0, c1) = source(c)?;
                        let overlap = b.min(c1) - a.max(c0);
                        (asset2 == asset && overlap > 0).then_some((overlap, *c))
                    })
                    .max_by_key(|(overlap, _)| *overlap)
                    .map(|(_, c)| c)
            });
            (clip, origin)
        })
        .collect()
}

fn scale(clip: &Clip) -> f32 {
    match &clip.content {
        ClipContent::Media { transform, .. }
        | ClipContent::Text { transform, .. }
        | ClipContent::Shape { transform, .. }
        | ClipContent::Graphic { transform, .. } => transform.scale,
        ClipContent::Adjustment { .. } => 1.0,
    }
}

fn position(clip: &Clip) -> (f32, f32) {
    match &clip.content {
        ClipContent::Media { transform, .. }
        | ClipContent::Text { transform, .. }
        | ClipContent::Shape { transform, .. }
        | ClipContent::Graphic { transform, .. } => (transform.x, transform.y),
        ClipContent::Adjustment { .. } => (0.0, 0.0),
    }
}

fn crop(clip: &Clip) -> Option<Crop> {
    match &clip.content {
        ClipContent::Media { transform, .. }
        | ClipContent::Text { transform, .. }
        | ClipContent::Shape { transform, .. }
        | ClipContent::Graphic { transform, .. } => transform.crop,
        ClipContent::Adjustment { .. } => None,
    }
}

fn masks(clip: &Clip) -> &[Mask] {
    clip.own_transform().map_or(&[], |t| &t.masks)
}

/// The file and the time in it the main track shows at `t_us`.
fn shown_source(project: &Project, t_us: i64) -> Option<(&str, f64)> {
    let clip = project.tracks.iter().find(|t| t.id == MAIN_TRACK)?.clips.iter().find(|c| c.contains(t_us))?;
    let (asset, from, _) = source(clip)?;
    let at = Retime::of(clip).map_or(from as f64, |map| map.source_at((t_us - clip.start_us) as f64));
    Some((asset, at))
}

/// Whether the main track shows the same picture in both, or none in both. A cut moves a ramped clip's times by less
/// than a frame.
fn same_picture(a: Option<(&str, f64)>, b: Option<(&str, f64)>) -> bool {
    match (a, b) {
        (Some((a, was)), Some((b, now))) => a == b && (was - now).abs() < 5_000.0,
        (None, None) => true,
        _ => false,
    }
}

/// The changes on every timeline, each line naming its timeline once the project has more than one.
pub fn summarize(before: &Project, after: &Project) -> Vec<RunChange> {
    if !before.has_timelines() && !after.has_timelines() {
        return summarize_timeline(before, after);
    }
    let was: Vec<_> = before.list_timelines();
    let now: Vec<_> = after.list_timelines();
    let mut out = Vec::new();
    for timeline in &now {
        let about = |text: String| RunChange {
            text,
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: Some(timeline.id.clone()),
        };
        let Some(old) = was.iter().find(|t| t.id == timeline.id) else {
            out.push(about(format!(
                "Made the timeline {}, {} long",
                quote(&timeline.name),
                duration_text(timeline.duration_us)
            )));
            continue;
        };
        if old.name != timeline.name {
            out.push(about(format!("Renamed the timeline {} to {}", quote(&old.name), quote(&timeline.name))));
        }
        let (Ok(before), Ok(after)) = (before.viewing(&timeline.id), after.viewing(&timeline.id)) else { continue };
        if before.same_timeline(&after, &timeline.id) {
            continue;
        }
        out.extend(summarize_timeline(&before, &after).into_iter().map(|change| RunChange {
            text: format!("{}: {}", timeline.name, change.text),
            timeline_id: Some(timeline.id.clone()),
            ..change
        }));
    }
    for gone in was.iter().filter(|t| now.iter().all(|n| n.id != t.id)) {
        out.push(RunChange {
            text: format!("Deleted the timeline {}", quote(&gone.name)),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    out
}

fn summarize_timeline(before: &Project, after: &Project) -> Vec<RunChange> {
    let mut out = Vec::new();
    let asset_name =
        |id: &str| after.asset(id).or_else(|| before.asset(id)).map_or("a file".to_owned(), |a| a.name.clone());

    // Length.
    let cut = cut(before, after);
    let (was, now) = (cut.before_us, cut.after_us);
    if (was - now).abs() >= 50_000 {
        let verb = if now < was { "Shortened" } else { "Lengthened" };
        out.push(RunChange {
            text: format!("{verb} the video from {} to {}", duration_text(was), duration_text(now)),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }

    // What was cut out of the main track, and takes that left it entirely.
    let passages: Vec<_> = cut.passages.values().flatten().collect();
    if !passages.is_empty() {
        let total: i64 = passages.iter().map(|(a, b)| b - a).sum();
        out.push(RunChange {
            text: format!("Cut out {}, {} in total", count(passages.len(), "passage", "passages"), secs(total)),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    let mut gone_takes: Vec<_> = cut.gone_assets.iter().map(|id| asset_name(id)).collect();
    gone_takes.sort();
    for name in gone_takes {
        out.push(RunChange {
            text: format!("Removed {name} from the main track"),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }

    let pairs = origins(before, after);
    let track_of: HashMap<&str, (&str, TrackKind, bool)> = after
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (c.id.as_str(), (t.id.as_str(), t.kind, t.is_captions()))))
        .collect();

    // Media placed on the timeline that was not there before (split pieces are not new).
    let added: Vec<&Clip> = pairs.iter().filter(|(c, o)| o.is_none() && source(c).is_some()).map(|(c, _)| *c).collect();
    let mut by_asset: Vec<(String, bool, Vec<&Clip>)> = Vec::new();
    for clip in added {
        let (name, freeze) = (asset_name(source(clip).unwrap().0), clip.is_freeze());
        match by_asset.iter_mut().find(|(n, f, _)| *n == name && *f == freeze) {
            Some((_, _, clips)) => clips.push(clip),
            None => by_asset.push((name, freeze, vec![clip])),
        }
    }
    for (name, freeze, clips) in &by_asset {
        let place = match track_of.get(clips[0].id.as_str()) {
            Some((_, TrackKind::Audio, _)) => " on an audio track",
            Some((id, _, _)) if *id == MAIN_TRACK => "",
            _ => " as an overlay",
        };
        let what = if *freeze { "Froze a frame of" } else { "Added" };
        out.push(line(format!("{what} {name}{place}"), clips));
    }
    let old: HashSet<&str> = before.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.as_str()).collect();
    let mut removed: Vec<(String, bool, usize)> = Vec::new();
    for track in before.tracks.iter().filter(|t| t.id != MAIN_TRACK) {
        let now = || after.tracks.iter().filter(|t| t.id == track.id).flat_map(|t| &t.clips);
        for clip in &track.clips {
            if track_of.contains_key(clip.id.as_str())
                || now().any(|c| !old.contains(c.id.as_str()) && rest_of(clip, c))
            {
                continue;
            }
            let what = match &clip.content {
                ClipContent::Media { asset_id, .. } if track.kind == TrackKind::Audio => {
                    format!("{} from an audio track", asset_name(asset_id))
                }
                ClipContent::Media { asset_id, .. } => format!("the overlay {}", asset_name(asset_id)),
                ClipContent::Shape { kind, .. } => format!("the {}", kind.name().to_lowercase()),
                ClipContent::Graphic { scene, .. } => {
                    format!("the graphic {}", quote(nuzky_engine::graphics::name(scene)))
                }
                ClipContent::Adjustment { .. } => "an adjustment layer".to_owned(),
                ClipContent::Text { .. } => continue,
            };
            let mut others = after.tracks.iter().filter(|t| t.kind == track.kind && t.id != MAIN_TRACK);
            let file = source(clip).map(|s| s.0);
            let plays_on = file.is_some() && others.any(|t| t.clips.iter().any(|c| source(c).map(|s| s.0) == file));
            match removed.iter_mut().find(|(w, ..)| *w == what) {
                Some((_, _, n)) => *n += 1,
                None => removed.push((what, plays_on, 1)),
            }
        }
    }
    for (what, plays_on, n) in removed {
        let of = if plays_on { format!("{} of ", count(n, "clip", "clips")) } else { String::new() };
        out.push(line(format!("Removed {of}{what}"), &[]));
    }
    let layers: Vec<&Clip> = pairs
        .iter()
        .filter(|(c, o)| o.is_none() && matches!(c.content, ClipContent::Adjustment { .. }))
        .map(|(c, _)| *c)
        .collect();
    if !layers.is_empty() {
        out.push(line(format!("Added {}", count(layers.len(), "adjustment layer", "adjustment layers")), &layers));
    }
    let mut shapes: Vec<(ShapeKind, Vec<&Clip>)> = Vec::new();
    for (clip, origin) in &pairs {
        let ClipContent::Shape { kind, .. } = clip.content else { continue };
        if origin.is_some() {
            continue;
        }
        match shapes.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, clips)) => clips.push(clip),
            None => shapes.push((kind, vec![clip])),
        }
    }
    for (kind, clips) in &shapes {
        let name = kind.name().to_lowercase();
        out.push(line(format!("Added {}", count(clips.len(), &name, &format!("{name}s"))), clips));
    }
    for (clip, origin) in &pairs {
        if let (ClipContent::Graphic { scene, .. }, None) = (&clip.content, origin) {
            out.push(line(format!("Added the graphic {}", quote(nuzky_engine::graphics::name(scene))), &[clip]));
        }
    }

    // Captions of the speech, their translations and titles.
    let clips_of = |p: &'_ Project, keep: &dyn Fn(&Track) -> bool| -> Vec<Clip> {
        p.tracks.iter().filter(|t| keep(t)).flat_map(|t| t.clips.clone()).collect()
    };
    caption_lines(
        &mut out,
        &clips_of(before, &Track::is_speech_captions),
        &clips_of(after, &Track::is_speech_captions),
        None,
    );
    let mut languages: Vec<&str> =
        before.tracks.iter().chain(&after.tracks).filter_map(|t| t.translation.as_deref()).collect();
    languages.sort();
    languages.dedup();
    for language in languages {
        let translated = |t: &Track| t.is_captions() && t.translation.as_deref() == Some(language);
        let name = language_name(language).unwrap_or(language);
        caption_lines(&mut out, &clips_of(before, &translated), &clips_of(after, &translated), Some(name));
    }
    let text_clips = |p: &'_ Project| clips_of(p, &|t: &Track| t.kind == TrackKind::Text && !t.is_captions());
    let (titles_before, titles_after) = (text_clips(before), text_clips(after));
    let text_of = |c: &Clip| match &c.content {
        ClipContent::Text { text, .. } => text.clone(),
        ClipContent::Media { .. }
        | ClipContent::Adjustment { .. }
        | ClipContent::Shape { .. }
        | ClipContent::Graphic { .. } => String::new(),
    };
    for t in &titles_after {
        match titles_before.iter().find(|b| b.id == t.id) {
            None => out.push(line(format!("Added the text {}", quote(&text_of(t))), &[t])),
            Some(b) if text_of(b) != text_of(t) => {
                out.push(line(format!("Changed a text to {}", quote(&text_of(t))), &[t]))
            }
            _ => {}
        }
    }
    for b in titles_before.iter().filter(|b| !titles_after.iter().any(|t| t.id == b.id)) {
        out.push(RunChange {
            text: format!("Removed the text {}", quote(&text_of(b))),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }

    // Changes to clips that were already there, grouped by what changed.
    let mut zoomed: Vec<(&Clip, f32)> = Vec::new();
    let mut grouped: Vec<(&'static str, Vec<&Clip>)> = Vec::new();
    for &(clip, origin) in &pairs {
        let Some(o) = origin else { continue };
        let mut push = |what: &'static str| match grouped.iter_mut().find(|(w, _)| *w == what) {
            Some((_, clips)) => clips.push(clip),
            None => grouped.push((what, vec![clip])),
        };
        if let (
            ClipContent::Media {
                volume: v1,
                speed: s1,
                keep_pitch: k1,
                reverse: r1,
                ramp: rp1,
                adjust: a1,
                fade_in_us: fi1,
                fade_out_us: fo1,
                clean_voice: cv1,
                dereverb: dr1,
                normalize: n1,
                leveler: l1,
                voice_effect: ve1,
                equalizer: eq1,
                room: rm1,
                shape: sh1,
                duck_db: d1,
                mono: m1,
                background: b1,
                log: lg1,
                lut: lt1,
                chroma_key: c1,
                cutout: o1,
                stem: st1,
                stabilize: steady1,
                enhance: sharp1,
                eye_contact: eye1,
                asset_id: _,
                source_in_us: _,
                transform: _,
            },
            ClipContent::Media {
                volume: v2,
                speed: s2,
                keep_pitch: k2,
                reverse: r2,
                ramp: rp2,
                adjust: a2,
                fade_in_us: fi2,
                fade_out_us: fo2,
                clean_voice: cv2,
                dereverb: dr2,
                normalize: n2,
                leveler: l2,
                voice_effect: ve2,
                equalizer: eq2,
                room: rm2,
                shape: sh2,
                duck_db: d2,
                mono: m2,
                background: b2,
                log: lg2,
                lut: lt2,
                chroma_key: c2,
                cutout: o2,
                stem: st2,
                stabilize: steady2,
                enhance: sharp2,
                eye_contact: eye2,
                ..
            },
        ) = (&o.content, &clip.content)
        {
            // A new place and crop together, as a split screen gives, is one change rather than a zoom.
            let framed = clip.keyframes == o.keyframes && crop(clip) != crop(o) && position(clip) != position(o);
            if framed {
                push("Moved and cropped");
            } else if (scale(clip) - scale(o)).abs() > 0.005 && clip.keyframes == o.keyframes {
                if scale(clip) > scale(o) {
                    zoomed.push((clip, scale(clip) / scale(o).max(0.01)));
                } else {
                    push("Zoomed out on");
                }
            }
            if v1 != v2 {
                push("Changed the volume of");
            }
            if rp1 != rp2 {
                push(if rp2.is_empty() { "Removed the speed ramp of" } else { "Ramped the speed of" });
            } else if s1 != s2 {
                push("Changed the speed of");
            } else if k1 != k2 {
                push(if *k2 { "Turned on Keep pitch for" } else { "Turned off Keep pitch for" });
            }
            if r1 != r2 {
                push(if *r2 { "Reversed" } else { "Turned off Reverse for" });
            }
            if a1 != a2 || lg1 != lg2 || lt1 != lt2 {
                push("Changed the colour of");
            }
            if sh1 != sh2 || (crop(clip) != crop(o) && clip.keyframes == o.keyframes && !framed) {
                push("Changed the crop or shape of");
            }
            if masks(clip) != masks(o) && clip.keyframes == o.keyframes {
                push(match (masks(o).len(), masks(clip).len()) {
                    (was, now) if now > was => "Added a mask to",
                    (1, 0) => "Removed the mask of",
                    (_, 0) => "Removed the masks of",
                    (was, now) if now < was => "Removed a mask of",
                    (1, _) => "Changed the mask of",
                    _ => "Changed the masks of",
                });
            }
            if o1 != o2 {
                push(match (o1.is_none(), o2) {
                    (_, Cutout::None) => "Brought back what was cut out of",
                    (true, Cutout::Object { remove: false, .. }) => "Cut an object out of",
                    (true, Cutout::Object { remove: true, .. }) => "Took an object out of",
                    _ => "Changed the object cut out of",
                });
            }
            if st1 != st2 {
                push("Split the voice and the background of");
            }
            if (fi1, fo1) != (fi2, fo2) {
                push("Changed the sound fades of");
            }
            if !cv1 && *cv2 {
                push("Turned on Clean voice for");
            } else if *cv1 && !cv2 {
                push("Turned off Clean voice for");
            }
            if dr1 != dr2 {
                push(match (*dr1 > 0.0, *dr2 > 0.0) {
                    (false, true) => "Turned on Reduce echo for",
                    (true, false) => "Turned off Reduce echo for",
                    _ => "Changed how much echo is reduced in",
                });
            }
            if n1 != n2 {
                push(if *n2 { "Turned on Match loudness for" } else { "Turned off Match loudness for" });
            }
            if l1 != l2 {
                push(match (*l1 > 0.0, *l2 > 0.0) {
                    (false, true) => "Turned on Even out volume for",
                    (true, false) => "Turned off Even out volume for",
                    _ => "Changed how much the volume is evened out in",
                });
            }
            if ve1 != ve2 {
                push(match (ve1.is_none(), ve2.is_none()) {
                    (false, true) => "Turned off the voice changer for",
                    _ => "Changed the voice of",
                });
            }
            if eq1 != eq2 {
                push(if eq2.is_flat() { "Turned off the equalizer for" } else { "Equalized the sound of" });
            }
            if rm1 != rm2 {
                push(match (rm1.is_none(), rm2.is_none()) {
                    (true, false) => "Added echo to",
                    (false, true) => "Removed the echo of",
                    _ => "Changed the echo of",
                });
            }
            if d1 != d2 {
                push(match (*d1 > 0.0, *d2 > 0.0) {
                    (false, true) => "Turned on Lower under speech for",
                    (true, false) => "Turned off Lower under speech for",
                    _ => "Changed how much speech lowers",
                });
            }
            if m1 != m2 {
                push(match (m1.is_off(), m2.is_off()) {
                    (true, false) => "Turned on Mono for",
                    (false, true) => "Turned off Mono for",
                    _ => "Changed which side Mono plays in",
                });
            }
            if b1 != b2 {
                push(match b2 {
                    Background::None => "Removed the background of",
                    Background::Blur { .. } => "Blurred the background of",
                    Background::Color { .. } | Background::Image { .. } => "Replaced the background of",
                });
            }
            if steady1 != steady2 {
                push(match (steady1.is_none(), steady2.is_none()) {
                    (true, false) => "Stabilized",
                    (false, true) => "Turned off Stabilization for",
                    _ => "Changed the stabilization of",
                });
            }
            if sharp1 != sharp2 {
                push(if *sharp2 { "Enhanced" } else { "Turned off Enhance for" });
            }
            if eye1 != eye2 {
                push(if *eye2 { "Turned on Eye contact for" } else { "Turned off Eye contact for" });
            }
            if c1 != c2 {
                push(match (c1.is_none(), c2.is_none()) {
                    (true, false) => "Removed the green or blue screen of",
                    (false, true) => "Brought back the green or blue screen of",
                    _ => "Changed how the green or blue screen is removed from",
                });
            }
        }
        if let (ClipContent::Adjustment { adjust: a1, lut: l1 }, ClipContent::Adjustment { adjust: a2, lut: l2 }) =
            (&o.content, &clip.content)
            && (a1 != a2 || l1 != l2)
        {
            push("Changed the colour of");
        }
        if let (ClipContent::Shape { style: s1, .. }, ClipContent::Shape { style: s2, .. }) =
            (&o.content, &clip.content)
            && s1 != s2
        {
            push("Changed the look of");
        }
        if clip.effects != o.effects {
            push(match (o.effects.len(), clip.effects.len()) {
                (was, now) if now > was => "Added an effect to",
                (1, 0) => "Removed the effect of",
                (_, 0) => "Removed the effects of",
                (was, now) if now < was => "Removed an effect of",
                (1, _) => "Changed the effect of",
                _ => "Changed the effects of",
            });
        }
        if clip.keyframes != o.keyframes {
            let same = |(k, was): (&Keyframe, &Keyframe)| k.t_us == was.t_us && k.transform == was.transform;
            let eased = clip.keyframes.len() == o.keyframes.len() && clip.keyframes.iter().zip(&o.keyframes).all(same);
            push(match (clip.keyframes.is_empty(), eased) {
                (true, _) => "Removed the motion of",
                (_, true) => "Changed the keyframe curves of",
                _ => "Added motion to",
            });
        }
        let round = |c: &Clip| c.anim_loop.map(|looped| (looped.kind, looped.duration_us));
        if (&clip.anim_in, &clip.anim_out) != (&o.anim_in, &o.anim_out) || round(clip) != round(o) {
            push("Changed the animations of");
        }
        if clip.transition_in != o.transition_in && clip.id == o.id {
            push(if clip.transition_in.is_some() { "Added transitions to" } else { "Removed transitions from" });
        }
    }
    if !zoomed.is_empty() {
        let lo = zoomed.iter().map(|(_, f)| *f).fold(f32::MAX, f32::min);
        let hi = zoomed.iter().map(|(_, f)| *f).fold(0.0, f32::max);
        let factor = if hi - lo < 0.01 { format!("{lo:.2}×") } else { format!("{lo:.2}–{hi:.2}×") };
        let clips: Vec<&Clip> = zoomed.iter().map(|(c, _)| *c).collect();
        out.push(line(format!("Zoomed in on {} ({factor})", count(clips.len(), "place", "places")), &clips));
    }
    // Clips split in two where nothing was cut or zoomed: a new piece of a clip, playing its own part of it.
    if passages.is_empty() && zoomed.is_empty() {
        let pieces: Vec<&Clip> = pairs
            .iter()
            .filter(|(c, o)| o.is_some_and(|o| o.id != c.id))
            .filter_map(|(c, _)| {
                let (asset, a, b) = source(c)?;
                let alone = pairs
                    .iter()
                    .all(|(d, _)| d.id == c.id || source(d).is_none_or(|(x, c0, c1)| x != asset || c1 <= a || c0 >= b));
                alone.then_some(*c)
            })
            .collect();
        for piece in pieces.iter().take(3) {
            let name = asset_name(source(piece).map_or("", |s| s.0));
            out.push(line(format!("Split {name}"), &[*piece]));
        }
        if pieces.len() > 3 {
            out.push(line(format!("Split clips in {} more places", pieces.len() - 3), &pieces[3..]));
        }
    }
    for (what, clips) in grouped {
        let unique: HashSet<&str> = clips.iter().map(|c| c.id.as_str()).collect();
        let noun = if what.contains("transition") {
            count(unique.len(), "cut", "cuts")
        } else {
            count(unique.len(), "clip", "clips")
        };
        out.push(line(format!("{what} {noun}"), &clips));
    }

    // Tracks, canvas and the rest of the project.
    for t in &after.tracks {
        if let Some(b) = before.tracks.iter().find(|b| b.id == t.id) {
            let name = if t.name.is_empty() { "a track".to_owned() } else { format!("the {} track", t.name) };
            if b.muted != t.muted {
                out.push(RunChange {
                    text: format!("{} {name}", if t.muted { "Muted" } else { "Unmuted" }),
                    clip_ids: Vec::new(),
                    at_us: None,
                    timeline_id: None,
                });
            }
            if b.hidden != t.hidden {
                out.push(RunChange {
                    text: format!("{} {name}", if t.hidden { "Hid" } else { "Showed" }),
                    clip_ids: Vec::new(),
                    at_us: None,
                    timeline_id: None,
                });
            }
        }
    }
    let (c1, c2) = (&before.canvas, &after.canvas);
    if (c1.width, c1.height) != (c2.width, c2.height) {
        out.push(RunChange {
            text: format!("Changed the format to {} × {}", c2.width, c2.height),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    if c1.fps != c2.fps {
        out.push(RunChange {
            text: format!("Changed the frame rate to {} fps", c2.fps),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    if c1.background != c2.background || c1.background_blur != c2.background_blur {
        out.push(RunChange {
            text: "Changed the background".into(),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    let corrected = after.word_corrections.len() as i64 - before.word_corrections.len() as i64;
    if corrected > 0 {
        out.push(RunChange {
            text: format!("Corrected {}", count(corrected as usize, "word", "words")),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    } else if after.word_corrections != before.word_corrections {
        out.push(RunChange {
            text: "Changed word corrections".into(),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    let on_timeline: HashSet<&str> =
        after.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| source(c).map(|s| s.0)).collect();
    for a in after.assets.iter().filter(|a| before.asset(&a.id).is_none() && !on_timeline.contains(a.id.as_str())) {
        out.push(RunChange {
            text: format!("Imported {} into the library", a.name),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    for format in [ThumbnailFormat::Cover9x16, ThumbnailFormat::Youtube16x9] {
        let name = match format {
            ThumbnailFormat::Cover9x16 => "the 9:16 cover",
            ThumbnailFormat::Youtube16x9 => "the YouTube thumbnail",
        };
        // Cuts before its frame move the frame's time with the picture; showing the same moment, or none as before once
        // the frame was cut out of the video, it is the same cover. A cut that starts at its frame leaves the time and
        // changes the picture.
        let same = |old: &Thumbnail, new: &Thumbnail| {
            Thumbnail { time_us: new.time_us, ..old.clone() } == *new
                && (new.image.is_some()
                    || same_picture(shown_source(before, old.time_us), shown_source(after, new.time_us)))
        };
        let verb = match (before.thumbnail(format), after.thumbnail(format)) {
            (None, Some(_)) => "Made",
            (Some(_), None) => "Removed",
            (Some(old), Some(new)) if !same(old, new) => "Changed",
            _ => continue,
        };
        out.push(RunChange { text: format!("{verb} {name}"), clip_ids: Vec::new(), at_us: None, timeline_id: None });
    }
    let (was, now) = (&before.reel_candidates, &after.reel_candidates);
    let old = |id: &str| was.iter().find(|c| c.id == id);
    let made =
        now.iter().filter(|c| c.status == ReelStatus::Made && old(&c.id).is_none_or(|o| o.status != ReelStatus::Made));
    let made = made.count();
    let proposed = now.iter().filter(|c| c.status != ReelStatus::Made && old(&c.id).is_none()).count();
    let changed = now.iter().filter(|c| c.status != ReelStatus::Made && old(&c.id).is_some_and(|o| o != *c)).count();
    let removed = was.iter().filter(|o| !now.iter().any(|c| c.id == o.id)).count();
    for (n, what) in [(proposed, "Proposed"), (made, "Made"), (changed, "Changed"), (removed, "Removed")] {
        if n > 0 {
            out.push(RunChange {
                text: format!("{what} {}", count(n, "reel", "reels")),
                clip_ids: Vec::new(),
                at_us: None,
                timeline_id: None,
            });
        }
    }
    let chapters = match (before.chapters.as_slice(), after.chapters.as_slice()) {
        (was, now) if was == now => None,
        (_, []) => Some("Removed the chapters".to_owned()),
        ([], now) => Some(format!("Suggested {}", count(now.len(), "chapter", "chapters"))),
        _ => Some("Changed the chapters".to_owned()),
    };
    if let Some(text) = chapters {
        out.push(RunChange { text, clip_ids: Vec::new(), at_us: None, timeline_id: None });
    }
    if before.name != after.name {
        out.push(RunChange {
            text: format!("Renamed the project to {}", quote(&after.name)),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }

    // Anything else still says that something changed.
    if out.is_empty() && before != after {
        out.push(RunChange {
            text: "Changed the project".into(),
            clip_ids: Vec::new(),
            at_us: None,
            timeline_id: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::{EditCmd, Editor};
    use serde_json::json;

    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t"));
        let asset = |id: &str, name: &str, kind: &str, secs: i64| {
            json!({"id": id, "name": name, "path": format!("/m/{name}"), "kind": kind, "durationUs": secs * 1_000_000,
                   "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true, "rotation": 0, "mirror": false})
        };
        apply(
            &mut e,
            json!({"type": "addAssets", "assets": [asset("t1", "take-1.mp4", "video", 20), asset("m", "lofi.mp3", "audio", 60)]}),
        );
        apply(&mut e, json!({"type": "addClip", "assetId": "t1", "startUs": 0, "trackId": "main"}));
        e
    }

    fn apply(e: &mut Editor, cmd: serde_json::Value) {
        e.apply(serde_json::from_value::<EditCmd>(cmd).unwrap(), None).unwrap();
    }

    fn texts(changes: &[RunChange]) -> Vec<&str> {
        changes.iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn a_rough_cut_says_what_was_cut_captioned_and_zoomed() {
        let mut e = editor();
        apply(&mut e, json!({"type": "addClip", "assetId": "m", "startUs": 0, "trackId": null}));
        let before = e.project.clone();
        let music = before.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().clips[0].id.clone();
        apply(&mut e, json!({"type": "deleteClips", "clipIds": [music]}));
        apply(
            &mut e,
            json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": 2_000_000, "endUs": 4_000_000}, {"startUs": 10_000_000, "endUs": 12_500_000}]}),
        );
        let style = json!({"fontSize": 95.0, "color": "#ffffff", "strokeWidth": 7.5});
        let seg = |a: i64, b: i64, t: &str| json!({"startUs": a, "endUs": b, "text": t});
        apply(
            &mut e,
            json!({"type": "addCaptions", "style": style, "segments": [seg(0, 1_000_000, "dneska vám"), seg(1_000_000, 2_000_000, "ukážu jak"), seg(2_000_000, 3_000_000, "natočit video")]}),
        );
        apply(
            &mut e,
            json!({"type": "zoomRanges", "ranges": [{"startUs": 5_000_000, "endUs": 8_000_000, "scale": 1.2}]}),
        );
        let first = e.project.tracks[0].clips[0].id.clone();
        apply(&mut e, json!({"type": "updateClip", "clipId": first, "eyeContact": true}));
        let glitch = json!({"plugin": "glitch", "effect": "glitch", "name": "Glitch"});
        apply(&mut e, json!({"type": "setEffects", "clipId": first, "effects": [glitch]}));

        let changes = summarize(&before, &e.project);
        assert_eq!(
            texts(&changes),
            [
                "Shortened the video from 20.0 s to 15.5 s",
                "Cut out 2 passages, 4.5 s in total",
                "Removed lofi.mp3 from an audio track",
                "Added 3 captions",
                "Zoomed in on 1 place (1.20×)",
                "Turned on Eye contact for 1 clip",
                "Added an effect to 1 clip"
            ]
        );
        // Split pieces of the take are not new media, and each line points at its clips.
        assert_eq!(changes[3].clip_ids.len(), 3);
        assert_eq!(changes[3].at_us, Some(0));
        let zoomed = &e.project.tracks[0].clips.iter().find(|c| c.id == changes[4].clip_ids[0]).unwrap();
        assert_eq!(changes[4].at_us, Some(zoomed.start_us));
        assert!(scale(zoomed) > 1.1);

        // What a cut leaves of a clip whose start it takes has a new id: nothing was removed or added.
        let mut e = editor();
        apply(
            &mut e,
            json!({"type": "addAdjustment", "startUs": 0, "durationUs": 8_000_000, "adjust": null, "effects": null}),
        );
        apply(&mut e, json!({"type": "addClip", "assetId": "m", "startUs": 0, "trackId": null}));
        let music = |e: &Editor| {
            let track = e.project.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap();
            track.clips.iter().map(|c| c.id.clone()).collect::<Vec<_>>()
        };
        let whole = music(&e)[0].clone();
        apply(&mut e, json!({"type": "splitClip", "clipId": whole, "atUs": 5_000_000}));
        let before = e.project.clone();
        apply(&mut e, json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": 0, "endUs": 1_000_000}]}));
        let last = music(&e).pop().unwrap();
        apply(&mut e, json!({"type": "deleteClips", "clipIds": [last]}));
        assert_eq!(
            texts(&summarize(&before, &e.project)),
            [
                "Shortened the video from 20.0 s to 19.0 s",
                "Cut out 1 passage, 1.0 s in total",
                "Removed 1 clip of lofi.mp3 from an audio track"
            ]
        );
    }
}

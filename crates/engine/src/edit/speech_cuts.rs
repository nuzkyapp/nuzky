//! Cuts made from the transcript, kept so they can come back. A cut keeps what it took out of every track it cut, timed
//! from where it started, and the moments of a file that played right before and right after it. Those two moments
//! meet where the cut lies now, after any later edit, so bringing it back opens its time there again on the tracks it
//! cut, puts back what it took and joins it to the pieces it left, as undoing it would have.

use std::collections::HashSet;

use anyhow::{Result, bail, ensure};

use super::{EditOutcome, SpeechCutRange, TimeRange, heard_sides, new_id, set_words, shift_words};
use crate::model::{
    CaptionWord, Clip, ClipContent, CutEdge, CutKind, CutTrack, MAX_SPEECH_CUTS, Project, SpeechCut, Track,
};
use crate::retime::Retime;

/// Two moments of a file this close are one: cutting rounds where a piece starts in its file to the microsecond.
const SAME_MOMENT_US: f64 = 1_000.0;

impl Project {
    /// Cuts `cuts` out of the tracks not `kept`, as `RippleDeleteRanges` does, and keeps what each range took out.
    pub(super) fn cut_speech(&mut self, cuts: Vec<SpeechCutRange>, kept: &[bool], min: i64) -> Result<()> {
        ensure!(cuts.iter().all(|c| 0 <= c.start_us && c.start_us < c.end_us), "A cut starts before it ends");
        let asked = cuts.iter().map(|c| TimeRange { start_us: c.start_us, end_us: c.end_us }).collect();
        let ranges = self.ripple_ranges(asked, kept, min);
        let cut_tracks: Vec<usize> = (0..self.tracks.len()).filter(|&ti| !kept[ti]).collect();
        let mut made: Vec<SpeechCut> = ranges
            .iter()
            .map(|r| SpeechCut {
                id: new_id(),
                kind: kind_of(&cuts, *r),
                duration_us: r.end_us - r.start_us,
                before: self.edge(&cut_tracks, r.start_us, true),
                after: self.edge(&cut_tracks, r.end_us, false),
                tracks: Vec::new(),
            })
            .collect();
        // Later ranges first, so earlier coordinates stay valid while cutting.
        for (range, cut) in ranges.iter().zip(made.iter_mut()).rev() {
            cut.tracks = cut_tracks.iter().map(|&ti| self.take(ti, *range, min)).collect();
        }
        self.speech_cuts.extend(made);
        let over = self.speech_cuts.len().saturating_sub(MAX_SPEECH_CUTS);
        self.speech_cuts.drain(..over);
        Ok(())
    }

    /// The moment of a file that plays on the timeline right before `t` (`before`) or from `t` on, on the first of
    /// `tracks` that plays one there.
    fn edge(&self, tracks: &[usize], t: i64, before: bool) -> Option<CutEdge> {
        tracks.iter().flat_map(|&ti| &self.tracks[ti].clips).find_map(|clip| {
            let covers = if before { clip.start_us < t && t <= clip.end_us() } else { clip.contains(t) };
            let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
            let map = Retime::of(clip).filter(|m| covers && !m.reverse())?;
            Some(CutEdge {
                asset_id: asset_id.clone(),
                source_us: map.source_at((t - clip.start_us) as f64).round() as i64,
            })
        })
    }

    /// Cuts `range` out of one track and returns what it took.
    fn take(&mut self, ti: usize, range: TimeRange, min: i64) -> CutTrack {
        let track = &self.tracks[ti];
        let ids: HashSet<String> = track.clips.iter().map(|c| c.id.clone()).collect();
        let touched: Vec<Clip> =
            track.clips.iter().filter(|c| c.start_us < range.end_us && range.start_us < c.end_us()).cloned().collect();
        let mut taken = Track {
            id: track.id.clone(),
            kind: track.kind,
            name: track.name.clone(),
            muted: track.muted,
            hidden: track.hidden,
            keep_in_place: track.keep_in_place,
            clips: Vec::new(),
            translation: track.translation.clone(),
        };
        self.ripple_delete_track(ti, range, min);
        // Only a clip across the range's end leaves a new piece where the range was.
        let right = self.tracks[ti]
            .clips
            .iter()
            .find(|c| c.start_us == range.start_us && !ids.contains(&c.id))
            .map(|c| c.id.clone());
        let mut joins = Vec::new();
        for clip in &touched {
            let across = clip.start_us < range.end_us && range.end_us < clip.end_us();
            let left = self.tracks[ti].clips.iter().any(|c| c.id == clip.id) || (across && right.is_some());
            // Nothing of it left beside the cut: it comes back whole, as far as there is room.
            let piece = if left || matches!(clip.content, ClipContent::Graphic { .. }) {
                slice(clip, range)
            } else {
                Some(Clip { start_us: clip.start_us - range.start_us, ..clip.clone() })
            };
            if let Some(piece) = piece {
                taken.clips.push(piece);
                joins.push(if across { right.clone() } else { None });
            }
        }
        let lead_us = taken.clips.iter().map(|c| -c.start_us).max().unwrap_or(0).max(0);
        for clip in &mut taken.clips {
            clip.start_us += lead_us;
        }
        CutTrack { track: taken, index: ti, joins, lead_us }
    }

    /// Where `cut` lies on the timeline now: where the moment before it ends and the moment after it starts, or
    /// either of them when the other was cut away too. None when neither plays any longer or they lie apart.
    pub fn locate_speech_cut(&self, cut: &SpeechCut) -> Option<i64> {
        let ends = cut.before.as_ref().map_or_else(Vec::new, |e| self.moments(e, true));
        let starts = cut.after.as_ref().map_or_else(Vec::new, |e| self.moments(e, false));
        if let Some(&t) = ends.iter().find(|t| starts.contains(t)) {
            return Some(t);
        }
        match (ends.first(), starts.first()) {
            (Some(&t), None) | (None, Some(&t)) => Some(t),
            _ => None,
        }
    }

    /// Where media clips end playing `edge` (`end`) or start playing it, main track first.
    fn moments(&self, edge: &CutEdge, end: bool) -> Vec<i64> {
        let mut found = Vec::new();
        for clip in self.tracks.iter().flat_map(|t| &t.clips) {
            let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
            let Some(map) = Retime::of(clip).filter(|m| *asset_id == edge.asset_id && !m.reverse()) else { continue };
            let (offset, at) = if end { (clip.duration_us, clip.end_us()) } else { (0, clip.start_us) };
            if (map.source_at(offset as f64) - edge.source_us as f64).abs() <= SAME_MOMENT_US && !found.contains(&at) {
                found.push(at);
            }
        }
        found
    }

    /// Brings back the cuts `ids`, newest first, so cuts made one after another come back as undoing them would.
    pub(super) fn restore_speech_cuts(&mut self, ids: &[String], out: &mut EditOutcome) -> Result<()> {
        ensure!(!ids.is_empty(), "Name at least one cut to bring back");
        if let Some(unknown) = ids.iter().find(|id| !self.speech_cuts.iter().any(|c| c.id == **id)) {
            bail!("Unknown cut {unknown}: it came back already or was never made");
        }
        let mut restored = 0;
        for index in (0..self.speech_cuts.len()).rev() {
            if !ids.contains(&self.speech_cuts[index].id) {
                continue;
            }
            let Some(at) = self.locate_speech_cut(&self.speech_cuts[index]) else {
                out.skipped.push(self.speech_cuts[index].id.clone());
                continue;
            };
            let cut = self.speech_cuts.remove(index);
            self.put_back(&cut, at);
            restored += 1;
        }
        ensure!(
            restored > 0,
            "The video around {} was cut away or moved, so it cannot come back. Use Undo instead.",
            if ids.len() == 1 { "this cut" } else { "these cuts" }
        );
        Ok(())
    }

    fn put_back(&mut self, cut: &SpeechCut, at: i64) {
        let length = cut.duration_us;
        for thumbnail in self.thumbnails.iter_mut().filter(|t| t.time_us >= at) {
            thumbnail.time_us += length;
        }
        for taken in &cut.tracks {
            let ti = match self.track_index(&taken.track.id) {
                Some(ti) => ti,
                None => {
                    let at = taken.index.clamp(1, self.tracks.len());
                    self.tracks.insert(at, Track { clips: Vec::new(), ..taken.track.clone() });
                    at
                }
            };
            self.open_track(ti, at, length);
            for (piece, join) in taken.track.clips.iter().zip(&taken.joins) {
                let mut placed = piece.clone();
                placed.start_us += at - taken.lead_us;
                // What lies there since keeps its place; the clip comes back into the room around it.
                let span = (placed.start_us, placed.end_us());
                let (mut from, mut to) = span;
                for c in self.tracks[ti].clips.iter().filter(|c| c.start_us < span.1 && span.0 < c.end_us()) {
                    if c.start_us <= at { from = from.max(c.end_us()) } else { to = to.min(c.start_us) }
                }
                if (from, to) != span {
                    let Some(part) = slice(&placed, TimeRange { start_us: from, end_us: to }) else { continue };
                    placed = Clip { start_us: part.start_us + from, ..part };
                }
                let original = std::mem::take(&mut placed.id);
                let used = self.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == original);
                placed.id = if used { new_id() } else { original.clone() };
                let id = placed.id.clone();
                let clips = &mut self.tracks[ti].clips;
                clips.push(placed);
                clips.sort_by_key(|c| c.start_us);
                let at = join_around(clips, &id, &original, join.as_deref());
                // Joined to a piece that came back with the clip's own id, it takes that id again.
                if clips[at].id != original && !self.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == original) {
                    self.tracks[ti].clips[at].id = original;
                }
            }
            // A caption's stretch without words that joined nothing would show nothing.
            self.tracks[ti].clips.retain(|c| !matches!(&c.content, ClipContent::Text { text, .. } if text.is_empty()));
        }
    }
}

/// The kind a range takes from the cuts asked for in it; deleting words by hand says most of what happened.
fn kind_of(cuts: &[SpeechCutRange], range: TimeRange) -> CutKind {
    let rank = |kind: CutKind| match kind {
        CutKind::Manual => 4,
        CutKind::Retake => 3,
        CutKind::Filler => 2,
        CutKind::Hesitation => 1,
        CutKind::Pause => 0,
    };
    cuts.iter()
        .filter(|c| c.start_us < range.end_us && range.start_us < c.end_us)
        .map(|c| c.kind)
        .max_by_key(|&kind| rank(kind))
        .unwrap_or(CutKind::Pause)
}

/// The part of `clip` inside `range`, timed from the range's start: a caption keeps the words said in it. A graphic
/// comes back only whole, since cutting into one moves its scene.
fn slice(clip: &Clip, range: TimeRange) -> Option<Clip> {
    let (from, to) = (clip.start_us.max(range.start_us), clip.end_us().min(range.end_us));
    let inside = clip.start_us >= range.start_us && clip.end_us() <= range.end_us;
    if to <= from || (matches!(clip.content, ClipContent::Graphic { .. }) && !inside) {
        return None;
    }
    let (offset, length) = (from - clip.start_us, to - from);
    let mut piece = clip.clone();
    piece.start_us = from - range.start_us;
    piece.duration_us = length;
    if offset > 0 {
        piece.anim_in = None;
        piece.transition_in = None;
    }
    if to < clip.end_us() {
        piece.anim_out = None;
    }
    for k in &mut piece.keyframes {
        k.t_us -= offset;
    }
    shift_words(&mut piece, offset);
    let part = Retime::of(clip).filter(|m| m.is_retimed()).map(|m| m.part(offset, offset + length));
    match &mut piece.content {
        ClipContent::Media { source_in_us, speed, ramp, fade_in_us, fade_out_us, .. } => {
            match part {
                Some((source, average, shape)) => (*source_in_us, *speed, *ramp) = (source, average, shape),
                None => *source_in_us += (offset as f64 * *speed as f64).round() as i64,
            }
            if offset > 0 {
                *fade_in_us = 0;
            }
            if to < clip.end_us() {
                *fade_out_us = 0;
            }
        }
        ClipContent::Text { .. } => {
            if let Some((_, said)) = heard_sides(&piece, 0, 0) {
                set_words(&mut piece, said);
            }
        }
        _ => {}
    }
    Some(piece)
}

/// A generated caption, or a stretch of one without words: its text is its words.
fn generated(clip: &Clip) -> bool {
    matches!(&clip.content, ClipContent::Text { text, words, .. }
        if words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") == *text)
}

/// `b` plays on from `a` in the same file, at the same steady speed.
fn continues(a: &Clip, b: &Clip) -> bool {
    let (ClipContent::Media { asset_id: x, speed: p, .. }, ClipContent::Media { asset_id: y, speed: q, .. }) =
        (&a.content, &b.content)
    else {
        return false;
    };
    let (Some(m), Some(n)) = (Retime::of(a), Retime::of(b)) else { return false };
    x == y
        && p == q
        && !m.is_retimed()
        && !n.is_retimed()
        && (m.source_at(a.duration_us as f64) - n.source_at(0.0)).abs() <= SAME_MOMENT_US
}

/// Gives `into`, a part of the clip `from` is now, the settings `from` has, keeping where it plays in its file.
fn adopt(from: &Clip, into: &mut Clip) {
    match (&from.content, &mut into.content) {
        (
            ClipContent::Media { .. },
            ClipContent::Media { source_in_us, speed, ramp, reverse, fade_in_us, fade_out_us, .. },
        ) => {
            let timing = (*source_in_us, *speed, std::mem::take(ramp), *reverse, *fade_in_us, *fade_out_us);
            into.content = from.content.clone();
            if let ClipContent::Media { source_in_us, speed, ramp, reverse, fade_in_us, fade_out_us, .. } =
                &mut into.content
            {
                (*source_in_us, *speed, *ramp, *reverse, *fade_in_us, *fade_out_us) = timing;
            }
            into.effects = from.effects.clone();
        }
        (ClipContent::Text { style: s, transform: t, .. }, ClipContent::Text { style, transform, .. }) => {
            (*style, *transform) = (s.clone(), *t)
        }
        _ => {}
    }
}

/// `b`, the part of `a`'s clip that came after it, can join the end of `a` as one clip: nothing marks the edge between
/// them and they look the same.
fn joinable(a: &Clip, b: &Clip) -> bool {
    let faded = |c: &Clip, out: bool| matches!(c.content, ClipContent::Media { fade_in_us, fade_out_us, .. } if (if out { fade_out_us } else { fade_in_us }) > 0);
    let keyframes: Vec<_> =
        a.keyframes.iter().map(|k| crate::model::Keyframe { t_us: k.t_us - a.duration_us, ..*k }).collect();
    if a.end_us() != b.start_us
        || a.anim_out.is_some()
        || b.anim_in.is_some()
        || b.transition_in.is_some()
        || faded(a, true)
        || faded(b, false)
        || a.layer != b.layer
        || a.effects != b.effects
        || keyframes != b.keyframes
    {
        return false;
    }
    let same_but_timing = |a: &ClipContent, b: &ClipContent| {
        let plain = |c: &ClipContent| {
            let mut c = c.clone();
            if let ClipContent::Media { source_in_us, fade_in_us, fade_out_us, .. } = &mut c {
                (*source_in_us, *fade_in_us, *fade_out_us) = (0, 0, 0);
            }
            c
        };
        plain(a) == plain(b)
    };
    match (&a.content, &b.content) {
        (ClipContent::Media { .. }, ClipContent::Media { .. }) => {
            continues(a, b) && same_but_timing(&a.content, &b.content)
        }
        (
            ClipContent::Text { text: x, style: s, transform: t, .. },
            ClipContent::Text { text: y, style: u, transform: v, .. },
        ) => s == u && t == v && ((generated(a) && generated(b)) || x == y),
        (ClipContent::Shape { .. }, ClipContent::Shape { .. })
        | (ClipContent::Adjustment { .. }, ClipContent::Adjustment { .. }) => a.content == b.content,
        _ => false,
    }
}

/// `b`, which `joinable` allows, becomes the end of `a`.
fn join(a: &mut Clip, b: Clip) {
    let offset = a.duration_us;
    if generated(a) && generated(&b) {
        let ClipContent::Text { words: later, .. } = b.content else { unreachable!() };
        if let ClipContent::Text { words, .. } = &a.content {
            let moved = later.into_iter().map(|w| CaptionWord {
                start_us: w.start_us + offset,
                end_us: w.end_us + offset,
                ..w
            });
            let all = words.iter().cloned().chain(moved).collect();
            set_words(a, all);
        }
    } else if let (ClipContent::Media { fade_out_us, .. }, ClipContent::Media { fade_out_us: last, .. }) =
        (&mut a.content, &b.content)
    {
        *fade_out_us = *last;
    }
    a.anim_out = b.anim_out;
    a.duration_us += b.duration_us;
}

/// Joins the clip `id`, put back from the clip `original`, to the piece of it before and to `right`, the piece after,
/// or to the clip itself where another cut brought it back. Returns where the joined clip is.
fn join_around(clips: &mut Vec<Clip>, id: &str, original: &str, right: Option<&str>) -> usize {
    let mut at = clips.iter().position(|c| c.id == id).expect("the clip just put back");
    let lineage = |c: &Clip, placed: &Clip, before: bool| {
        if matches!(c.content, ClipContent::Media { .. }) {
            if before { continues(c, placed) } else { continues(placed, c) }
        } else {
            c.id == original || (!before && Some(c.id.as_str()) == right)
        }
    };
    let left =
        at.checked_sub(1).filter(|&l| clips[l].end_us() == clips[at].start_us && lineage(&clips[l], &clips[at], true));
    let next = (at + 1 < clips.len()
        && clips[at + 1].start_us == clips[at].end_us()
        && lineage(&clips[at + 1], &clips[at], false))
    .then_some(at + 1);
    if let Some(l) = left {
        let from = clips[l].clone();
        adopt(&from, &mut clips[at]);
        if joinable(&clips[l], &clips[at]) {
            let placed = clips.remove(at);
            join(&mut clips[l], placed);
            at = l;
        }
    } else if let Some(n) = next {
        let from = clips[n].clone();
        adopt(&from, &mut clips[at]);
    }
    if next.is_some() && at + 1 < clips.len() && joinable(&clips[at], &clips[at + 1]) {
        let after = clips.remove(at + 1);
        join(&mut clips[at], after);
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditCmd;
    use crate::model::{Asset, AssetKind, TextStyle, TrackKind};

    const S: i64 = 1_000_000;

    fn asset(id: &str, kind: AssetKind, secs: i64) -> Asset {
        Asset {
            id: id.into(),
            name: id.into(),
            path: format!("/tmp/{id}"),
            kind,
            duration_us: secs * S,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        }
    }

    fn word(text: &str, from_ms: i64, to_ms: i64) -> CaptionWord {
        CaptionWord { text: text.into(), start_us: from_ms * 1000, end_us: to_ms * 1000, key: false, marked: None }
    }

    /// A 10 s talking head with music kept in place, a picture in picture, a title and captions over it.
    fn talk() -> (Project, String) {
        let mut p = Project::new("talk");
        p.apply(EditCmd::AddAssets {
            assets: vec![
                asset("v", AssetKind::Video, 10),
                asset("b", AssetKind::Video, 3),
                asset("m", AssetKind::Audio, 20),
            ],
        })
        .unwrap();
        p.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        p.apply(EditCmd::AddPictureInPicture { asset_id: "b".into(), start_us: 800_000, duration_us: None }).unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        p.apply(EditCmd::AddText { start_us: 1_200_000, text: "Title".into(), style: style.clone() }).unwrap();
        let segment = |start_us: i64, end_us: i64, words: Vec<CaptionWord>| crate::edit::CaptionSegment {
            start_us,
            end_us,
            text: words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
            words,
        };
        p.apply(EditCmd::AddCaptions {
            segments: vec![
                segment(
                    500_000,
                    2_000_000,
                    vec![word("one", 600, 900), word("two", 1100, 1400), word("three", 1600, 1900)],
                ),
                segment(2_000_000, 3_500_000, vec![word("four", 2200, 2600), word("five", 2900, 3300)]),
                segment(4_000_000, 4_800_000, vec![word("ehm", 4200, 4600)]),
            ],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let music = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id.clone();
        (p, music)
    }

    fn cut(p: &mut Project, music: &str, from_ms: i64, to_ms: i64, kind: CutKind) -> String {
        let cuts = vec![SpeechCutRange { start_us: from_ms * 1000, end_us: to_ms * 1000, kind }];
        p.apply(EditCmd::CutSpeech { cuts, keep_track_ids: vec![music.into()] }).unwrap();
        p.speech_cuts.last().unwrap().id.clone()
    }

    fn restore(p: &mut Project, ids: &[&String]) -> Result<EditOutcome> {
        p.apply(EditCmd::RestoreSpeechCuts { ids: ids.iter().map(|id| (*id).clone()).collect() })
    }

    /// Bringing a cut back gives the project as it was before the cut, clip ids, captions and the music kept in place
    /// included, also with the tracks unlinked.
    #[test]
    fn a_cut_comes_back_as_undo_would_bring_it() {
        for linked in [true, false] {
            let (mut p, music) = talk();
            p.apply(EditCmd::LinkTracks { linked }).unwrap();
            let before = p.clone();
            let id = cut(&mut p, &music, 1000, 1500, CutKind::Manual);
            assert_eq!(p.duration_us(), before.duration_us() - 500_000);
            assert_eq!((p.speech_cuts.len(), p.version), (1, 4));
            let captions = p.tracks.iter().find(|t| t.is_captions()).unwrap();
            assert_eq!(captions.clips.len(), 3, "the caption cut in its middle is two captions");
            assert_eq!(p.locate_speech_cut(&p.speech_cuts[0]), Some(1_000_000));
            restore(&mut p, &[&id]).unwrap();
            assert_eq!(p, before);

            // A caption whose only word is cut goes whole, and comes back whole, the silence around its word too.
            let id = cut(&mut p, &music, 4120, 4720, CutKind::Filler);
            let captions = p.tracks.iter().find(|t| t.is_captions()).unwrap();
            assert!(
                !captions.clips.iter().any(|c| matches!(&c.content, ClipContent::Text { text, .. } if text == "ehm"))
            );
            restore(&mut p, &[&id]).unwrap();
            assert_eq!(p, before);
        }
    }

    /// Cuts next to each other come back in either order, or together, as undoing both would.
    #[test]
    fn cuts_side_by_side_come_back_in_any_order() {
        let (original, music) = talk();
        let mut p = original.clone();
        let first = cut(&mut p, &music, 1000, 1500, CutKind::Retake);
        let second = cut(&mut p, &music, 500, 1000, CutKind::Filler);
        let both = p.clone();
        for order in [[&first, &second], [&second, &first]] {
            let mut p = both.clone();
            restore(&mut p, &[order[0]]).unwrap();
            assert_eq!(p.speech_cuts.len(), 1);
            restore(&mut p, &[order[1]]).unwrap();
            assert_eq!(p, original, "restored {order:?}");
        }
        p.apply(EditCmd::RestoreSpeechCuts { ids: vec![first, second] }).unwrap();
        assert_eq!(p, original);
    }

    /// What was cut comes back with the settings the clip around it has now, wherever later edits moved it.
    #[test]
    fn a_cut_comes_back_with_what_changed_since() {
        let (mut p, music) = talk();
        let id = cut(&mut p, &music, 1000, 1500, CutKind::Pause);
        cut(&mut p, &music, 200, 400, CutKind::Pause);
        // The second cut left the main clip in three; the middle one, before the first cut, gets quieter.
        let middle = p.tracks[0].clips[1].id.clone();
        let patch = serde_json::json!({"type": "updateClip", "clipId": middle, "volume": 0.5});
        p.apply(serde_json::from_value(patch).unwrap()).unwrap();
        restore(&mut p, &[&id]).unwrap();
        let media = |clip: &Clip| match &clip.content {
            ClipContent::Media { volume, source_in_us, .. } => {
                (clip.id.clone(), *source_in_us, clip.duration_us, *volume)
            }
            _ => unreachable!(),
        };
        assert_eq!(media(&p.tracks[0].clips[1]), (middle, 400_000, 1_100_000, 0.5), "the restored part joined it");
        let after = media(&p.tracks[0].clips[2]);
        assert_eq!((after.1, after.3), (1_500_000, 1.0), "the piece after the cut kept its own volume");
        assert_eq!(p.duration_us(), 9_800_000);
    }

    /// A cut whose surroundings went cannot come back and changes nothing; removing its media forgets it.
    #[test]
    fn a_cut_without_its_surroundings_is_refused() {
        let (mut p, music) = talk();
        let id = cut(&mut p, &music, 1000, 1500, CutKind::Manual);
        let mut gone = p.clone();
        let main: Vec<String> = gone.tracks[0].clips.iter().map(|c| c.id.clone()).collect();
        gone.apply(EditCmd::DeleteClips { clip_ids: main }).unwrap();
        assert_eq!(gone.locate_speech_cut(&gone.speech_cuts[0]), None);
        let refused = restore(&mut gone, &[&id]).unwrap_err().to_string();
        assert!(refused.contains("cannot come back"), "{refused}");
        let unknown = restore(&mut p, &[&"nope".to_string()]).unwrap_err().to_string();
        assert!(unknown.contains("Unknown cut"), "{unknown}");
        p.apply(EditCmd::RemoveAsset { asset_id: "b".into() }).unwrap();
        assert!(p.speech_cuts.is_empty());
        assert_eq!(p.version, 1);
    }
}

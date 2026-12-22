//! Cuts made from the transcript, kept so they can come back. A cut keeps what it took out of every track it cut, timed
//! from where it started, and the moments of a file that played right before and right after it. Those two moments
//! meet where the cut lies now, after any later edit, so bringing it back opens its time there again on the tracks it
//! cut, puts back what it took and joins it to the pieces it left, as undoing it would have.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail, ensure};

use super::{EditOutcome, SpeechCutRange, TimeRange, heard_sides, new_id, set_words, shift_words, stays_in_place};
use crate::model::{
    CaptionWord, Clip, ClipContent, CutEdge, CutKind, CutTrack, MAX_SPEECH_CUTS, Project, SpeechCut, Track, word_ranges,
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
        let left: Vec<String> =
            (0..self.tracks.len()).filter(|&ti| kept[ti]).map(|ti| self.tracks[ti].id.clone()).collect();
        let mut made: Vec<SpeechCut> = ranges
            .iter()
            .map(|r| SpeechCut {
                id: new_id(),
                kind: kind_of(&cuts, *r),
                duration_us: r.end_us - r.start_us,
                before: self.edge(&cut_tracks, r.start_us, true),
                after: self.edge(&cut_tracks, r.end_us, false),
                tracks: Vec::new(),
                kept: left.clone(),
            })
            .collect();
        // Later ranges first, so earlier coordinates stay valid while cutting.
        for (range, cut) in ranges.iter().zip(made.iter_mut()).rev() {
            cut.tracks = cut_tracks.iter().map(|&ti| self.take(ti, *range, min)).collect();
        }
        // Which clips play the moments beside each cut once all are cut, so copies of one take are told apart.
        let mut gone = 0;
        for (range, cut) in ranges.iter().zip(made.iter_mut()) {
            let at = range.start_us - gone;
            gone += range.end_us - range.start_us;
            for (edge, end) in [(&mut cut.before, true), (&mut cut.after, false)] {
                if let Some(edge) = edge {
                    edge.clip_id =
                        self.moments(edge, end).into_iter().find(|(place, _)| *place == at).map(|(_, clip)| clip);
                }
            }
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
                clip_id: None,
            })
        })
    }

    /// Cuts `range` out of one track and returns what it took: every part of a clip it touched that is gone after the
    /// cut, also a side a title or caption lost with it and a caption it took whole.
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
        let length = range.end_us - range.start_us;
        let mut joins = Vec::new();
        for clip in &touched {
            let across = clip.start_us < range.end_us && range.end_us < clip.end_us();
            // Where what is left of it was before the cut.
            let mut left: Vec<(i64, i64)> = Vec::new();
            for piece in
                self.tracks[ti].clips.iter().filter(|c| c.id == clip.id || (across && Some(&c.id) == right.as_ref()))
            {
                let (s, e) = (piece.start_us, piece.end_us());
                left.push((s, e.min(range.start_us)));
                left.push((s.max(range.start_us) + length, e + length));
            }
            left.retain(|(s, e)| s < e);
            left.sort_unstable();
            let mut from = clip.start_us;
            for (s, e) in left.into_iter().chain([(clip.end_us(), clip.end_us())]) {
                if from < s
                    && let Some(piece) =
                        slice(clip, TimeRange { start_us: from, end_us: s.min(clip.end_us()) }, range.start_us)
                {
                    taken.clips.push(piece);
                    joins.push(if across { right.clone() } else { None });
                }
                from = from.max(e);
            }
        }
        let lead_us = taken.clips.iter().map(|c| -c.start_us).max().unwrap_or(0).max(0);
        for clip in &mut taken.clips {
            clip.start_us += lead_us;
        }
        CutTrack { track: taken, index: ti, joins, lead_us }
    }

    /// Splits a clip at `at_us` as `split_one` does, keeping both pieces, and hands the kept cuts right after the clip,
    /// whose moment before them it ends playing, to its second piece, which plays that end now. Returns its index.
    pub(super) fn split_keeping_cuts(&mut self, ti: usize, ci: usize, at_us: i64) -> usize {
        let parents = self.lineage(None);
        let id = self.tracks[ti].clips[ci].id.clone();
        let held: Vec<usize> = (0..self.speech_cuts.len())
            .filter(|&i| {
                self.speech_cuts[i].before.as_ref().is_some_and(|edge| {
                    edge.clip_id.as_deref().is_some_and(|named| descends(&parents, &id, named))
                        && self.moments(edge, true).iter().any(|(_, clip)| *clip == id)
                })
            })
            .collect();
        let second = self.split_one(ti, ci, at_us);
        let piece = self.tracks[ti].clips[second].id.clone();
        for i in held {
            if let Some(edge) = &mut self.speech_cuts[i].before {
                edge.clip_id = Some(piece.clone());
            }
        }
        second
    }

    /// Where each kept cut lies on the timeline now (`locate_speech_cut`), in their order.
    pub fn speech_cut_places(&self) -> Vec<Option<i64>> {
        let parents = self.lineage(None);
        self.speech_cuts.iter().map(|cut| self.locate(cut, &parents)).collect()
    }

    /// Where `cut` lies on the timeline now: where the clip it named beside it, or a piece of that clip a later cut
    /// left, still ends or starts playing the moment it played there. Both, when both still do, must say the same
    /// place. A moment another clip plays only looks alike and never counts, so a cut whose clips are gone cannot come
    /// back. A cut that took the last media of the tracks it cut lies at 0 while they still have none.
    pub fn locate_speech_cut(&self, cut: &SpeechCut) -> Option<i64> {
        self.locate(cut, &self.lineage(None))
    }

    fn locate(&self, cut: &SpeechCut, parents: &HashMap<String, String>) -> Option<i64> {
        if cut.before.is_none() && cut.after.is_none() {
            let media = self
                .tracks
                .iter()
                .filter(|t| !cut.kept.contains(&t.id))
                .flat_map(|t| &t.clips)
                .any(|c| matches!(c.content, ClipContent::Media { .. }));
            return (!media).then_some(0);
        }
        let holds = |edge: &Option<CutEdge>, end: bool| -> Option<Vec<i64>> {
            let edge = edge.as_ref()?;
            let named = edge.clip_id.as_deref()?;
            let found: Vec<i64> = self
                .moments(edge, end)
                .into_iter()
                .filter(|(_, clip)| descends(parents, clip, named))
                .map(|(at, _)| at)
                .collect();
            (!found.is_empty()).then_some(found)
        };
        match (holds(&cut.before, true), holds(&cut.after, false)) {
            (Some(ends), Some(starts)) => ends.into_iter().find(|t| starts.contains(t)),
            (Some(places), None) | (None, Some(places)) => places.first().copied(),
            (None, None) => None,
        }
    }

    /// Which clip each piece a kept cut (and `also`) left after it is part of: the clip that cut went through.
    fn lineage(&self, also: Option<&SpeechCut>) -> HashMap<String, String> {
        let mut parents = HashMap::new();
        for taken in self.speech_cuts.iter().chain(also).flat_map(|c| &c.tracks) {
            for (piece, join) in taken.track.clips.iter().zip(&taken.joins) {
                if let Some(join) = join {
                    parents.insert(join.clone(), piece.id.clone());
                }
            }
        }
        parents
    }

    /// Where media clips end playing `edge` (`end`) or start playing it, and which clip.
    fn moments(&self, edge: &CutEdge, end: bool) -> Vec<(i64, String)> {
        let mut found = Vec::new();
        for clip in self.tracks.iter().flat_map(|t| &t.clips) {
            let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
            let Some(map) = Retime::of(clip).filter(|m| *asset_id == edge.asset_id && !m.reverse()) else { continue };
            let (offset, at) = if end { (clip.duration_us, clip.end_us()) } else { (0, clip.start_us) };
            if (map.source_at(offset as f64) - edge.source_us as f64).abs() <= SAME_MOMENT_US {
                found.push((at, clip.id.clone()));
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
        let restored = self.put_back_cuts(ids, out).len();
        ensure!(
            restored > 0,
            "The video around {} was cut away or moved, so it cannot come back. Use Undo instead.",
            if ids.len() == 1 { "this cut" } else { "these cuts" }
        );
        Ok(())
    }

    /// Puts back the cuts `ids`, newest first, and says where each starts once all of them are back; a cut that cannot
    /// be found is left out and named in `out.skipped`.
    fn put_back_cuts(&mut self, ids: &[String], out: &mut EditOutcome) -> Vec<(String, i64)> {
        let mut placed: Vec<(String, i64)> = Vec::new();
        for index in (0..self.speech_cuts.len()).rev() {
            if !ids.contains(&self.speech_cuts[index].id) {
                continue;
            }
            let Some(at) = self.locate_speech_cut(&self.speech_cuts[index]) else {
                out.skipped.push(self.speech_cuts[index].id.clone());
                continue;
            };
            let cut = self.speech_cuts.remove(index);
            // Opening its time moves what starts there on, as `open_track` moves the clips.
            for (_, start) in placed.iter_mut().filter(|(_, start)| *start >= at) {
                *start += cut.duration_us;
            }
            self.put_back(&cut, at);
            placed.push((cut.id, at));
        }
        placed
    }

    /// Where each of the cuts `ids` would start on the timeline if they all came back together, as
    /// `RestoreSpeechCuts` brings them back.
    pub fn restored_starts(&self, ids: &[String]) -> HashMap<String, i64> {
        self.clone().put_back_cuts(ids, &mut EditOutcome::default()).into_iter().collect()
    }

    fn put_back(&mut self, cut: &SpeechCut, at: i64) {
        let length = cut.duration_us;
        for thumbnail in self.thumbnails.iter_mut().filter(|t| t.time_us >= at) {
            thumbnail.time_us += length;
        }
        for taken in &cut.tracks {
            if self.track_index(&taken.track.id).is_none() {
                let at = taken.index.clamp(1, self.tracks.len());
                self.tracks.insert(at, Track { clips: Vec::new(), ..taken.track.clone() });
            }
        }
        // The tracks it cut open again, and so do tracks made since that follow the picture, such as captions made
        // after the cut; what it left in place stays.
        for ti in 0..self.tracks.len() {
            let track = &self.tracks[ti];
            let cut_it = cut.tracks.iter().any(|t| t.track.id == track.id);
            if cut_it || (!cut.kept.contains(&track.id) && !stays_in_place(track)) {
                self.open_track(ti, at, length);
            }
        }
        let parents = self.lineage(Some(cut));
        // Where the other kept cuts lie once this one's time is open: a piece never joins across one, which would
        // leave that cut inside a clip, where it could no longer come back.
        let stops: Vec<i64> = self.speech_cut_places().into_iter().flatten().collect();
        for taken in &cut.tracks {
            let Some(ti) = self.track_index(&taken.track.id) else { continue };
            // Which clip each piece put back went into, and the clip it was part of.
            let mut from: HashMap<String, String> = HashMap::new();
            for (piece, join) in taken.track.clips.iter().zip(&taken.joins) {
                let mut placed = piece.clone();
                placed.start_us += at - taken.lead_us;
                // What lies there since keeps its place; the clip comes back into the room around it.
                let span = (placed.start_us, placed.end_us());
                let (mut start, mut end) = (span.0.max(0), span.1);
                for c in self.tracks[ti].clips.iter().filter(|c| c.start_us < span.1 && span.0 < c.end_us()) {
                    if c.start_us <= at { start = start.max(c.end_us()) } else { end = end.min(c.start_us) }
                }
                if (start, end) != span {
                    let Some(part) = slice(&placed, TimeRange { start_us: start, end_us: end }, 0) else { continue };
                    placed = part;
                }
                let original = std::mem::take(&mut placed.id);
                let used = self.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == original);
                placed.id = if used { new_id() } else { original.clone() };
                let id = placed.id.clone();
                let clips = &mut self.tracks[ti].clips;
                clips.push(placed);
                clips.sort_by_key(|c| c.start_us);
                let (at, mut absorbed) = join_around(clips, &id, &original, join.as_deref(), (&from, &parents, &stops));
                // Joined to a piece that came back with the clip's own id, it takes that id again.
                if clips[at].id != original && !self.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == original) {
                    absorbed.push(std::mem::replace(&mut self.tracks[ti].clips[at].id, original.clone()));
                }
                // Cuts that named a clip now part of this one name this one, so they still find their place.
                let joined = self.tracks[ti].clips[at].id.clone();
                for other in &mut self.speech_cuts {
                    if let Some(edge) =
                        other.before.as_mut().filter(|e| e.clip_id.as_ref().is_some_and(|c| absorbed.contains(c)))
                    {
                        edge.clip_id = Some(joined.clone());
                    }
                    for piece in
                        other.tracks.iter_mut().flat_map(|t| &mut t.track.clips).filter(|c| absorbed.contains(&c.id))
                    {
                        piece.id = joined.clone();
                    }
                }
                from.insert(joined, original);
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

/// The part of `clip` inside `range`, timed from `origin`: a caption keeps the words said in it. A graphic comes back
/// only whole, since cutting into one moves its scene.
fn slice(clip: &Clip, range: TimeRange, origin: i64) -> Option<Clip> {
    let (from, to) = (clip.start_us.max(range.start_us), clip.end_us().min(range.end_us));
    let inside = clip.start_us >= range.start_us && clip.end_us() <= range.end_us;
    if to <= from || (matches!(clip.content, ClipContent::Graphic { .. }) && !inside) {
        return None;
    }
    let (offset, length) = (from - clip.start_us, to - from);
    let mut piece = clip.clone();
    piece.start_us = from - origin;
    piece.duration_us = length;
    if offset > 0 {
        piece.anim_in = None;
        piece.anim_loop = piece.anim_loop.map(|looped| looped.later(offset));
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
    matches!(&clip.content, ClipContent::Text { text, words, .. } if word_ranges(text, words).is_some())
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
    into.anim_loop = from.anim_loop.map(|looped| looped.later(into.start_us - from.start_us));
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
    // A title the cut shortened keeps its entrance and exit on what was left, which joining puts back in place.
    if a.end_us() != b.start_us
        || (a.anim_out.is_some() && a.anim_out != b.anim_out)
        || (b.anim_in.is_some() && b.anim_in != a.anim_in)
        || b.transition_in.is_some()
        || faded(a, true)
        || faded(b, false)
        || a.anim_loop.map(|looped| looped.later(a.duration_us)) != b.anim_loop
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
        let ClipContent::Text { text: rest, words: later, .. } = b.content else { unreachable!() };
        if let ClipContent::Text { text, words, .. } = &mut a.content {
            words.extend(later.into_iter().map(|w| CaptionWord {
                start_us: w.start_us + offset,
                end_us: w.end_us + offset,
                ..w
            }));
            let parts = [text.trim_matches([' ', '\n']), rest.trim_matches([' ', '\n'])];
            *text = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        }
    } else if let (ClipContent::Media { fade_out_us, .. }, ClipContent::Media { fade_out_us: last, .. }) =
        (&mut a.content, &b.content)
    {
        *fade_out_us = *last;
    }
    a.anim_out = b.anim_out;
    a.duration_us += b.duration_us;
}

/// Whether clip `id` is `of`, or a piece a cut left of it (`parents`).
fn descends(parents: &HashMap<String, String>, id: &str, of: &str) -> bool {
    let mut id = id;
    for _ in 0..=parents.len() {
        if id == of {
            return true;
        }
        match parents.get(id) {
            Some(parent) => id = parent,
            None => return false,
        }
    }
    false
}

/// Joins the clip `id`, put back from the clip `original`, to the pieces of that clip beside it: one that is the clip
/// or descends from it (`parents`), `right`, the piece the cut left after it, or a part this cut put back of it
/// (`from`), unless another kept cut lies between them (`stops`). It takes the settings of such a piece when it plays
/// the same file, and joins it when nothing marks the edge between them; a clip that only looks alike stays apart. Returns where the joined clip is and the ids of the
/// clips it took in.
fn join_around(
    clips: &mut Vec<Clip>,
    id: &str,
    original: &str,
    right: Option<&str>,
    (from, parents, stops): (&HashMap<String, String>, &HashMap<String, String>, &[i64]),
) -> (usize, Vec<String>) {
    let mut at = clips.iter().position(|c| c.id == id).expect("the clip just put back");
    let own = |c: &Clip, before: bool| match from.get(&c.id) {
        Some(other) => other == original,
        None => descends(parents, &c.id, original) || (!before && Some(c.id.as_str()) == right),
    };
    let same_file = |a: &Clip, b: &Clip| match (&a.content, &b.content) {
        (ClipContent::Media { asset_id: x, .. }, ClipContent::Media { asset_id: y, .. }) => x == y,
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    let open = |t: i64| !stops.contains(&t);
    let left = at
        .checked_sub(1)
        .filter(|&l| clips[l].end_us() == clips[at].start_us && open(clips[at].start_us) && own(&clips[l], true));
    let next = (at + 1 < clips.len()
        && clips[at + 1].start_us == clips[at].end_us()
        && open(clips[at].end_us())
        && own(&clips[at + 1], false))
    .then_some(at + 1);
    let like = |n: &usize| same_file(&clips[*n], &clips[at]);
    if let Some(n) = left.filter(like).or(next.filter(like)) {
        let source = clips[n].clone();
        adopt(&source, &mut clips[at]);
    }
    let mut absorbed = Vec::new();
    if let Some(l) = left.filter(|&l| joinable(&clips[l], &clips[at])) {
        let placed = clips.remove(at);
        absorbed.push(placed.id.clone());
        join(&mut clips[l], placed);
        at = l;
    }
    if next.is_some() && at + 1 < clips.len() && joinable(&clips[at], &clips[at + 1]) {
        let after = clips.remove(at + 1);
        absorbed.push(after.id.clone());
        join(&mut clips[at], after);
    }
    (at, absorbed)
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
            assert_eq!(captions.clips.len(), 4, "the caption cut in its middle is two captions");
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

    /// A loop goes on across a cut's edges, so a cut brought back joins into the clip it was, also when the loop was
    /// set on what the cut left.
    #[test]
    fn a_cut_in_a_looping_clip_comes_back_whole() {
        use crate::model::{LoopAnimation, LoopKind};
        let looped = |kind, duration_us| LoopAnimation { kind, duration_us, offset_us: 0 };
        let set = |p: &mut Project, id: &str, l| p.apply(EditCmd::SetLoop { clip_id: id.into(), r#loop: Some(l) });
        let (mut p, music) = talk();
        let clip = p.tracks[0].clips[0].id.clone();
        set(&mut p, &clip, looped(LoopKind::Float, 3 * S)).unwrap();
        let before = p.clone();
        let id = cut(&mut p, &music, 1000, 1500, CutKind::Manual);
        let offsets: Vec<_> = p.tracks[0].clips.iter().map(|c| c.anim_loop.unwrap().offset_us).collect();
        assert_eq!(offsets, [0, 1_500_000]);
        restore(&mut p, &[&id]).unwrap();
        assert_eq!(p, before);

        let (mut p, music) = talk();
        let id = cut(&mut p, &music, 1000, 1500, CutKind::Manual);
        let pieces: Vec<String> = p.tracks[0].clips.iter().map(|c| c.id.clone()).collect();
        let sway = looped(LoopKind::Sway, 2 * S);
        set(&mut p, &pieces[0], sway).unwrap();
        set(&mut p, &pieces[1], LoopAnimation { offset_us: 1_500_000, ..sway }).unwrap();
        restore(&mut p, &[&id]).unwrap();
        assert_eq!(p.tracks[0].clips.len(), 1);
        assert_eq!(p.tracks[0].clips[0].anim_loop, Some(sway));
    }

    /// The main track's file runs, every caption word where it is said, and the video's length.
    type Plays = (Vec<(i64, i64)>, Vec<(i64, i64, String)>, i64);

    /// What plays.
    fn plays(p: &Project) -> Plays {
        let mut runs: Vec<(i64, i64)> = Vec::new();
        for c in &p.tracks[0].clips {
            let ClipContent::Media { source_in_us, .. } = &c.content else { unreachable!() };
            match runs.last_mut() {
                Some((_, end)) if *end == *source_in_us => *end += c.duration_us,
                _ => runs.push((*source_in_us, source_in_us + c.duration_us)),
            }
        }
        let words = p
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .flat_map(|c| match &c.content {
                ClipContent::Text { words, .. } => {
                    words.iter().map(|w| (c.start_us + w.start_us, c.start_us + w.end_us, w.text.clone())).collect()
                }
                _ => Vec::new(),
            })
            .collect();
        (runs, words, p.duration_us())
    }

    /// Cuts side by side come back in either order, or together. Newest first, or together, leaves the project as
    /// undoing both would; oldest first plays the same, with a split left where the two met.
    #[test]
    fn cuts_side_by_side_come_back_in_any_order() {
        let (original, music) = talk();
        let mut p = original.clone();
        let first = cut(&mut p, &music, 1000, 1500, CutKind::Retake);
        let second = cut(&mut p, &music, 500, 1000, CutKind::Filler);
        let both = p.clone();
        for order in [[&second, &first], [&first, &second]] {
            let mut p = both.clone();
            restore(&mut p, &[order[0]]).unwrap();
            assert_eq!(p.speech_cuts.len(), 1);
            restore(&mut p, &[order[1]]).unwrap();
            assert_eq!(plays(&p), plays(&original), "restored {order:?}");
            if order[0] == &second {
                assert_eq!(p, original);
            }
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

    /// A split made before the cut stays where it was, with each side's own settings; captions made after the cut
    /// move with the picture when it comes back; a title the cut shortened gets its whole length back.
    #[test]
    fn a_cut_comes_back_around_splits_titles_and_captions_made_since() {
        let (mut p, music) = talk();
        let main = p.tracks[0].clips[0].id.clone();
        p.apply(
            serde_json::from_value(serde_json::json!({"type": "splitClip", "clipId": main, "atUs": 5_000_000}))
                .unwrap(),
        )
        .unwrap();
        let second = p.tracks[0].clips[1].id.clone();
        p.apply(
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": second, "volume": 0.5})).unwrap(),
        )
        .unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        p.apply(EditCmd::AddText { start_us: 4_200_000, text: "Long title".into(), style: style.clone() }).unwrap();
        let before = p.clone();
        let id = cut(&mut p, &music, 4600, 5400, CutKind::Pause);
        let later = vec![crate::edit::CaptionSegment {
            start_us: 8_000_000,
            end_us: 8_500_000,
            text: "later".into(),
            words: vec![],
        }];
        let add = EditCmd::AddCaptions {
            segments: later,
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        };
        p.apply(add).unwrap();
        restore(&mut p, &[&id]).unwrap();
        let spans: Vec<_> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { volume, .. } => (c.start_us, c.end_us(), *volume),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(spans, [(0, 5_000_000, 1.0), (5_000_000, 10_000_000, 0.5)], "the split and its volumes stay");
        let texts = |p: &Project, text: &str| -> Vec<(i64, i64)> {
            p.tracks
                .iter()
                .flat_map(|t| &t.clips)
                .filter(|c| matches!(&c.content, ClipContent::Text { text: t, .. } if t == text))
                .map(|c| (c.start_us, c.end_us()))
                .collect()
        };
        assert_eq!(texts(&p, "Long title"), texts(&before, "Long title"), "the title is whole again");
        assert_eq!(texts(&p, "later"), [(8_800_000, 9_300_000)], "captions made since moved with the picture");
    }

    /// A cut that starts at a split keeps the split and each side's settings; one whose title reached before what was
    /// later trimmed from the start comes back from 0; one that emptied the timeline but for music comes back at 0.
    #[test]
    fn a_cut_at_a_split_at_the_start_or_alone_still_fits() {
        let edit = |p: &mut Project, json: serde_json::Value| p.apply(serde_json::from_value(json).unwrap()).unwrap();
        let (mut p, music) = talk();
        let main = p.tracks[0].clips[0].id.clone();
        edit(&mut p, serde_json::json!({"type": "splitClip", "clipId": main, "atUs": 5_000_000}));
        let second = p.tracks[0].clips[1].id.clone();
        edit(&mut p, serde_json::json!({"type": "updateClip", "clipId": second, "volume": 0.5}));
        let id = cut(&mut p, &music, 5000, 6000, CutKind::Pause);
        restore(&mut p, &[&id]).unwrap();
        let volumes: Vec<_> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { volume, .. } => (c.start_us, *volume),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(volumes, [(0, 1.0), (5_000_000, 0.5)]);

        // With the same settings on both sides the split stays too.
        let (mut p, music) = talk();
        let main = p.tracks[0].clips[0].id.clone();
        edit(&mut p, serde_json::json!({"type": "splitClip", "clipId": main, "atUs": 5_000_000}));
        let split = p.clone();
        let id = cut(&mut p, &music, 5000, 6000, CutKind::Pause);
        restore(&mut p, &[&id]).unwrap();
        assert_eq!(p, split);

        // The clip before the cut playing another file since: the cut comes back with the piece after it.
        let (mut p, music) = talk();
        let id = cut(&mut p, &music, 1000, 1500, CutKind::Pause);
        let left = p.tracks[0].clips[0].id.clone();
        edit(&mut p, serde_json::json!({"type": "replaceClip", "clipId": left, "assetId": "b"}));
        restore(&mut p, &[&id]).unwrap();
        let files: Vec<_> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { asset_id, source_in_us, .. } => (asset_id.as_str(), *source_in_us),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(files[1..], [("v", 1_000_000)], "the restored part plays its own file, joined to the rest");

        // A pause cut in the middle whose video was deleted around it since does not come back at the start.
        let (mut p, music) = talk();
        cut(&mut p, &music, 1000, 1500, CutKind::Pause);
        let main: Vec<String> = p.tracks[0].clips.iter().map(|c| c.id.clone()).collect();
        p.apply(EditCmd::DeleteClips { clip_ids: main }).unwrap();
        assert_eq!(p.locate_speech_cut(&p.speech_cuts[0]), None);

        // The title [1.2, 4.2) keeps its longer side after a cut at 1.5-1.8; 1.3 s trimmed from the start later.
        let (mut p, music) = talk();
        let id = cut(&mut p, &music, 1500, 1800, CutKind::Manual);
        let main = p.tracks[0].clips[0].clone();
        edit(
            &mut p,
            serde_json::json!({"type": "trimClip", "clipId": main.id, "startUs": 0,
            "durationUs": main.duration_us - 1_300_000, "sourceInUs": 1_300_000}),
        );
        restore(&mut p, &[&id]).unwrap();
        assert!(p.tracks.iter().flat_map(|t| &t.clips).all(|c| c.start_us >= 0));

        let mut p = Project::new("alone");
        p.apply(EditCmd::AddAssets { assets: vec![asset("v", AssetKind::Video, 4), asset("m", AssetKind::Audio, 20)] })
            .unwrap();
        p.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        let music = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id.clone();
        let before = p.clone();
        let id = cut(&mut p, &music, 0, 4000, CutKind::Manual);
        assert!(p.tracks[0].clips.is_empty());
        assert_eq!(p.locate_speech_cut(&p.speech_cuts[0]), Some(0));
        restore(&mut p, &[&id]).unwrap();
        assert_eq!(p, before);
    }

    /// The same pause cut in two copies of a take comes back in the copy it was cut from.
    #[test]
    fn a_cut_in_one_copy_of_a_take_comes_back_there() {
        let mut p = Project::new("copies");
        p.apply(EditCmd::AddAssets { assets: vec![asset("v", AssetKind::Video, 4)] }).unwrap();
        for _ in 0..2 {
            p.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        }
        let cuts = vec![
            SpeechCutRange { start_us: 1_000_000, end_us: 2_000_000, kind: CutKind::Pause },
            SpeechCutRange { start_us: 5_000_000, end_us: 6_000_000, kind: CutKind::Pause },
        ];
        p.apply(EditCmd::CutSpeech { cuts, keep_track_ids: vec![] }).unwrap();
        let places: Vec<_> = p.speech_cuts.iter().map(|c| p.locate_speech_cut(c)).collect();
        assert_eq!(places, [Some(1_000_000), Some(4_000_000)]);
        let second = p.speech_cuts[1].id.clone();
        restore(&mut p, &[&second]).unwrap();
        let sources: Vec<_> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { source_in_us, .. } => (c.start_us, *source_in_us),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(sources, [(0, 0), (1_000_000, 2_000_000), (3_000_000, 0)], "the first copy keeps its cut");
        assert_eq!(p.tracks[0].clips[2].duration_us, 4_000_000);

        // Cut again, the second copy split just before its cut and the first copy deleted: the first copy's cut has
        // nowhere to come back, the second's still does.
        p.apply(EditCmd::RestoreSpeechCuts { ids: p.speech_cuts.iter().map(|c| c.id.clone()).collect() }).unwrap();
        let cuts = vec![
            SpeechCutRange { start_us: 1_000_000, end_us: 2_000_000, kind: CutKind::Pause },
            SpeechCutRange { start_us: 5_000_000, end_us: 6_000_000, kind: CutKind::Pause },
        ];
        p.apply(EditCmd::CutSpeech { cuts, keep_track_ids: vec![] }).unwrap();
        let before_cut = p.tracks[0].clips[2].id.clone();
        let split = serde_json::json!({"type": "splitClip", "clipId": before_cut, "atUs": 3_500_000});
        p.apply(serde_json::from_value(split).unwrap()).unwrap();
        let first: Vec<String> = p.tracks[0].clips[..2].iter().map(|c| c.id.clone()).collect();
        p.apply(EditCmd::DeleteClips { clip_ids: first }).unwrap();
        let places: Vec<_> = p.speech_cuts.iter().map(|c| p.locate_speech_cut(c)).collect();
        assert_eq!(places, [None, Some(1_000_000)]);
    }

    /// Pauses sped up split the clips a kept cut lies after, also one a later cut split before, and the cut still comes
    /// back where the clip's end plays now.
    #[test]
    fn a_cut_comes_back_after_pauses_before_it_were_sped_up() {
        let (mut p, music) = talk();
        let end = cut(&mut p, &music, 9000, 10000, CutKind::Retake);
        cut(&mut p, &music, 4000, 5000, CutKind::Filler);
        let speed = |p: &mut Project, from_ms: i64, to_ms: i64| {
            let ranges = vec![TimeRange { start_us: from_ms * 1000, end_us: to_ms * 1000 }];
            p.apply(EditCmd::SpeedUpRanges { ranges, speed: 4.0, keep_track_ids: Some(vec![music.clone()]) }).unwrap();
        };
        speed(&mut p, 6000, 7000);
        speed(&mut p, 1000, 1500);
        let at = p.tracks[0].clips.last().unwrap().end_us();
        assert_eq!(
            p.speech_cuts.iter().map(|c| p.locate_speech_cut(c)).collect::<Vec<_>>(),
            [Some(at), Some(3_625_000)]
        );
        restore(&mut p, &[&end]).unwrap();
        assert_eq!(p.tracks[0].clips.last().unwrap().end_us(), at + 1_000_000);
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

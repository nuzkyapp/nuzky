//! What a recap shows of a cut: the recording before it, what went on its timeline, and the words, retakes and
//! pauses removed, counted the way the run summary counts them.

use anyhow::Result;
use nuzky_engine::{
    Project,
    edit::{EditCmd, Editor, MAIN_TRACK},
    model::{Asset, AssetKind, ClipContent},
    recap::{Recap, RecapCut, RecapTotals, RecapWord},
};
use nuzky_session::{summary, transcripts::TranscriptStore};

use crate::transcript::{self, Derived};

/// The recording as imported: every video the main track plays now or played in a kept version (`kept`, in the
/// order they first appear), whole, one after another, with the project's word corrections. A video that left the
/// main track for another one is footage over the recording, not a take that was cut.
pub fn raw_import(project: &Project, kept: &[Asset]) -> Result<Project> {
    let mut raw = Project::new(&project.name);
    raw.canvas = project.canvas.clone();
    raw.word_corrections = project.word_corrections.clone();
    let mut editor = Editor::new(raw);
    let on = |main: bool| {
        project.tracks.iter().filter(move |t| (t.id == MAIN_TRACK) == main).flat_map(|t| &t.clips).filter_map(|c| {
            match &c.content {
                ClipContent::Media { asset_id, .. } => project.asset(asset_id),
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => None,
            }
        })
    };
    let elsewhere = |asset: &&Asset| !on(true).any(|a| a.id == asset.id) && on(false).any(|a| a.id == asset.id);
    let mut assets: Vec<Asset> = Vec::new();
    for asset in kept.iter().filter(|a| !elsewhere(a)).chain(on(true)).filter(|a| a.kind == AssetKind::Video) {
        if !assets.iter().any(|a| a.id == asset.id) {
            let mut asset = project.asset(&asset.id).unwrap_or(asset).clone();
            if asset.part.is_some() {
                let (start_us, end_us) = imported_span(project, &asset);
                asset.part = Some(nuzky_engine::model::Part { start_us, end_us });
            }
            assets.push(asset);
        }
    }
    let mut cmds = vec![EditCmd::AddAssets { assets: assets.clone() }];
    cmds.extend(assets.into_iter().map(|a| EditCmd::AddClip {
        asset_id: a.id,
        start_us: None,
        track_id: Some(MAIN_TRACK.into()),
    }));
    editor.apply_batch(cmds, None)?;
    Ok(editor.project)
}

/// The stretch of the asset's file that was imported: a YouTube video's part, with the footage around it the user
/// revealed by extending a clip, while the rest stays hidden; the whole file for anything else.
pub(crate) fn imported_span(project: &Project, asset: &Asset) -> (i64, i64) {
    let Some(part) = asset.part else { return (0, asset.duration_us) };
    let (mut start, mut end) = (part.start_us, part.end_us);
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        if let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content
            && *asset_id == asset.id
        {
            start = start.min(*source_in_us).max(0);
            end = end
                .max(*source_in_us + (clip.duration_us as f64 * *speed as f64).round() as i64)
                .min(asset.duration_us);
        }
    }
    (start, end)
}

/// Missing transcripts only matter for files whose main-track picture is cut.
pub fn untranscribed(before: &Project, cuts: &[RecapCut], derived: &Derived) -> Vec<String> {
    derived
        .untranscribed
        .iter()
        .filter(|id| {
            before.tracks.iter().filter(|t| t.id == MAIN_TRACK).flat_map(|t| &t.clips).any(|clip| {
                matches!(&clip.content, ClipContent::Media { asset_id, .. } if asset_id == *id)
                    && cuts.iter().any(|cut| cut.start_us < clip.end_us() && cut.end_us > clip.start_us)
            })
        })
        .cloned()
        .collect()
}

/// The recap of the cut from `before` to `after`, and the files it touches that have no transcript.
pub fn recap(before: Project, after: Project, transcripts: &TranscriptStore) -> Result<(Recap, Vec<String>)> {
    let derived = transcript::derive(&main_track(&before), transcripts)?;
    let recap = build(before, after, &derived);
    let missing = untranscribed(&recap.before, &recap.cuts, &derived);
    Ok((recap, missing))
}

/// Only the main track, heard whatever its volume, so the words counted are those of the cut recording and
/// never an overlay's, and a muted take keeps its own.
fn main_track(project: &Project) -> Project {
    let mut main = project.clone();
    main.tracks.retain(|t| t.id == MAIN_TRACK);
    for track in &mut main.tracks {
        track.muted = false;
        for clip in &mut track.clips {
            if let ClipContent::Media { volume, .. } = &mut clip.content {
                *volume = 1.0;
            }
        }
    }
    main
}

fn build(before: Project, after: Project, derived: &Derived) -> Recap {
    let change = summary::cut(&before, &after);
    let mut ranges = Vec::new();
    for clip in before.tracks.iter().filter(|t| t.id == MAIN_TRACK).flat_map(|t| &t.clips).filter(|c| !c.is_freeze()) {
        let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
        let Some(retime) = nuzky_engine::retime::Retime::of(clip) else { continue };
        let gone = change.gone_assets.contains(asset_id);
        let whole = [(0, before.asset(asset_id).map_or(0, |a| a.duration_us))];
        let passages =
            if gone { whole.as_slice() } else { change.passages.get(asset_id).map_or(&[][..], Vec::as_slice) };
        for &(a, b) in passages {
            let map = |t: i64| {
                (clip.start_us + retime.offset_of(t as f64).round() as i64).clamp(clip.start_us, clip.end_us())
            };
            // Played backwards, a passage's end comes first.
            let (a, b) = (map(a).min(map(b)), map(a).max(map(b)));
            if a < b {
                ranges.push((a, b));
            }
        }
    }
    ranges.sort();
    let mut cuts: Vec<RecapCut> = Vec::new();
    for (start_us, end_us) in ranges {
        match cuts.last_mut() {
            Some(last) if start_us <= last.end_us => last.end_us = last.end_us.max(end_us),
            _ => cuts.push(RecapCut { start_us, end_us, words: 0, retakes: 0 }),
        }
    }
    let transcribed = untranscribed(&before, &cuts, derived).is_empty();
    let mut recap =
        Recap { before, after, cuts, words: Vec::new(), transcribed, swish: None, whoosh: None, land: None };
    if !transcribed {
        return recap;
    }
    let owner = |i: usize| {
        let w = &derived.words[i];
        let mid = w.start_us + (w.end_us - w.start_us) / 2;
        recap.cuts.iter().position(|c| mid >= c.start_us && mid < c.end_us)
    };
    let owners: Vec<_> = (0..derived.words.len()).map(owner).collect();
    recap.words = derived
        .words
        .iter()
        .zip(&owners)
        .map(|(w, cut)| RecapWord {
            start_us: w.start_us,
            end_us: w.end_us,
            text: w.text.clone(),
            removed: cut.is_some(),
        })
        .collect();
    for cut in owners.iter().flatten() {
        recap.cuts[*cut].words += 1;
    }
    let retakes = nuzky_analysis::retakes(&derived.words, &derived.languages);
    // A take dropped whole is one retake, however many attempts at sentences it held.
    let gone = |i: usize| change.gone_assets.contains(&derived.words[i].asset_id);
    let removed = |from: usize, to: usize| !gone(from) && owners[from..=to].iter().all(Option::is_some);
    let mut attempts = std::collections::HashSet::new();
    for group in retakes.groups {
        if group.sentences.iter().any(|a| owners[a.from..=a.to].iter().any(Option::is_none)) {
            for a in group.sentences.iter().filter(|a| removed(a.from, a.to)) {
                attempts.insert((a.from, a.to));
            }
        }
    }
    for a in retakes.unfinished.iter().filter(|a| removed(a.from, a.to)) {
        attempts.insert((a.from, a.to));
    }
    for (from, _) in attempts {
        recap.cuts[owners[from].unwrap()].retakes += 1;
    }
    for asset in &change.gone_assets {
        if derived.sources.get(asset).is_some_and(|words| !words.is_empty())
            && let Some(clip) = recap
                .before
                .tracks
                .iter()
                .filter(|t| t.id == MAIN_TRACK)
                .flat_map(|t| &t.clips)
                .find(|c| matches!(&c.content, ClipContent::Media { asset_id, .. } if asset_id == asset))
            && let Some(cut) = recap.cuts.iter_mut().find(|c| clip.start_us >= c.start_us && clip.start_us < c.end_us)
        {
            cut.retakes += 1;
        }
    }
    recap
}

pub fn line(totals: &RecapTotals) -> Option<String> {
    let mut parts = Vec::new();
    for (n, noun) in [(totals.words, "word"), (totals.retakes, "retake"), (totals.pauses, "pause")] {
        if let Some(n) = n.filter(|n| *n > 0) {
            parts.push(format!("{n} {noun}{}", if n == 1 { "" } else { "s" }));
        }
    }
    let last = parts.pop()?;
    Some(format!("Removed {}", if parts.is_empty() { last } else { format!("{} and {last}", parts.join(", ")) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::{edit::TimeRange, speech::Word};
    use serde_json::json;
    use std::collections::HashMap;

    fn project(ids: &[&str]) -> Project {
        let mut e = Editor::new(Project::new("Takes"));
        let assets = ids
            .iter()
            .map(|id| {
                serde_json::from_value(json!({
                    "id": id, "name": id, "path": format!("/{id}"), "kind": "video",
                    "durationUs": 10_000_000, "width": 1080, "height": 1920, "fps": 30,
                    "hasAudio": true, "rotation": 0, "mirror": false
                }))
                .unwrap()
            })
            .collect();
        e.apply(EditCmd::AddAssets { assets }, None).unwrap();
        for id in ids {
            e.apply(EditCmd::AddClip { asset_id: (*id).into(), start_us: None, track_id: None }, None).unwrap();
        }
        e.project
    }
    fn words(text: &str) -> Vec<Word> {
        text.split_whitespace()
            .enumerate()
            .map(|(i, text)| Word {
                start_us: i as i64 * 500_000,
                end_us: i as i64 * 500_000 + 200_000,
                text: text.into(),
                probability: 1.0,
            })
            .collect()
    }
    fn derived(p: &Project, words: Vec<Word>) -> Derived {
        Derived::new(p, HashMap::from([("take".into(), words)]), vec![])
    }
    fn delete(p: &Project, ranges: &[(i64, i64)]) -> Project {
        let mut e = Editor::new(p.clone());
        e.apply(
            EditCmd::RippleDeleteRanges {
                ranges: ranges.iter().map(|&(start_us, end_us)| TimeRange { start_us, end_us }).collect(),
                keep_track_ids: None,
            },
            None,
        )
        .unwrap();
        e.project
    }

    #[test]
    fn recap_retakes_follow_the_actual_kept_attempt() {
        let p = project(&["take"]);
        let w = words("Dneska vám ukážu video. Dneska vám ukážu video.");
        let d = derived(&p, w.clone());
        let groups = nuzky_analysis::retakes(&d.words, &d.languages).groups;
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].keep, 1);
        let r = build(p.clone(), delete(&p, &[(2_000_000, 4_000_000)]), &d);
        assert_eq!(r.totals().retakes, Some(1));
        assert_eq!(line(&r.totals()).as_deref(), Some("Removed 4 words and 1 retake"));
        let r = build(p.clone(), delete(&p, &[(0, 4_000_000)]), &derived(&p, w));
        assert_eq!(r.totals().retakes, Some(0));
    }

    #[test]
    fn recap_maps_speed_and_repeated_source_and_merges_touching_cuts() {
        let mut p = project(&["take"]);
        if let ClipContent::Media { source_in_us, speed, .. } = &mut p.tracks[0].clips[0].content {
            *source_in_us = 1_000_000;
            *speed = 2.0;
        }
        p.tracks[0].clips[0].duration_us = 4_000_000;
        let mut repeated = p.tracks[0].clips[0].clone();
        repeated.id = "repeated".into();
        repeated.start_us = 4_000_000;
        p.tracks[0].clips.push(repeated);
        let r = build(p.clone(), delete(&p, &[(0, 1_000_000), (4_000_000, 5_000_000)]), &derived(&p, vec![]));
        assert_eq!(
            r.cuts.iter().map(|c| (c.start_us, c.end_us)).collect::<Vec<_>>(),
            [(0, 1_000_000), (4_000_000, 5_000_000)]
        );
        let gone = build(p.clone(), Project::new("empty"), &derived(&p, vec![]));
        assert_eq!(gone.cuts.len(), 1);
        assert_eq!((gone.cuts[0].start_us, gone.cuts[0].end_us), (0, 8_000_000));
    }
}

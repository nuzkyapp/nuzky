//! Takes: the attempts at a sentence the speaker said more than once, as the recording has them, so the ones transcript
//! cuts took are among them, and choosing which one stays. Choosing brings back the cuts holding the chosen take and
//! cuts the other takes, as one edit, so one Undo takes it back.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::{
    Project,
    edit::{EditCmd, TimeRange},
    model::CutKind,
    speech::{TimelineWord, map_words},
};
use serde::Serialize;

use crate::transcript::{self, CutView, Derived, Tightness};

/// Where the words of a take are now: live on the timeline, numbered as the transcript numbers them, or in a
/// transcript cut, by its place among the words that cut took (`CutView::words`). Both inclusive.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TakePart"))]
#[derive(Clone, Debug, PartialEq, Hash, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Part {
    Live {
        from: usize,
        to: usize,
    },
    #[serde(rename_all = "camelCase")]
    Cut {
        cut_id: String,
        from: usize,
        to: usize,
    },
}

/// One attempt at a sentence said more than once.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Take {
    pub text: String,
    /// Where it starts on the timeline now; for words a cut took, where that cut lies.
    pub at_us: i64,
    /// How long it was said, from its first word to its last.
    pub said_us: i64,
    pub parts: Vec<Part>,
    /// No other take goes on past where it stops.
    pub complete: bool,
    pub fillers: usize,
    pub stutters: usize,
    pub pauses: usize,
}

/// The takes of one sentence, in the order they were said.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeGroup {
    pub takes: Vec<Take>,
    /// The take Remove retakes and pauses keeps, and why in a few words (`nuzky_analysis::best`).
    pub best: usize,
    pub why: String,
    /// The take that stays: the only one on the timeline, while transcript cuts took all the others.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub kept: Option<usize>,
}

/// Where a word of the recording is now.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Live(usize),
    /// The cut, by its place among the held cuts, and the word among those it took.
    Cut(usize, usize),
}

/// The recording's words as they were before its transcript cuts, each with where it is now: the live words, and the
/// words of every cut that can come back where it lies, every later word moved by the length of the cuts before it.
struct Recording {
    words: Vec<TimelineWord>,
    origins: Vec<Origin>,
    cuts: Vec<CutView>,
}

fn recording(project: &Project, derived: &Derived) -> Recording {
    let held = transcript::held_cuts(project, derived);
    // How far each cut, and each word after where it lies, moves once the cuts before it are back.
    let mut before = Vec::with_capacity(held.len());
    let mut moved = 0;
    for (view, _) in &held {
        before.push(moved);
        moved += view.duration_us;
    }
    let shift = |t: i64| {
        held.iter()
            .zip(&before)
            .take_while(|((v, _), _)| v.at_us <= t)
            .last()
            .map_or(0, |((v, _), m)| m + v.duration_us)
    };
    let mut words: Vec<(TimelineWord, Origin)> = derived
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let by = shift(w.start_us);
            (TimelineWord { start_us: w.start_us + by, end_us: w.end_us + by, ..w.clone() }, Origin::Live(i))
        })
        .collect();
    for (c, ((view, said), moved)) in held.iter().zip(&before).enumerate() {
        let at = view.at_us + moved;
        for (k, w) in said.iter().enumerate() {
            let word = TimelineWord {
                start_us: at + w.start_us,
                end_us: at + w.end_us,
                text: w.text.clone(),
                probability: w.probability,
                clip_id: w.clip_id.clone(),
                asset_id: w.asset_id.clone(),
                source_start_us: w.source_start_us,
            };
            words.push((word, Origin::Cut(c, k)));
        }
    }
    // Stable, so the words of a cut keep the order they were said in.
    words.sort_by_key(|(w, _)| w.start_us);
    let (words, origins) = words.into_iter().unzip();
    Recording { words, origins, cuts: held.into_iter().map(|(view, _)| view).collect() }
}

/// The parts of the recording's words `from..=to`, grouped by where they are now.
fn parts(recording: &Recording, from: usize, to: usize) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for &origin in &recording.origins[from..=to] {
        match (parts.last_mut(), origin) {
            (Some(Part::Live { to, .. }), Origin::Live(i)) if *to + 1 == i => *to = i,
            (Some(Part::Cut { cut_id, to, .. }), Origin::Cut(c, k))
                if *cut_id == recording.cuts[c].id && *to + 1 == k =>
            {
                *to = k
            }
            (_, Origin::Live(i)) => parts.push(Part::Live { from: i, to: i }),
            (_, Origin::Cut(c, k)) => parts.push(Part::Cut { cut_id: recording.cuts[c].id.clone(), from: k, to: k }),
        }
    }
    parts
}

fn groups(recording: &Recording, derived: &Derived) -> Vec<(TakeGroup, Vec<[usize; 2]>)> {
    let on_timeline = nuzky_analysis::retakes(&derived.words, &derived.languages).groups;
    nuzky_analysis::retakes(&recording.words, &derived.languages)
        .groups
        .into_iter()
        .map(|group| {
            let takes: Vec<Take> = group
                .sentences
                .iter()
                .map(|a| {
                    let parts = parts(recording, a.from, a.to);
                    let at_us = match &parts[0] {
                        Part::Live { from, .. } => derived.words[*from].start_us,
                        Part::Cut { cut_id, .. } => {
                            recording.cuts.iter().find(|c| c.id == *cut_id).map_or(0, |c| c.at_us)
                        }
                    };
                    Take {
                        text: a.text.clone(),
                        at_us,
                        said_us: a.end_us - a.start_us,
                        parts,
                        complete: a.complete,
                        fillers: a.fillers,
                        stutters: a.stutters,
                        pauses: a.pauses,
                    }
                })
                .collect();
            let live = |t: &Take| t.parts.iter().any(|p| matches!(p, Part::Live { .. }));
            let cut = |t: &Take| t.parts.iter().any(|p| matches!(p, Part::Cut { .. }));
            let kept = takes
                .iter()
                .position(|t| !cut(t))
                .filter(|&k| takes.iter().enumerate().all(|(j, t)| j == k || !live(t)));
            // While two takes or more are on the timeline, Remove retakes and pauses chooses from those it finds there
            // as attempts at the sentence, as the words there read; the best take is the one it keeps.
            let live_spans: Vec<Option<[usize; 2]>> = takes
                .iter()
                .map(|t| {
                    let live = t.parts.iter().filter_map(|p| match p {
                        Part::Live { from, to } => Some([*from, *to]),
                        Part::Cut { .. } => None,
                    });
                    live.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
                })
                .collect();
            let count = live_spans.iter().flatten().count();
            let (mut best, mut why) = (group.keep, group.why);
            if count >= 2
                && let Some(live) =
                    on_timeline.iter().find(|g| g.sentences.iter().all(|a| live_spans.contains(&Some([a.from, a.to]))))
                && let Some(k) = live_spans
                    .iter()
                    .position(|w| *w == Some([live.sentences[live.keep].from, live.sentences[live.keep].to]))
            {
                (best, why) = (k, live.why.clone());
            }
            let spans = group.sentences.iter().map(|a| [a.from, a.to]).collect();
            (TakeGroup { takes, best, why, kept }, spans)
        })
        .collect()
}

/// Every sentence said more than once, with its takes: the live ones and those transcript cuts took.
pub fn takes(project: &Project, derived: &Derived) -> Vec<TakeGroup> {
    groups(&recording(project, derived), derived).into_iter().map(|(group, _)| group).collect()
}

/// What a choice is asked against: the transcript key and the takes as listed, so an index into takes that changed
/// since, such as when a file only a cut holds is removed, is refused.
pub fn takes_key(project: &Project, derived: &Derived, groups: &[TakeGroup]) -> String {
    let mut hash = DefaultHasher::new();
    groups.hash(&mut hash);
    format!("{}/{:016x}", transcript::word_key(project, &derived.words), hash.finish())
}

/// Choosing take `take` of group `group`.
pub struct Choice {
    /// Bringing back the cuts that hold the take, then cutting the other takes: one undo step.
    pub edits: Vec<EditCmd>,
    pub restored_us: i64,
    pub removed_us: i64,
    /// Where the chosen take starts once chosen.
    pub start_us: i64,
    pub preview: Project,
}

/// Keeps take `take` of group `group`, both as listed under `key` (`takes_key`), and cuts the others at `tightness`, as Remove retakes and pauses would have with
/// that take chosen. What comes back with the take, such as another take or a filler word the same cut took, is cut
/// again with the kind it had; the hesitations that come back are cut and, with `shorten_pauses`, the pauses shortened.
pub fn choose(
    project: &Project,
    derived: &Derived,
    cache_dir: &Path,
    key: &str,
    (group, take): (usize, usize),
    tightness: Tightness,
    shorten_pauses: bool,
) -> Result<Choice> {
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe all heard assets before cutting");
    let before = recording(project, derived);
    let found = groups(&before, derived);
    let listed: Vec<TakeGroup> = found.iter().map(|(group, _)| group.clone()).collect();
    ensure!(
        takes_key(project, derived, &listed) == key,
        "INVALID_TAKE: the takes changed since they were read; read them again"
    );
    let (chosen, spans) = found.get(group).context("INVALID_TAKE: no such group of takes")?;
    let &[from, to] = spans.get(take).context("INVALID_TAKE: no such take")?;
    let restore: Vec<usize> = {
        let holding: Vec<usize> = before.origins[from..=to]
            .iter()
            .filter_map(|o| match o {
                Origin::Cut(c, _) => Some(*c),
                Origin::Live(_) => None,
            })
            .collect();
        // Cuts lying at one place were made one after another, and one made later can name the other's edge; they come
        // back together, so each finds its place, and what is not the chosen take goes again below.
        let places: Vec<i64> = holding.iter().map(|&c| before.cuts[c].at_us).collect();
        (0..before.cuts.len()).filter(|&c| holding.contains(&c) || places.contains(&before.cuts[c].at_us)).collect()
    };
    ensure!(chosen.kept != Some(take), "TAKE_KEPT: this take is the one that stays already");
    let mut restored = project.clone();
    if !restore.is_empty() {
        let ids = restore.iter().map(|&c| before.cuts[c].id.clone()).collect();
        let outcome = restored.apply(EditCmd::RestoreSpeechCuts { ids })?;
        ensure!(
            outcome.skipped.is_empty(),
            "The video around this take was cut away or moved, so it cannot come back. Use Undo instead."
        );
    }
    let derived_after = Derived {
        words: map_words(&restored, &derived.sources),
        sources: derived.sources.clone(),
        untranscribed: derived.untranscribed.clone(),
        originals: derived.originals.clone(),
        languages: derived.languages.clone(),
    };
    let after = recording(&restored, &derived_after);
    let identity = |w: &TimelineWord| (w.asset_id.clone(), w.source_start_us, w.text.clone());
    ensure!(
        before.words.iter().map(identity).eq(after.words.iter().map(identity)),
        "SPEECH_CHANGED: the takes read differently once the cut came back; check the transcript and try again"
    );
    let live = |v: usize| match after.origins[v] {
        Origin::Live(i) => Some(i),
        Origin::Cut(..) => None,
    };
    // The other takes go as retakes; what came back with the chosen take goes again as what its cut was.
    let mut kinds: Vec<Option<CutKind>> = vec![None; derived_after.words.len()];
    for &[a, b] in spans.iter().enumerate().filter(|&(k, _)| k != take).map(|(_, span)| span) {
        for i in (a..=b).filter_map(live) {
            kinds[i] = Some(CutKind::Retake);
        }
    }
    let mut back: Vec<usize> = Vec::new();
    for (v, origin) in before.origins.iter().enumerate() {
        if let (Origin::Cut(c, _), Some(i)) = (origin, live(v))
            && restore.contains(c)
        {
            back.push(i);
            if !(from..=to).contains(&v) && kinds[i].is_none() {
                kinds[i] = Some(before.cuts[*c].kind);
            }
        }
    }
    let delete = runs(kinds.iter().enumerate().filter(|(_, k)| k.is_some()).map(|(i, _)| i));
    // Between the words around what came back, its silence was cut too.
    let words = &derived_after.words;
    let regions: Vec<TimeRange> = runs(back.iter().copied())
        .into_iter()
        .map(|[a, b]| TimeRange {
            start_us: a.checked_sub(1).map_or(0, |p| words[p].end_us),
            end_us: words.get(b + 1).map_or(i64::MAX, |n| n.start_us),
        })
        .collect();
    let inside = |r: &TimeRange| regions.iter().any(|g| g.start_us <= r.start_us && r.end_us <= g.end_us);
    let hesitations: Vec<_> = transcript::hesitations(&restored, &derived_after, cache_dir)
        .into_iter()
        .filter(|h| inside(&TimeRange { start_us: h.start_us, end_us: h.end_us }))
        .collect();
    let gone: Vec<TimeRange> =
        delete.iter().map(|&[a, b]| TimeRange { start_us: words[a].start_us, end_us: words[b].end_us }).collect();
    let ranges: Vec<TimeRange> =
        transcript::tight_ranges(&restored, &derived_after, Some(&delete), tightness, shorten_pauses, &hesitations)?
            .into_iter()
            .filter(|r| inside(r) || gone.iter().any(|g| r.start_us < g.end_us && g.start_us < r.end_us))
            .collect();
    let restored_us = restore.iter().map(|&c| before.cuts[c].duration_us).sum();
    let mut edits: Vec<EditCmd> = Vec::new();
    if !restore.is_empty() {
        edits.push(EditCmd::RestoreSpeechCuts { ids: restore.iter().map(|&c| before.cuts[c].id.clone()).collect() });
    }
    let first = live(from).context("SPEECH_CHANGED: the chosen take is not on the timeline once its cuts came back")?;
    if ranges.is_empty() {
        if edits.is_empty() {
            bail!("TAKE_KEPT: the other takes are cut already");
        }
        let start_us = words[first].start_us;
        return Ok(Choice { edits, restored_us, removed_us: 0, start_us, preview: restored });
    }
    let cuts = transcript::cut_kinds(&derived_after, ranges, &hesitations, &kinds);
    let plan = transcript::plan_speech_cut(&restored, &derived_after, cuts)?;
    let new = |id: &str| !restored.speech_cuts.iter().any(|old| old.id == id);
    let removed_us = plan.preview.speech_cuts.iter().filter(|c| new(&c.id)).map(|c| c.duration_us).sum();
    let gone_before = kinds[..first].iter().filter(|k| k.is_some()).count();
    let start_us = plan
        .words
        .get(first - gone_before)
        .filter(|w| identity(w) == identity(&words[first]))
        .or_else(|| plan.words.iter().find(|w| identity(w) == identity(&words[first])))
        .map_or(plan.ranges[0].start_us, |w| w.start_us);
    edits.push(plan.edit);
    Ok(Choice { edits, restored_us, removed_us, start_us, preview: plan.preview })
}

/// Inclusive runs of consecutive numbers, in order.
fn runs(numbers: impl Iterator<Item = usize>) -> Vec<[usize; 2]> {
    let mut sorted: Vec<usize> = numbers.collect::<HashSet<_>>().into_iter().collect();
    sorted.sort_unstable();
    let mut out: Vec<[usize; 2]> = Vec::new();
    for n in sorted {
        match out.last_mut() {
            Some(run) if run[1] + 1 == n => run[1] = n,
            _ => out.push([n, n]),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use nuzky_engine::model::{Asset, AssetKind};
    use nuzky_engine::speech::Word;

    use super::*;

    /// A talk said as "Kamera musí stát." "Kamera musí stát pevně na stativu." "Celé to zabere deset minut.": words of
    /// 0.3 s, 0.1 s apart, sentences 0.9 s apart.
    fn talk() -> (Project, HashMap<String, Vec<Word>>) {
        said(&["Kamera musí stát.", "Kamera musí stát pevně na stativu.", "Celé to zabere deset minut."])
    }

    /// `sentences` said one after another, as `talk` says them.
    fn said(sentences: &[&str]) -> (Project, HashMap<String, Vec<Word>>) {
        let mut project = Project::new("takes");
        let asset = Asset {
            id: "talk".into(),
            name: "talk".into(),
            path: std::env::temp_dir().join("takes-talk.mov").to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 12_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        };
        project.apply(EditCmd::AddAssets { assets: vec![asset] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "talk".into(), start_us: None, track_id: None }).unwrap();
        let mut words = Vec::new();
        let mut t = 500_000;
        for sentence in sentences {
            for text in sentence.split(' ') {
                words.push(Word { start_us: t, end_us: t + 300_000, text: text.into(), probability: 0.9 });
                t += 400_000;
            }
            t += 800_000;
        }
        (project, HashMap::from([("talk".into(), words)]))
    }

    fn derive(project: &Project, sources: &HashMap<String, Vec<Word>>) -> Derived {
        Derived::new(project, sources.clone(), Vec::new())
    }

    fn texts(derived: &Derived) -> String {
        derived.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    const NOWHERE: &str = "/nonexistent-takes-cache";

    fn key(project: &Project, derived: &Derived) -> String {
        takes_key(project, derived, &takes(project, derived))
    }

    /// Deletes the words `from..=to` as Delete in the Transcript panel does.
    fn delete(project: &mut Project, sources: &HashMap<String, Vec<Word>>, from: usize, to: usize) {
        let derived = derive(project, sources);
        let tightness = transcript::cut_level(3).unwrap();
        let ranges = transcript::tight_ranges(project, &derived, Some(&[[from, to]]), tightness, false, &[]).unwrap();
        let plan =
            transcript::plan_speech_cut(project, &derived, transcript::cut_kinds(&derived, ranges, &[], &[])).unwrap();
        project.apply(plan.edit).unwrap();
    }

    fn apply(project: &Project, edits: Vec<EditCmd>) -> Project {
        let mut done = project.clone();
        for edit in edits {
            done.apply(edit).unwrap();
        }
        done
    }

    /// Two takes deleted one after the other at the start lie at one place: they read in the order they were said, and
    /// the later one can be kept, which brings both back and cuts the first again.
    #[test]
    fn takes_deleted_one_after_another_at_one_place_read_in_order_and_come_back() {
        let (mut project, sources) = talk();
        delete(&mut project, &sources, 3, 8);
        delete(&mut project, &sources, 0, 2);
        let derived = derive(&project, &sources);
        assert_eq!(texts(&derived), "Celé to zabere deset minut.");
        let views = transcript::cut_views(&project, &derived);
        assert_eq!(views.iter().map(|v| v.words.len()).collect::<Vec<_>>(), [3, 6], "{views:#?}");
        let found = takes(&project, &derived);
        assert_eq!((found.len(), found[0].kept), (1, None), "{found:#?}");
        let tightness = transcript::cut_level(3).unwrap();
        let choice =
            choose(&project, &derived, Path::new(NOWHERE), &key(&project, &derived), (0, 1), tightness, true).unwrap();
        let whole = apply(&project, choice.edits);
        let derived = derive(&whole, &sources);
        assert_eq!(texts(&derived), "Kamera musí stát pevně na stativu. Celé to zabere deset minut.");
        let found = takes(&whole, &derived);
        assert_eq!(found[0].kept, Some(1), "{found:#?}");
    }

    /// Each of `files` as a video of its own, its sentences said as `talk` says them from 50 ms in, ending 50 ms after its
    /// last word, one clip after another on the timeline.
    fn files(files: &[&[&str]]) -> (Project, HashMap<String, Vec<Word>>) {
        let mut project = Project::new("takes");
        let mut sources = HashMap::new();
        for (n, sentences) in files.iter().enumerate() {
            let mut words = Vec::new();
            let mut t = 50_000;
            for sentence in *sentences {
                for text in sentence.split(' ') {
                    words.push(Word { start_us: t, end_us: t + 300_000, text: text.into(), probability: 0.9 });
                    t += 400_000;
                }
                t += 800_000;
            }
            let id = format!("take{n}");
            let asset = Asset {
                id: id.clone(),
                name: id.clone(),
                path: std::env::temp_dir().join(format!("takes-{id}.mov")).to_string_lossy().into(),
                kind: AssetKind::Video,
                duration_us: words.last().map_or(0, |w: &Word| w.end_us) + 50_000,
                width: 1080,
                height: 1920,
                fps: 30.0,
                has_audio: true,
                rotation: 0,
                mirror: false,
                credit: None,
                part: None,
            };
            project.apply(EditCmd::AddAssets { assets: vec![asset] }).unwrap();
            project.apply(EditCmd::AddClip { asset_id: id.clone(), start_us: None, track_id: None }).unwrap();
            sources.insert(id, words);
        }
        (project, sources)
    }

    /// Takes recorded as files of their own and deleted one after the other lie at one place across the files: they
    /// still read in the order they were said, and either can be kept.
    #[test]
    fn takes_in_files_of_their_own_deleted_one_after_another_come_back_in_order() {
        let (mut project, sources) =
            files(&[&["Kamera musí stát."], &["Kamera musí stát pevně na stativu."], &["Celé to zabere deset minut."]]);
        delete(&mut project, &sources, 3, 8);
        delete(&mut project, &sources, 0, 2);
        let derived = derive(&project, &sources);
        assert_eq!(texts(&derived), "Celé to zabere deset minut.");
        let views = transcript::cut_views(&project, &derived);
        assert_eq!(views.iter().map(|v| v.words.len()).collect::<Vec<_>>(), [3, 6], "{views:#?}");
        let tightness = transcript::cut_level(3).unwrap();
        for (take, said) in [(0, "Kamera musí stát."), (1, "Kamera musí stát pevně na stativu.")] {
            let choice =
                choose(&project, &derived, Path::new(NOWHERE), &key(&project, &derived), (0, take), tightness, true)
                    .unwrap();
            let kept = apply(&project, choice.edits);
            assert_eq!(texts(&derive(&kept, &sources)), format!("{said} Celé to zabere deset minut."));
        }
    }

    /// The best take follows the takes Remove retakes and pauses finds on the timeline, also when a take there is only
    /// a word left.
    #[test]
    fn the_best_take_follows_the_takes_left_on_the_timeline() {
        let (mut project, sources) = said(&["Kamera musí stát pevně."; 3]);
        delete(&mut project, &sources, 8, 10);
        let derived = derive(&project, &sources);
        assert_eq!(texts(&derived), "Kamera musí stát pevně. Kamera musí stát pevně. pevně.");
        let live = nuzky_analysis::retakes(&derived.words, &derived.languages);
        assert_eq!(live.groups.len(), 1, "{live:#?}");
        let found = takes(&project, &derived);
        assert_eq!(found[0].best, 1, "{found:#?}");
    }

    /// While both takes are on the timeline, the best one is the one Remove retakes and pauses keeps there: a filler
    /// word deleted by hand no longer counts against its take.
    #[test]
    fn the_best_take_follows_the_timeline_while_both_takes_are_on_it() {
        let (mut project, sources) = said(&["Kamera musí stát pevně.", "Kamera musí, ehm, stát pevně.", "Konec."]);
        let found = takes(&project, &derive(&project, &sources));
        assert_eq!((found[0].best, found[0].why.as_str()), (0, "no filler words or stutters"), "{found:#?}");
        delete(&mut project, &sources, 6, 6);
        let derived = derive(&project, &sources);
        assert_eq!(texts(&derived), "Kamera musí stát pevně. Kamera musí, stát pevně. Konec.");
        let found = takes(&project, &derived);
        let live = nuzky_analysis::retakes(&derived.words, &derived.languages);
        assert_eq!(found[0].best, live.groups[0].keep, "{found:#?}");
        assert_eq!((found[0].best, found[0].why.as_str()), (1, "latest of equal takes"));
    }

    /// Both takes show, the cut one too; choosing the take cut short cuts the whole one, choosing the whole one again
    /// brings it back and cuts the short one, each as one edit, and the take that stays cannot be chosen again.
    #[test]
    fn choosing_a_take_keeps_it_and_cuts_the_others_before_and_after_a_cut() {
        let (project, sources) = talk();
        let tightness = transcript::cut_level(3).unwrap();
        let found = takes(&project, &derive(&project, &sources));
        assert_eq!(found.len(), 1, "{found:#?}");
        let group = &found[0];
        assert_eq!((group.best, group.why.as_str(), group.kept), (1, "only whole take", None));
        assert_eq!(group.takes[0].parts, [Part::Live { from: 0, to: 2 }]);
        assert!(!group.takes[0].complete && group.takes[1].complete);

        let choice = choose(
            &project,
            &derive(&project, &sources),
            Path::new(NOWHERE),
            &key(&project, &derive(&project, &sources)),
            (0, 0),
            tightness,
            true,
        )
        .unwrap();
        assert!(matches!(choice.edits.as_slice(), [EditCmd::CutSpeech { .. }]), "nothing to bring back yet");
        let mut short = project.clone();
        for edit in choice.edits {
            short.apply(edit).unwrap();
        }
        let derived = derive(&short, &sources);
        assert_eq!(texts(&derived), "Kamera musí stát. Celé to zabere deset minut.");
        assert_eq!(choice.start_us, derived.words[0].start_us);
        let found = takes(&short, &derived);
        assert_eq!(found[0].kept, Some(0), "{found:#?}");
        assert!(matches!(&found[0].takes[1].parts[..], [Part::Cut { from: 0, to: 5, .. }]), "{found:#?}");
        assert!(found[0].takes[1].at_us > derived.words[2].end_us);
        assert_eq!(short.speech_cuts.iter().map(|c| c.kind).collect::<Vec<_>>(), [CutKind::Retake]);
        let kept = choose(&short, &derived, Path::new(NOWHERE), &key(&short, &derived), (0, 0), tightness, true)
            .err()
            .unwrap();
        assert!(format!("{kept:#}").starts_with("TAKE_KEPT"), "{kept:#}");

        let choice =
            choose(&short, &derived, Path::new(NOWHERE), &key(&short, &derived), (0, 1), tightness, true).unwrap();
        assert!(
            matches!(choice.edits.as_slice(), [EditCmd::RestoreSpeechCuts { .. }, EditCmd::CutSpeech { .. }]),
            "the whole take comes back and the short one goes, as one edit"
        );
        let mut whole = short.clone();
        for edit in choice.edits {
            whole.apply(edit).unwrap();
        }
        let derived = derive(&whole, &sources);
        assert_eq!(texts(&derived), "Kamera musí stát pevně na stativu. Celé to zabere deset minut.");
        assert_eq!(choice.start_us, derived.words[0].start_us);
        assert_eq!(takes(&whole, &derived)[0].kept, Some(1));
        // As long as the best take kept from the start: the pause that came back with it is shortened again.
        let mut best = project.clone();
        let first = choose(
            &project,
            &derive(&project, &sources),
            Path::new(NOWHERE),
            &key(&project, &derive(&project, &sources)),
            (0, 1),
            tightness,
            true,
        )
        .unwrap();
        for edit in first.edits {
            best.apply(edit).unwrap();
        }
        assert_eq!(whole.duration_us(), best.duration_us());
        assert_eq!(choice.removed_us - choice.restored_us, short.duration_us() - whole.duration_us());
    }
}

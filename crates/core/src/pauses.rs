//! The next cuts Nuzky draws on the timeline before anybody made them: the long pauses of the main track's own sound,
//! found without a transcript, a model or the network, and the captions its words would get. They are only looked at
//! here. Accepting one is a normal edit of the shell's, such as `RippleDeleteRanges` of the ranges below.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use nuzky_analysis::Range;
use nuzky_engine::audio::{PEAKS_PER_SECOND, ensure_pcm, pcm_path, waveform_peaks};
use nuzky_engine::edit::{CaptionPreset, EditCmd, MAIN_TRACK, TransformPatch, caption_presets};
use nuzky_engine::model::{Asset, Clip, ClipContent, Project, Stem, TrackKind};
use nuzky_engine::retime::Retime;
use nuzky_engine::speech::{TimelineWord, is_heard, speaks};
use nuzky_mcp::transcript::{self, Tightness};
use nuzky_session::host::Host;
use serde::Serialize;

use crate::jobs::check_cancelled;
use crate::tiles::TileLook;

/// A pause worth drawing takes at least this much out of the video; shorter ones are breaths.
const WORTH_US: i64 = 400_000;
/// A room whose loudest samples are above this is no silence.
const LOUDEST_ROOM_DB: f32 = -24.0;
/// Silence shorter than this is not remembered, whatever the pause length.
const SHORTEST_US: i64 = 400_000;
/// A sound this short inside a pause is a click or the room, not a word.
const BLIP_US: i64 = 40_000;
/// The time one waveform peak stands for.
const PEAK_US: i64 = 1_000_000 / PEAKS_PER_SECOND as i64;
/// How often the pauses heard so far are looked for again while the sound is still being decoded.
const LISTEN_EVERY: Duration = Duration::from_millis(200);
/// Two clips meet when they are this close, and a cut lies on a pause's edge within a frame of slow footage.
const TOUCH_US: i64 = 42_000;

/// The silences of each file heard so far, by its sound cache, which belongs to the file's path, size and time. Kept
/// until Nuzky quits.
#[derive(Default)]
pub struct Pauses(Mutex<HashMap<PathBuf, Heard>>);

#[derive(Clone, Default)]
struct Heard {
    silences: Arc<Vec<Range>>,
    /// How far the file was listened to; all of it once `whole`.
    until_us: i64,
    whole: bool,
}

/// A pause on the timeline that can be cut, silence only: the pause length of the chosen tightness stays around it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "PauseGhost"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ghost {
    /// Names the silence in its file, the same after other cuts moved it, so a pause the person keeps stays kept.
    pub key: String,
    pub start_us: i64,
    pub end_us: i64,
    /// The clip it lies in, the first one when a cut inside the pause parted it.
    pub clip_id: String,
    /// The timeline is already cut where the pause starts, so trimming its clip from the left up to its end removes it.
    pub split: bool,
}

/// The pauses of the timeline as it is now.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PausesView {
    pub ghosts: Vec<Ghost>,
    /// Every file is listened to, so no more ghosts come.
    pub done: bool,
    /// How far along the main track the sound is heard already.
    pub heard_until_us: i64,
    /// How much shorter the main track is than the whole files it was made from.
    pub shorter_us: i64,
}

/// A caption the timeline's words would get, before anybody made it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionGhost {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

fn main_clips(project: &Project) -> impl Iterator<Item = (&Clip, &str)> {
    let track = project.tracks.iter().find(|t| t.id == MAIN_TRACK);
    track.into_iter().flat_map(|t| &t.clips).filter_map(|clip| match &clip.content {
        ClipContent::Media { asset_id, .. } => Some((clip, asset_id.as_str())),
        _ => None,
    })
}

fn main_heard(project: &Project) -> impl Iterator<Item = (&Clip, &Asset)> {
    let track = project.tracks.iter().find(|t| t.id == MAIN_TRACK);
    main_clips(project)
        .filter(move |(clip, _)| track.is_some_and(|track| is_heard(project, track, clip)))
        .filter_map(|(clip, asset)| Some((clip, project.asset(asset)?)))
}

/// Whether anything but music and effects is heard on another track in the range, which a cut would take out too.
fn spoken_over(project: &Project, range: (i64, i64)) -> bool {
    project.tracks.iter().filter(|t| t.id != MAIN_TRACK && t.kind != TrackKind::Text).any(|track| {
        track
            .clips
            .iter()
            .any(|clip| clip.start_us < range.1 && range.0 < clip.end_us() && is_heard(project, track, clip))
    })
}

impl Pauses {
    /// The files the main track plays speech from that were not listened to yet, each once.
    pub fn unheard(&self, project: &Project, cache: &Path) -> Vec<Asset> {
        let known = self.0.lock().unwrap();
        let mut seen = HashSet::new();
        main_heard(project)
            .filter(|(_, asset)| speaks(asset) && seen.insert(asset.id.as_str()))
            .filter(|(_, asset)| known.get(&pcm_path(cache, asset)).is_none_or(|heard| !heard.whole))
            .map(|(_, asset)| asset.clone())
            .collect()
    }

    /// Listens to the whole file, preparing its sound when it is not yet, and calls `changed` with how far it is each
    /// time more of its silences are known. Those of the part decoded so far are read from its waveform.
    pub fn listen(&self, cache: &Path, asset: &Asset, cancel: &AtomicBool, mut changed: impl FnMut(f32)) -> Result<()> {
        let key = pcm_path(cache, asset);
        let mut looked = Instant::now();
        ensure_pcm(cache, asset, |_| {
            check_cancelled(cancel)?;
            if looked.elapsed() < LISTEN_EVERY {
                return Ok(());
            }
            looked = Instant::now();
            let peaks = waveform_peaks(cache, asset, Stem::Full, 0, usize::MAX).map(|(peaks, _)| peaks);
            let peaks = peaks.unwrap_or_default();
            let until_us = peaks.len() as i64 * PEAK_US;
            let mut known = self.0.lock().unwrap();
            let heard = known.entry(key.clone()).or_default();
            if !heard.whole && until_us > heard.until_us {
                let silences = Arc::new(silences(&peaks, false));
                *heard = Heard { silences, until_us, whole: false };
                drop(known);
                changed((until_us as f64 / asset.duration_us.max(1) as f64).min(1.0) as f32);
            }
            Ok(())
        })?;
        check_cancelled(cancel)?;
        let (peaks, _) = waveform_peaks(cache, asset, Stem::Full, 0, usize::MAX)?;
        let silences = Arc::new(silences(&peaks, true));
        self.0.lock().unwrap().insert(key, Heard { silences, until_us: asset.duration_us, whole: true });
        changed(1.0);
        Ok(())
    }

    pub fn view(&self, project: &Project, cache: &Path, tightness: Tightness) -> PausesView {
        let known = self.0.lock().unwrap().clone();
        let mut ghosts: Vec<Ghost> = Vec::new();
        let (mut done, mut heard_until_us) = (true, 0);
        let mut last_end = None;
        for (clip, asset) in main_heard(project) {
            let cut_before = last_end.is_none_or(|end: i64| (clip.start_us - end).abs() <= TOUCH_US);
            last_end = Some(clip.end_us());
            let Some(map) = Retime::of(clip).filter(|map| !map.reverse()) else { continue };
            let at = |source: i64| clip.start_us + map.offset_of(source as f64).round() as i64;
            let ClipContent::Media { source_in_us, speed, .. } = &clip.content else { continue };
            let source = (*source_in_us, source_in_us + (clip.duration_us as f64 * f64::from(*speed)).round() as i64);
            let heard = known.get(&pcm_path(cache, asset)).cloned().unwrap_or_default();
            if done && heard.whole {
                heard_until_us = clip.end_us();
            } else if done {
                heard_until_us = at(heard.until_us.clamp(source.0, source.1)).clamp(clip.start_us, clip.end_us());
            }
            done &= heard.whole;
            for silence in heard.silences.iter() {
                let Some(cut) = without_margins(*silence, asset.duration_us, tightness) else { continue };
                let (from, to) = (cut.start_us.max(source.0), cut.end_us.min(source.1));
                if from >= to {
                    continue;
                }
                let (start_us, end_us) = (at(from).max(clip.start_us), at(to).min(clip.end_us()));
                let key = format!("{}:{}", asset.id, silence.start_us);
                if let Some(before) = ghosts.last_mut()
                    && before.key == key
                    && (start_us - before.end_us).abs() <= TOUCH_US
                {
                    before.end_us = end_us;
                    continue;
                }
                let split = cut_before && start_us > 0 && (start_us - clip.start_us).abs() <= TOUCH_US;
                ghosts.push(Ghost { key, start_us, end_us, clip_id: clip.id.clone(), split });
            }
        }
        ghosts.retain(|g| g.end_us - g.start_us >= WORTH_US / 2 && !spoken_over(project, (g.start_us, g.end_us)));
        PausesView { ghosts, done, heard_until_us, shorter_us: shorter(project) }
    }
}

/// The silences in a file's waveform: the runs of peaks near the level its room has when nobody speaks. Of a file still
/// being decoded (not `whole`) one that goes on where the peaks end is left out.
fn silences(peaks: &[u8], whole: bool) -> Vec<Range> {
    if peaks.is_empty() {
        return Vec::new();
    }
    let level = |peak: u8| 20.0 * (f32::from(peak).max(0.5) / 255.0).log10();
    let mut sorted = peaks.to_vec();
    sorted.sort_unstable();
    let threshold = (level(sorted[(sorted.len() - 1) / 10]) + 6.0).min(LOUDEST_ROOM_DB);
    let mut runs: Vec<Range> = Vec::new();
    for (i, _) in peaks.iter().enumerate().filter(|(_, peak)| level(**peak) <= threshold) {
        let (start_us, end_us) = (i as i64 * PEAK_US, (i as i64 + 1) * PEAK_US);
        match runs.last_mut() {
            Some(run) if start_us - run.end_us <= BLIP_US => run.end_us = end_us,
            _ => runs.push(Range { start_us, end_us }),
        }
    }
    let end = peaks.len() as i64 * PEAK_US;
    runs.retain(|run| run.end_us - run.start_us >= SHORTEST_US && (whole || run.end_us + BLIP_US < end));
    runs
}

/// What a cut of `silence` takes out, when that is worth one. Silence at the start or the end of the file has a word on
/// one side only, so the other side keeps nothing.
fn without_margins(silence: Range, duration_us: i64, tightness: Tightness) -> Option<Range> {
    let [before_word, after_word] = tightness.margins();
    let half = tightness.pause_us / 2;
    let opens = silence.start_us <= 0;
    let closes = silence.end_us >= duration_us - TOUCH_US;
    let start_us = if opens { silence.start_us } else { silence.start_us + half.max(after_word) };
    let end_us = if closes { silence.end_us } else { silence.end_us - half.max(before_word) };
    (end_us - start_us >= WORTH_US && !(opens && closes)).then_some(Range { start_us, end_us })
}

fn shorter(project: &Project) -> i64 {
    let mut seen = HashSet::new();
    let whole: i64 = main_clips(project)
        .filter(|(_, asset)| seen.insert(*asset))
        .filter_map(|(_, asset)| project.asset(asset))
        .map(|asset| asset.duration_us)
        .sum();
    let end = main_clips(project).map(|(clip, _)| clip.end_us()).max().unwrap_or(0);
    (whole - end).max(0)
}

/// The captions the words of the open project would get, in timeline order; none before its speech is transcribed.
pub fn caption_ghosts(host: &Host) -> Result<Vec<CaptionGhost>> {
    let view = host.session.state()?;
    let derived = transcript::derive(&view.project, &host.transcripts)?;
    if derived.words.is_empty() {
        return Ok(Vec::new());
    }
    let look: CaptionPreset = caption_presets()[0].clone();
    let grouping = crate::speech::grouping(&view.project, None);
    let words = derived.caption_words();
    let (edit, _) = transcript::caption_edit_in(&words, &[], &view.project, look, grouping, None, Default::default())?;
    let (EditCmd::AddCaptions { segments, .. } | EditCmd::ReplaceCaptions { segments, .. }) = edit else {
        return Ok(Vec::new());
    };
    Ok(segments.into_iter().map(|s| CaptionGhost { start_us: s.start_us, end_us: s.end_us, text: s.text }).collect())
}

/// How high the captions of the open project go to keep off faces and text, as `Transform::y`; none for the usual place.
/// It looks at frames of the video, so it takes a second or two.
pub fn caption_place(host: &Host) -> Result<Option<f32>> {
    let view = host.session.state()?;
    let derived = transcript::derive(&view.project, &host.transcripts)?;
    if derived.words.is_empty() {
        return Ok(None);
    }
    let (look, grouping) = (caption_presets()[0].clone(), crate::speech::grouping(&view.project, None));
    let stop = AtomicBool::new(false);
    let (edit, _) = transcript::prepare_captions(&view, &derived, look, grouping, None, &host.cache_dir, &stop)?;
    Ok(match edit {
        EditCmd::AddCaptions { transform, .. } | EditCmd::ReplaceCaptions { transform, .. } => {
            transform.and_then(|place| place.y)
        }
        _ => None,
    })
}

/// How much of a caption nobody made yet shows in the preview.
const GHOST_OPACITY: f32 = 0.7;
/// How long a word that stands in for one nobody transcribed yet is said.
const STAND_IN_US: i64 = 400_000;

/// `text` as words said around `at_us` on the main track, its second one at `at_us`, to show a caption style before the
/// speech is transcribed, with the second one key; none where the main track shows nothing. Near an end of the clip they
/// move inside it, so none is lost.
pub fn stand_in_words(project: &Project, text: &str, at_us: i64) -> (Vec<TimelineWord>, Vec<bool>) {
    let under = |clip: &Clip| clip.start_us <= at_us && at_us < clip.end_us();
    let Some((clip, asset)) = main_clips(project).find(|(clip, _)| under(clip)).or_else(|| main_clips(project).last())
    else {
        return (Vec::new(), Vec::new());
    };
    let all_us = text.split_whitespace().count() as i64 * STAND_IN_US;
    let from = (at_us - STAND_IN_US * 3 / 2).min(clip.end_us() - all_us).max(clip.start_us);
    let edge = |n: usize| (from + n as i64 * STAND_IN_US).clamp(clip.start_us, clip.end_us());
    let words = text.split_whitespace().enumerate().map(|(n, word)| TimelineWord {
        start_us: edge(n),
        end_us: edge(n + 1),
        text: word.into(),
        probability: 1.0,
        clip_id: clip.id.clone(),
        asset_id: asset.into(),
        source_start_us: edge(n),
    });
    let words: Vec<_> = words.filter(|word| word.start_us < word.end_us).collect();
    let keys = (0..words.len()).map(|n| n == 1).collect();
    (words, keys)
}

/// The open project with the captions its words would get in `look`, at the height `y` (`caption_place`), for the preview
/// to draw without an edit: see-through, or `solid` once they are being made. `stand_in` is said where the playhead stands
/// while nothing is transcribed. The project as it is without words.
pub fn with_caption_ghosts(
    host: &Host,
    look: &TileLook,
    y: Option<f32>,
    stand_in: (&str, i64),
    solid: bool,
) -> Result<Project> {
    let mut project = host.session.state()?.project;
    let preset = CaptionPreset {
        name: String::new(),
        style: look.style.clone(),
        anim_in: look.anim_in,
        anim_out: look.anim_out,
    };
    let derived = transcript::derive(&project, &host.transcripts)?;
    let (words, keys) = if derived.words.is_empty() {
        stand_in_words(&project, stand_in.0, stand_in.1)
    } else {
        let energy = nuzky_analysis::prepared_word_energy(&project, &derived.words, &derived.sources, &host.cache_dir)?;
        (derived.caption_words(), nuzky_analysis::key_words(&derived.words, &energy))
    };
    if words.is_empty() {
        return Ok(project);
    }
    let preset = transcript::in_language(preset, transcript::spoken_language(&derived));
    let grouping = crate::speech::grouping(&project, None);
    let place = TransformPatch { y, ..TransformPatch::default() };
    let (edit, _) = transcript::caption_edit_in(&words, &keys, &project, preset, grouping, None, place)?;
    project.apply(edit)?;
    if !solid {
        for clip in project.tracks.iter_mut().filter(|t| t.is_speech_captions()).flat_map(|t| &mut t.clips) {
            if let ClipContent::Text { transform, .. } = &mut clip.content {
                transform.opacity *= GHOST_OPACITY;
            }
        }
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::TimeRange;
    use nuzky_engine::model::AssetKind;

    const S: i64 = 1_000_000;

    /// Speech with silences at 5 to 8 s and 12 to 14 s, listened to.
    fn listened() -> (Project, Pauses, PathBuf) {
        let asset = Asset {
            id: "talk".into(),
            path: std::env::temp_dir().join("nuzky-pauses-talk.mp4").to_string_lossy().into_owned(),
            kind: AssetKind::Video,
            duration_us: 20 * S,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_audio: true,
            ..Asset::default()
        };
        let project = nuzky_session::store::project_from_media("Talk", vec![asset.clone()]).unwrap();
        let cache = std::env::temp_dir();
        let silences = [(5, 8), (12, 14)].map(|(a, b)| Range { start_us: a * S, end_us: b * S }).to_vec().into();
        let pauses = Pauses::default();
        let heard = Heard { silences, until_us: 20 * S, whole: true };
        pauses.0.lock().unwrap().insert(pcm_path(&cache, &asset), heard);
        (project, pauses, cache)
    }

    #[test]
    fn a_ghost_moves_with_the_cuts_before_it_and_goes_once_it_is_cut() {
        let (mut project, pauses, cache) = listened();
        let tightness = Tightness::pauses(500_000);
        let ghosts = |project: &Project| pauses.view(project, &cache, tightness).ghosts;
        let first = ghosts(&project);
        let spans: Vec<_> = first.iter().map(|g| (g.start_us, g.end_us, g.split)).collect();
        assert_eq!(spans, [(5_250_000, 7_750_000, false), (12_250_000, 13_750_000, false)]);

        let clip = first[0].clip_id.clone();
        project.apply(EditCmd::SplitClip { clip_id: clip, at_us: first[0].start_us }).unwrap();
        assert!(ghosts(&project)[0].split, "trim left removes it now");

        let ranges = vec![TimeRange { start_us: first[0].start_us, end_us: first[0].end_us }];
        project.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
        let left = pauses.view(&project, &cache, tightness);
        assert_eq!(left.ghosts.len(), 1);
        assert_eq!((left.ghosts[0].key.as_str(), left.ghosts[0].start_us), (first[1].key.as_str(), 9_750_000));
        assert_eq!(left.shorter_us, 2_500_000);
    }
}

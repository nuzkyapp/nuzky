//! Reels from a long video: an agent proposes moments of the transcript, or Nuzky finds some without one, the user
//! picks some, and each picked one becomes a project of its own beside the source, playing the same media files.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::{Range, SceneParams, scene_cuts_in};
use nuzky_engine::{
    Project,
    edit::{EditCmd, MAIN_TRACK, TimeRange, new_id, stays_in_place},
    effects::source_time,
    model::{AssetKind, ClipContent, MAX_REEL_HOOK_CHARS, ReelCandidate, ReelStatus},
    speech::{TimelineWord, is_heard},
};
use nuzky_session::transcripts::TranscriptStore;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::tools::with_full_paths;
use crate::transcript::{self, Derived, PauseCut};

pub const DEFAULT_MAX_DURATION_US: i64 = 60_000_000;
const WIDTH: u32 = 1080;
const HEIGHT: u32 = 1920;
/// A shot this short that opens a reel, with words said in it before an original cut of the picture, reads as a
/// flash of another shot.
const OPENING_SLIVER_US: i64 = 600_000;
/// A cut to another framing of the same camera, as in an edited podcast, changes the picture by 0.07 to 0.17, below
/// the scene detector's default, while a talking head moves by at most about 0.03 between frames.
const CUT_THRESHOLD: f32 = 0.05;

/// How a reel fills its 9:16 frame from a wider video.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ReelFraming"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Framing {
    /// The middle of the picture fills the frame and its sides are cut off.
    #[default]
    Crop,
    /// The whole picture fits the frame, with a blurred copy of it behind.
    Blur,
}

/// What making a reel also does to it, as the app's Remove retakes and pauses, Generate captions and Suggest zooms do.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ReelFinish"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Finish {
    /// Cut retakes, fillers and hesitations.
    pub clean: bool,
    /// Captions in the creator's style, else Reel, as build_captions makes them without arguments.
    pub captions: bool,
    /// Punch-ins on the sentences said with emphasis.
    pub zooms: bool,
}

/// A moment an agent proposes; the transcript gives the rest of its candidate.
#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReelProposal {
    /// INCLUSIVE word range: from is the first word of a sentence, to the last word of one.
    pub from: usize,
    pub to: usize,
    /// Short, in the video's language, up to 100 characters.
    pub title: String,
    /// Why it works on its own, up to 300 characters.
    pub why: String,
    /// 0 to 1, higher is better.
    pub score: f32,
}

/// A reel project written beside its source.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MadeReel {
    pub id: String,
    pub path: PathBuf,
    pub duration_us: i64,
    /// The steps of `Finish` that could not run, each with why.
    pub skipped: Vec<String>,
    /// The sentence the reel opens with once cleaning cut what was before it.
    #[serde(skip)]
    pub hook: Option<String>,
    /// Font families of the reel's text.
    #[serde(skip)]
    pub fonts: BTreeSet<String>,
}

/// A full stop, question or exclamation mark or an ellipsis, perhaps inside quotes or brackets, or a pause of 600 ms
/// ends a sentence; a comma does not, so a reel never stops halfway through one.
fn ends_sentence(words: &[TimelineWord], i: usize) -> bool {
    transcript::ends_sentence(&words[i].text)
        || words.get(i + 1).is_none_or(|next| next.start_us - words[i].end_us >= transcript::SENTENCE_GAP_US)
}

/// The cut that keeps only the words of `keep` as edit_transcript keep does, with pauses shortened to `pause_us` and
/// `hesitations` cut. The reel is a project of its own, so the locks of the source hold no track back in it.
/// That cut leaves clips without speech alone, so those before and after the clips that play the kept
/// words go too. With `shots`, which says when to stop, it also looks at the picture where the reel starts and
/// ends and keeps no silent sliver of a shot before or after an original cut there. The pauses it shortens are
/// not looked at: reading the picture around each of them decoded about the whole reel, 25 s for a minute of 4K
/// HEVC.
fn cut(
    project: &Project,
    derived: &Derived,
    keep: &[[usize; 2]],
    pauses: PauseCut,
    hesitations: &[transcript::Hesitation],
    shots: Option<&dyn Fn() -> bool>,
) -> Result<transcript::Cut> {
    let mut unlocked = project.clone();
    unlocked.tracks.iter_mut().for_each(|track| track.locked = false);
    let project = &unlocked;
    let (ranges, _) =
        transcript::speech_cut(project, derived, None, Some(keep), Some(pauses), hesitations, [None, None])?;
    let cut = transcript::plan_cut(project, derived, ranges)?;
    let preview = &cut.preview;
    // A clip playing any part of a word, so a word split across two clips keeps both pieces.
    let speech: Vec<_> = preview
        .tracks
        .iter()
        .flat_map(|track| {
            track.clips.iter().filter(move |clip| is_heard(preview, track, clip)).map(move |c| (track, c))
        })
        .filter(|(_, clip)| {
            let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { return false };
            let end = *source_in_us as f64 + clip.duration_us as f64 * f64::from(*speed);
            let words = derived.sources.get(asset_id).map_or(&[][..], Vec::as_slice);
            words.iter().any(|w| (w.start_us as f64) < end && w.end_us > *source_in_us)
        })
        .collect();
    let (Some(mut start), Some(mut end)) =
        (speech.iter().map(|(_, c)| c.start_us).min(), speech.iter().map(|(_, c)| c.end_us()).max())
    else {
        return Ok(cut);
    };
    let reel = || Derived { sources: derived.sources.clone(), words: cut.words.clone(), ..Derived::default() };
    // Speech on a track that keeps its place would drift from the picture cut under it.
    if let Some(cancelled) = shots
        && !speech.iter().any(|(track, _)| stays_in_place(track))
        && let Some((first, last)) = transcript::heard_span(preview, &reel())
    {
        let opening = TimeRange { start_us: start + 1, end_us: (start + transcript::SLIVER_US).min(first + 1) };
        let closing = TimeRange { start_us: (end - transcript::SLIVER_US).max(last), end_us: end };
        let cuts = picture_cuts(preview, &[opening, closing], cancelled)?;
        start = cuts.iter().copied().filter(|&c| c <= first).fold(start, i64::max);
        end = cuts.iter().copied().filter(|&c| c >= last).fold(end, i64::min);
    }
    let edges: Vec<_> = [(0, start), (end, preview.duration_us())]
        .into_iter()
        .filter(|(start_us, end_us)| end_us > start_us)
        .map(|(start_us, end_us)| TimeRange { start_us, end_us })
        .collect();
    if edges.is_empty() {
        return Ok(cut);
    }
    transcript::plan_cut(preview, &reel(), edges)
}

/// Where the picture of the main track's videos jumps to another shot inside `windows`, in timeline order. A video
/// FFmpeg cannot read has none, so the reel's edges stay where its words put them.
fn picture_cuts(project: &Project, windows: &[TimeRange], cancelled: &dyn Fn() -> bool) -> Result<Vec<i64>> {
    let mut cuts = Vec::new();
    for clip in project.tracks.iter().filter(|t| t.id == MAIN_TRACK).flat_map(|t| &t.clips).filter(|c| !c.is_freeze()) {
        let Some(asset) = project.clip_asset(clip).filter(|a| a.kind == AssetKind::Video) else { continue };
        let Some(retime) = nuzky_engine::retime::Retime::of(clip) else { continue };
        let inside: Vec<_> = windows
            .iter()
            .map(|w| (w.start_us.max(clip.start_us), w.end_us.min(clip.end_us())))
            .filter(|(start, end)| start < end)
            .map(|(start, end)| {
                // Played backwards, the window's end is the earlier time of the file.
                let (a, b) = (source_time(clip, start), source_time(clip, end));
                Range { start_us: a.min(b), end_us: a.max(b) }
            })
            .collect();
        if inside.is_empty() {
            continue;
        }
        let params = SceneParams { threshold: CUT_THRESHOLD, ..SceneParams::default() };
        match scene_cuts_in(asset, &inside, params, cancelled) {
            Ok(found) => {
                cuts.extend(found.iter().map(|cut| clip.start_us + retime.offset_of(cut.time_us as f64).round() as i64))
            }
            Err(error) if cancelled() => return Err(error),
            Err(error) => log::warn!("Reel edges stay at the words, the picture is not readable: {error:#}"),
        }
    }
    cuts.sort_unstable();
    Ok(cuts)
}

/// The first word said after an original cut of the picture in the first `OPENING_SLIVER_US` of the reel from
/// `from` to `to`; `from` when no word is said before such a cut.
fn past_opening_cut(project: &Project, derived: &Derived, from: usize, to: usize) -> Result<usize> {
    let words = &derived.words;
    let start = words[from].start_us - transcript::BEFORE_WORD_US;
    let opening = TimeRange { start_us: start + 1, end_us: start + OPENING_SLIVER_US };
    let Some(cut) = picture_cuts(project, &[opening], &|| false)?.pop() else { return Ok(from) };
    Ok((from..=to).find(|&i| words[i].start_us >= cut).unwrap_or(from))
}

/// The pause length a candidate was measured with.
fn pause_of(candidate: &ReelCandidate) -> i64 {
    candidate.shorten_pauses_us.unwrap_or(transcript::DEFAULT_PAUSE_US)
}

/// Recomputes a candidate's words and cut, with the pause length it was measured with, without changing the project.
pub fn bounds(project: &Project, derived: &Derived, id: &str, from: usize, to: usize) -> Result<ReelCandidate> {
    let candidate =
        project.reel_candidates.iter().find(|c| c.id == id).with_context(|| format!("UNKNOWN_REEL: {id}"))?;
    ensure!(candidate.project_path.is_none(), "REEL_MADE: reel {id} is already made");
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe all heard assets before trimming reels");
    let words = &derived.words;
    ensure!(
        from <= to && to < words.len(),
        "REEL_OUTSIDE_TRANSCRIPT: words {from}-{to} are not in the transcript of {} words",
        words.len()
    );
    let (hook, duration_us) = hook_and_duration(project, derived, from, to, pause_of(candidate))?;
    Ok(ReelCandidate {
        from,
        to,
        start_us: words[from].start_us,
        end_us: words[to].end_us,
        hook,
        duration_us,
        ..candidate.clone()
    })
}

fn hook_and_duration(
    project: &Project,
    derived: &Derived,
    from: usize,
    to: usize,
    pause_us: i64,
) -> Result<(String, i64)> {
    let pauses = PauseCut::worth_a_cut(pause_us);
    let duration_us = cut(project, derived, &[[from, to]], pauses, &[], None)?.preview.duration_us();
    Ok((opening(&derived.words, from..=to), duration_us))
}

/// The words `kept` as a hook.
fn said(words: &[TimelineWord], kept: impl IntoIterator<Item = usize>) -> String {
    nuzky_engine::writing::join(kept.into_iter().map(|i| words[i].text.trim()))
        .chars()
        .take(MAX_REEL_HOOK_CHARS)
        .collect()
}

/// The first sentence the words `kept` say.
fn opening(words: &[TimelineWord], kept: impl IntoIterator<Item = usize>) -> String {
    let mut ended = false;
    let first = kept.into_iter().take_while(|&i| !std::mem::replace(&mut ended, ends_sentence(words, i)));
    said(words, first)
}

/// Candidates for `proposals`, each inside the transcript, from the start of a sentence to the end of one, apart
/// from each other, and at most `max_duration_us` long once made with pauses shortened to `pause_us`. A candidate
/// whose words run on into an original cut of the picture in its first moments starts at the cut instead, with the
/// first word said after it. Made reels do not count: their words may have moved since.
pub fn plan(
    project: &Project,
    derived: &Derived,
    proposals: &[ReelProposal],
    max_duration_us: i64,
    pause_us: i64,
) -> Result<Vec<ReelCandidate>> {
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe all heard assets before proposing reels");
    ensure!(!proposals.is_empty(), "INVALID_ARGUMENTS: propose at least one reel");
    ensure!(max_duration_us > 0, "INVALID_ARGUMENTS: max_duration_us must be positive");
    let words = &derived.words;
    let mut candidates = Vec::new();
    for p in proposals {
        let (from, to) = (p.from, p.to);
        ensure!(
            from <= to && to < words.len(),
            "REEL_OUTSIDE_TRANSCRIPT: words {from}-{to} are not in the transcript of {} words",
            words.len()
        );
        ensure!(from == 0 || ends_sentence(words, from - 1), "REEL_BOUNDARY: word {from} does not start a sentence");
        ensure!(ends_sentence(words, to), "REEL_BOUNDARY: word {to} {:?} does not end a sentence", words[to].text);
        let from = past_opening_cut(project, derived, from, to)?;
        let (hook, duration_us) = hook_and_duration(project, derived, from, to, pause_us)?;
        ensure!(
            duration_us <= max_duration_us,
            "REEL_TOO_LONG: words {from}-{to} make a {:.1} s reel, longer than {:.1} s",
            duration_us as f64 / 1e6,
            max_duration_us as f64 / 1e6
        );
        candidates.push(candidate(words, (from, to), p, (hook, duration_us), pause_us));
    }
    let mut all: Vec<&ReelCandidate> = candidates.iter().collect();
    all.sort_by_key(|c| c.from);
    for pair in all.windows(2) {
        ensure!(
            pair[0].to < pair[1].from,
            "REEL_OVERLAP: words {}-{} and {}-{} overlap",
            pair[0].from,
            pair[0].to,
            pair[1].from,
            pair[1].to
        );
    }
    Ok(candidates)
}

fn candidate(
    words: &[TimelineWord],
    (from, to): (usize, usize),
    proposal: &ReelProposal,
    (hook, duration_us): (String, i64),
    pause_us: i64,
) -> ReelCandidate {
    ReelCandidate {
        id: new_id(),
        from,
        to,
        start_us: words[from].start_us,
        end_us: words[to].end_us,
        title: proposal.title.trim().to_owned(),
        hook,
        why: proposal.why.trim().to_owned(),
        duration_us,
        score: proposal.score,
        status: ReelStatus::Proposed,
        project_path: None,
        thumbnail: None,
        shorten_pauses_us: Some(pause_us),
    }
}

/// A title cut from the sentence a moment opens with is at most this long.
const SAID_TITLE_CHARS: usize = 70;

/// Reels found without an AI, from the words and their sound, best first (`nuzky_analysis::moments`): whole sentences
/// without an attempt Remove retakes would cut, titled with the words they open with. `cancelled` stops it and
/// `progress` hears how far it is, 0 to 1.
pub fn find(
    project: &Project,
    derived: &Derived,
    cache: &Path,
    pause_us: i64,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<ReelCandidate>> {
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe all heard assets before finding reels");
    let words = &derived.words;
    let energy =
        nuzky_analysis::speech_energy(project, words, &derived.sources, cache, cancelled, &mut |p| progress(p * 0.9))?;
    let longest = (DEFAULT_MAX_DURATION_US, pause_us);
    let moments = nuzky_analysis::moments(words, &energy, &derived.languages, derived.retakes(), longest);
    let mut found = Vec::new();
    for (i, moment) in moments.iter().enumerate() {
        ensure!(!cancelled(), "CANCELLED: job cancelled");
        progress(0.9 + 0.1 * i as f32 / moments.len() as f32);
        let (from, to) = (moment.from, moment.to);
        let (_, duration_us) = hook_and_duration(project, derived, from, to, pause_us)?;
        // The cut keeps a little silence around the words that the search did not count.
        if duration_us > DEFAULT_MAX_DURATION_US {
            continue;
        }
        // The whole sentence, also where a pause in it would end the hook of a reel an agent proposes.
        let hook = said(words, from..=moment.opens_to);
        let title = said_title(&hook);
        let proposal = ReelProposal { from, to, title, why: why(&moment.reasons), score: moment.score };
        found.push(candidate(words, (from, to), &proposal, (hook, duration_us), pause_us));
    }
    Ok(found)
}

/// The opening sentence as a title: whole when short, else its first words and "…".
fn said_title(hook: &str) -> String {
    if hook.chars().count() <= SAID_TITLE_CHARS {
        return hook.to_owned();
    }
    let start: String = hook.chars().take(SAID_TITLE_CHARS).collect();
    let whole = start.rsplit_once(' ').map_or(start.as_str(), |(whole, _)| whole);
    format!("{}…", whole.trim_end_matches(|c: char| !c.is_alphanumeric()))
}

/// What speaks for a moment, the three strongest in a sentence: "Opens with a question, starts a new topic and ends on
/// a pause."
fn why(reasons: &[nuzky_analysis::Reason]) -> String {
    use nuzky_analysis::Reason;
    let said: Vec<&str> = reasons
        .iter()
        .take(3)
        .map(|reason| match reason {
            Reason::Question => "opens with a question",
            Reason::Viewer => "speaks to the viewer",
            Reason::Number => "has a number in its first sentence",
            Reason::NewTopic => "starts a new topic",
            Reason::Lively => "is said livelier than what is around it",
            Reason::Reaction => "is followed by a reaction, such as laughter or a reply",
            Reason::Pause => "ends on a pause",
        })
        .collect();
    let text = match said.as_slice() {
        [] => return "Whole sentences that start and end a thought.".into(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    format!("{}{}.", text[..1].to_uppercase(), &text[1..])
}

/// Writes a project beside `source` for each candidate in `ids`: only its words, cut as edit_transcript keep
/// cuts with the pause length the candidate was measured with, starting and ending without a silent sliver of a
/// shot at an original cut of the picture, on a 9:16 canvas filled as `framing` says. Returns them with the edits
/// that mark them made in the source, which the caller applies; see [`forget`] when that fails. Each reel then gets
/// what `finish` asks, read from `stored`, the transcripts and the sound cache.
#[allow(clippy::too_many_arguments)]
pub fn make(
    source: &Path,
    project: &Project,
    derived: &Derived,
    ids: &[String],
    framing: Framing,
    finish: Finish,
    stored: (&TranscriptStore, &Path),
    step: &mut dyn FnMut(usize) -> Result<()>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<MadeReel>, Vec<EditCmd>)> {
    ensure!(!ids.is_empty(), "INVALID_ARGUMENTS: give the ids of the reels to make");
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe all heard assets before making reels");
    let mut seen = HashSet::new();
    let mut planned = Vec::new();
    for id in ids {
        ensure!(seen.insert(id), "INVALID_ARGUMENTS: reel {id} is listed twice");
        let candidate =
            project.reel_candidates.iter().find(|c| &c.id == id).with_context(|| format!("UNKNOWN_REEL: {id}"))?;
        if let Some(path) = &candidate.project_path {
            bail!("REEL_MADE: reel {id} is already made at {path}");
        }
        let words = &derived.words;
        ensure!(
            words.get(candidate.from).is_some_and(|w| w.start_us == candidate.start_us)
                && words.get(candidate.to).is_some_and(|w| w.end_us == candidate.end_us),
            "SPEECH_CHANGED: the video changed since reel {id} was proposed; propose it again"
        );
        let length = |pauses| -> Result<i64> {
            Ok(cut(project, derived, &[[candidate.from, candidate.to]], pauses, &[], None)?.preview.duration_us())
        };
        let pause_us = pause_of(candidate);
        let proposed_before_short_pauses_stayed =
            || -> Result<bool> { Ok(length(PauseCut::every(pause_us))? == candidate.duration_us) };
        ensure!(
            length(PauseCut::worth_a_cut(pause_us))? == candidate.duration_us || proposed_before_short_pauses_stayed()?,
            "SPEECH_CHANGED: the video changed since reel {id} was proposed; propose it again"
        );
        planned.push(candidate);
    }
    let dir = source.parent().context("INVALID_PROJECT: the project has no directory")?;
    let stem = source.file_stem().context("INVALID_PROJECT: the project has no name")?.to_string_lossy();
    // A made reel's file may have moved away, but its name still belongs to it.
    let named: HashSet<&str> = project.reel_candidates.iter().filter_map(|c| c.project_path.as_deref()).collect();
    // Found in the recording, where pauses still show where an attempt broke off, before a reel shortens them.
    let hesitations = match finish.clean {
        true => transcript::hesitations(&with_full_paths(project, dir), derived, stored.1),
        false => Vec::new(),
    };
    let mut made = Vec::new();
    let mut n = 1;
    for (i, candidate) in planned.iter().enumerate() {
        let kept = match finish.clean {
            true => without_retakes(derived, candidate.from, candidate.to),
            false => vec![[candidate.from, candidate.to]],
        };
        let hook = finish.clean.then(|| opening(&derived.words, kept.iter().flat_map(|&[a, b]| a..=b)));
        let made_in = |()| reel_project(project, derived, candidate, (&kept, &hesitations), framing, cancelled);
        let finished = |reel| finish_reel(reel, dir, finish, stored, cancelled);
        let (mut reel, skipped) = match step(i).and_then(made_in).and_then(finished) {
            Ok(reel) => reel,
            Err(error) => {
                forget(&made, project);
                return Err(error);
            }
        };
        // The same moment made again, perhaps cut or framed otherwise, is told apart by its number.
        let earlier = project.reel_candidates.iter().filter(|c| c.status == ReelStatus::Made);
        let namesakes = earlier.chain(planned[..i].iter().copied()).filter(|c| c.title == candidate.title).count();
        if namesakes > 0 {
            reel.name = format!("{} {}", candidate.title, namesakes + 1);
        }
        let path = loop {
            let path = dir.join(format!("{stem}-reel-{n}.nuzky"));
            n += 1;
            if nuzky_session::vacant(&path) && !named.contains(&*path.to_string_lossy()) {
                break path;
            }
        };
        if let Err(error) = nuzky_session::publish_new(&path, &reel) {
            forget(&made, project);
            return Err(error);
        }
        if let Err(error) = nuzky_session::keep_made(&path, &reel, "Made as a reel") {
            log::warn!("The style will learn from {} as if the user had cut it: {error:#}", path.display());
        }
        made.push(MadeReel {
            id: candidate.id.clone(),
            path,
            duration_us: reel.duration_us(),
            skipped,
            hook,
            fonts: crate::fonts::families(&reel).map(str::to_owned).collect(),
        });
    }
    let edits = planned
        .iter()
        .zip(&made)
        .map(|(candidate, made)| EditCmd::UpdateReelCandidate {
            candidate: ReelCandidate {
                status: ReelStatus::Made,
                project_path: Some(made.path.to_string_lossy().into_owned()),
                duration_us: made.duration_us,
                hook: made.hook.clone().unwrap_or_else(|| candidate.hook.clone()),
                ..(*candidate).clone()
            },
        })
        .collect();
    Ok((made, edits))
}

/// The words from `from` to `to` without what Remove retakes and pauses would cut among them: the earlier attempts of
/// a sentence said again, and fillers.
fn without_retakes(derived: &Derived, from: usize, to: usize) -> Vec<[usize; 2]> {
    let mut deleted = vec![false; to - from + 1];
    for [a, b] in nuzky_analysis::retakes(&derived.words[from..=to], &derived.languages).suggested_delete {
        deleted[a..=b].fill(true);
    }
    let mut kept: Vec<[usize; 2]> = Vec::new();
    for i in (from..=to).filter(|i| !deleted[i - from]) {
        match kept.last_mut() {
            Some([_, end]) if *end + 1 == i => *end = i,
            _ => kept.push([i, i]),
        }
    }
    if kept.is_empty() { vec![[from, to]] } else { kept }
}

fn reel_project(
    project: &Project,
    derived: &Derived,
    candidate: &ReelCandidate,
    (keep, hesitations): (&[[usize; 2]], &[transcript::Hesitation]),
    framing: Framing,
    cancelled: &dyn Fn() -> bool,
) -> Result<Project> {
    let pauses = PauseCut::worth_a_cut(pause_of(candidate));
    let mut reel = cut(project, derived, keep, pauses, hesitations, Some(cancelled))?.preview;
    reel.name = candidate.title.clone();
    reel.reel_candidates.clear();
    reel.thumbnails.clear();
    reel.chapters.clear();
    // The long video's cuts are not the reel's to bring back.
    reel.speech_cuts.clear();
    reel.imported = None;
    reel.timelines.clear();
    frame(&mut reel, framing)?;
    nuzky_session::validate(&reel)?;
    Ok(reel)
}

/// Gives a made reel, already cleaned as `finish` asks, its captions and zooms. A step that cannot run, such as one
/// that needs sound not prepared yet, is left out and named in the result; the reel is made without it.
fn finish_reel(
    mut reel: Project,
    dir: &Path,
    finish: Finish,
    (transcripts, cache): (&TranscriptStore, &Path),
    cancelled: &dyn Fn() -> bool,
) -> Result<(Project, Vec<String>)> {
    let mut skipped = Vec::new();
    let mut step = |on: bool, name: &str, plan: &dyn Fn(&Project) -> Result<Option<EditCmd>>| -> Result<()> {
        if !on {
            return Ok(());
        }
        ensure!(!cancelled(), "CANCELLED: job cancelled");
        match plan(&with_full_paths(&reel, dir)) {
            Ok(Some(edit)) => {
                reel.apply(edit)?;
            }
            Ok(None) => {}
            Err(error) if cancelled() => return Err(error),
            Err(error) => skipped.push(format!("{name}: {}", without_code(&error))),
        }
        Ok(())
    };
    step(finish.captions, "Captions", &|media| {
        let args = crate::params::Captions::default();
        let mut edit = crate::tools::caption_plan(&args, media, media, (transcripts, cache), cancelled)?.0;
        transcript::keep_clear(&mut edit, media, false, &AtomicBool::new(false));
        Ok(Some(edit))
    })?;
    step(finish.zooms, "Zooms", &|media| {
        let derived = transcript::derive(media, transcripts)?;
        let zooms: Vec<_> = crate::zooms::suggest(media, &derived, cache)?
            .into_iter()
            .map(|z| crate::zooms::WordZoom { from: z.from, to: z.to, scale: z.scale })
            .collect();
        if zooms.is_empty() {
            return Ok(None);
        }
        Ok(Some(EditCmd::ZoomRanges { ranges: crate::zooms::ranges(media, &derived.words, &zooms)? }))
    })?;
    nuzky_session::validate(&reel)?;
    Ok((reel, skipped))
}

/// "SPEECH_CHANGED: the words moved" without its code, for the user to read.
fn without_code(error: &anyhow::Error) -> String {
    let text = format!("{error:#}");
    match text.split_once(": ") {
        Some((code, rest)) if code.bytes().all(|c| c.is_ascii_uppercase() || c == b'_') => rest.to_owned(),
        _ => text,
    }
}

/// Removes the reels `make` wrote unless `source` names them: a failed save keeps the live edit, so its
/// projects stay, while any other failure leaves the source without them.
pub fn forget(made: &[MadeReel], source: &Project) -> bool {
    let named = |reel: &MadeReel| {
        source.reel_candidates.iter().any(|c| c.project_path.as_deref() == Some(&*reel.path.to_string_lossy()))
    };
    if made.iter().any(named) {
        return false;
    }
    for reel in made {
        let _ = std::fs::remove_file(&reel.path);
        let _ = std::fs::remove_file(nuzky_session::store::sidecar(&reel.path, nuzky_session::HISTORY_SUFFIX));
    }
    true
}

/// A 9:16 canvas. Cropping scales every main-track picture, keyframes too, until it covers the frame, keeping its
/// own zoom; a wider picture then loses its sides evenly.
fn frame(reel: &mut Project, framing: Framing) -> Result<()> {
    let blur = if framing == Framing::Blur { nuzky_engine::layout::DEFAULT_BACKGROUND_BLUR } else { 0.0 };
    reel.apply(EditCmd::SetCanvas {
        width: WIDTH,
        height: HEIGHT,
        background: None,
        background_blur: Some(blur),
        fps: None,
    })?;
    if framing != Framing::Crop {
        return Ok(());
    }
    let assets = reel.assets.clone();
    let main = reel.tracks.iter_mut().find(|t| t.id == MAIN_TRACK).context("INVALID_PROJECT: no main track")?;
    for clip in &mut main.clips {
        let ClipContent::Media { asset_id, transform, .. } = &mut clip.content else { continue };
        let Some(asset) = assets.iter().find(|a| &a.id == asset_id && a.kind != AssetKind::Audio) else { continue };
        if asset.width == 0 || asset.height == 0 {
            continue;
        }
        let (x, y) = (WIDTH as f32 / asset.width as f32, HEIGHT as f32 / asset.height as f32);
        let fill = x.max(y) / x.min(y);
        transform.scale *= fill;
        for key in &mut clip.keyframes {
            key.transform.scale *= fill;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::model::{Asset, Keyframe, Transform};

    const PAUSE: i64 = transcript::DEFAULT_PAUSE_US;

    #[test]
    fn reel_bounds_match_the_plan_and_allow_mid_sentence_words() {
        let (mut project, mut sources) = transcript::tests::fixture();
        for (i, word) in sources.get_mut("talk").unwrap().iter_mut().enumerate() {
            word.start_us = 500_000 + i as i64 * 500_000;
            word.end_us = word.start_us + 400_000;
            word.text = word.text.replace('.', ".“");
        }
        let derived = Derived::new(&project, sources, vec![]);
        let proposal = ReelProposal { from: 0, to: 2, title: "First".into(), why: "Why".into(), score: 0.5 };
        project.reel_candidates = plan(&project, &derived, &[proposal], DEFAULT_MAX_DURATION_US, PAUSE).unwrap();
        let original = &project.reel_candidates[0];
        let same = bounds(&project, &derived, &original.id, 0, 2).unwrap();
        assert_eq!((same.duration_us, same.hook), (original.duration_us, original.hook.clone()));
        let trimmed = bounds(&project, &derived, &original.id, 1, 1).unwrap();
        assert_eq!((trimmed.from, trimmed.to, trimmed.start_us, trimmed.end_us), (1, 1, 1_000_000, 1_400_000));
        assert_eq!(trimmed.hook, "word1");
        assert_eq!(
            trimmed.duration_us,
            cut(&project, &derived, &[[1, 1]], PauseCut::worth_a_cut(PAUSE), &[], None).unwrap().preview.duration_us()
        );
        assert_eq!(
            (trimmed.title, trimmed.why, trimmed.score),
            (original.title.clone(), original.why.clone(), original.score)
        );
        assert_eq!(project.reel_candidates[0].from, 0);
    }

    #[test]
    fn stopping_make_after_the_first_reel_leaves_no_file_or_edit() {
        let (mut project, sources) = transcript::tests::fixture();
        let derived = Derived::new(&project, sources, vec![]);
        let proposals: Vec<_> = [(0, 2), (3, 5)]
            .into_iter()
            .map(|(from, to)| ReelProposal { from, to, title: format!("Reel {from}"), why: String::new(), score: 0.5 })
            .collect();
        project.reel_candidates = plan(&project, &derived, &proposals, DEFAULT_MAX_DURATION_US, PAUSE).unwrap();
        let before = serde_json::to_value(&project).unwrap();
        let dir = std::env::temp_dir().join(format!("reels-stop-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ids = project.reel_candidates.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let result = make(
            &dir.join("source.nuzky"),
            &project,
            &derived,
            &ids,
            Framing::Crop,
            Finish::default(),
            (&TranscriptStore::at(dir.with_extension("transcripts")).unwrap(), &dir),
            &mut |i| {
                if i == 1 {
                    assert!(dir.join("source-reel-1.nuzky").is_file());
                    bail!("CANCELLED: stopped");
                }
                Ok(())
            },
            &|| false,
        );
        assert!(result.unwrap_err().to_string().starts_with("CANCELLED"));
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir.with_extension("transcripts")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// B-roll before and after the take stays out of a reel, and cropping scales a moving picture too.
    #[test]
    fn a_reel_drops_the_clips_around_its_words_and_crops_keyframes() {
        let (mut project, mut sources) = transcript::tests::fixture();
        let broll = Asset {
            id: "broll".into(),
            name: "broll".into(),
            path: std::env::temp_dir().join("broll.mov").to_string_lossy().into(),
            duration_us: 6_000_000,
            width: 1920,
            height: 1080,
            ..project.assets[0].clone()
        };
        project.apply(EditCmd::AddAssets { assets: vec![broll] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "broll".into(), start_us: Some(0), track_id: None }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "broll".into(), start_us: None, track_id: None }).unwrap();
        sources.insert("broll".into(), vec![]);
        // The take plays from 6 s to 16 s between the two pieces of B-roll, split inside word3 (9.5 to 9.9 s).
        let take = project.tracks[0].clips[1].id.clone();
        project.apply(EditCmd::SplitClip { clip_id: take, at_us: 9_600_000 }).unwrap();
        let derived = Derived::new(&project, sources, vec![]);
        let reel = cut(&project, &derived, &[[3, 5]], PauseCut::worth_a_cut(PAUSE), &[], None).unwrap().preview;
        let assets: Vec<_> = reel.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { asset_id, .. } => asset_id.as_str(),
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => "",
            })
            .collect();
        assert!(assets.iter().all(|a| *a == "talk"), "{assets:?}");
        // The words, 80 ms before and 120 ms after them, and two 600 ms pauses down to 300 ms.
        assert_eq!(reel.duration_us(), 2_400_000 + 80_000 + 120_000 - 2 * 300_000);

        // Locks hold the source, not the reel: a locked title after the words would stay there and make the reel longer.
        let mut locked = project.clone();
        let title = serde_json::json!({"type": "addText", "startUs": 18_000_000, "text": "Bye", "style": {"fontSize": 60.0, "color": "#ffffff"}});
        locked.apply(serde_json::from_value(title).unwrap()).unwrap();
        locked.tracks.iter_mut().for_each(|t| t.locked = true);
        let same = cut(&locked, &derived, &[[3, 5]], PauseCut::worth_a_cut(PAUSE), &[], None).unwrap().preview;
        assert_eq!(same.duration_us(), reel.duration_us());
        assert!(same.tracks.iter().all(|t| !t.locked));

        let mut wide = project.clone();
        wide.tracks[0].clips[0].keyframes =
            vec![Keyframe { t_us: 0, transform: Transform::default(), ease: Default::default() }];
        frame(&mut wide, Framing::Crop).unwrap();
        let fill = (1920.0 / 1080.0) / (1080.0 / 1920.0);
        let clip = &wide.tracks[0].clips[0];
        let ClipContent::Media { transform, .. } = &clip.content else { panic!() };
        assert!((transform.scale - fill).abs() < 1e-4 && (clip.keyframes[0].transform.scale - fill).abs() < 1e-4);
    }
}

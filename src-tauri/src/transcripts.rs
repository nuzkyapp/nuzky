//! The Transcript panel. Words belong to media files and are placed through the clips that play
//! them, so every edit keeps them right; cuts are planned exactly as for agents.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use nuzky_engine::{
    Project,
    chapters::ChapterList,
    edit::{TimeRange, merge_ranges},
    model::{CutKind, MAX_CORRECTION_CHARS},
};
use nuzky_mcp::cut_level::CutLevel;
use nuzky_mcp::transcript::{self, CutView, Derived, Hesitation, Pause, Tightness};
use nuzky_session::{Expect, host::Host, transcripts::TranscriptStore};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, Snapshot};

/// A word where it is heard on the timeline; `i` numbers it for cuts.
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "TranscriptWord"))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    i: usize,
    start_us: i64,
    end_us: i64,
    text: String,
    p: f32,
    /// What recognition wrote, when the user corrected the word.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    original: Option<String>,
}

/// The timeline's speech as it is now, from the transcripts of its media files.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptView {
    /// Sent back with a cut, which is refused once the speech moved or was recognised again.
    key: String,
    words: Vec<Word>,
    pauses: Vec<Pause>,
    /// Voice between words that recognition did not write, such as an "eee".
    hesitations: Vec<Hesitation>,
    /// Heard media without a transcript yet.
    untranscribed: Vec<String>,
    /// Earlier attempts of restarted sentences, unfinished ones included, and filler words: what
    /// removing retakes cuts besides the pauses and hesitations.
    retakes: usize,
    fillers: usize,
    /// What cuts made from the transcript took out, where they lie now, in timeline order.
    cuts: Vec<CutView>,
    /// The slider's step the pauses and the cuts below are for, and how tight it cuts; a cut sends the step back.
    level: u8,
    tightness: Tightness,
    /// What Remove retakes and pauses would cut: how many cuts and how long they are in all, as the cut reports them.
    rough_cuts: usize,
    rough_cut_us: i64,
    /// Why it cannot cut, such as speech overlapping other speech.
    #[cfg_attr(test, ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    rough_cut_error: Option<String>,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptCut {
    snapshot: Snapshot,
    /// Where the first cut starts, which is now where what followed it plays.
    start_us: i64,
    removed_us: i64,
}

/// What to cut; hesitations are named by the word before them.
enum Target {
    /// Inclusive word index ranges.
    Words { delete: Vec<[usize; 2]>, hesitations: Vec<usize> },
    /// The pauses of the view, by index, or all of them.
    Pauses { only: Option<Vec<usize>>, hesitations: Vec<usize> },
    /// What the retake analysis suggests deleting, as for agents, every hesitation and every pause.
    Retakes,
}

fn view(host: &Host, level: u8) -> Result<TranscriptView> {
    Ok(TranscriptView { level, ..view_at(host, transcript::cut_level(level)?)? })
}

fn view_at(host: &Host, tightness: Tightness) -> Result<TranscriptView> {
    let project = host.session.state()?.project;
    let derived = transcript::derive(&project, &host.transcripts)?;
    // Without words, or with voices overlapping so that no pause can be cut, there are none to show.
    let pauses = transcript::tight_pauses(&project, &derived, tightness).unwrap_or_default();
    let hesitations = transcript::hesitations(&project, &derived, &host.cache_dir);
    let rough = match derived.untranscribed.is_empty() && !derived.words.is_empty() {
        false => Ok((0, 0)),
        true => retake_ranges(&project, &derived, tightness, &hesitations).and_then(|ranges| match ranges.is_empty() {
            true => Ok((0, 0)),
            false => planned(&project, &derived, ranges, &hesitations, &transcript::word_kinds(&derived))
                .map(|(cuts, removed_us, _)| (cuts, removed_us)),
        }),
    };
    let found = nuzky_analysis::retakes(&derived.words, &derived.languages);
    let deleted: Vec<[usize; 2]> = found.groups.iter().flat_map(|g| g.delete.iter().copied()).collect();
    let attempts: Vec<[usize; 2]> =
        deleted.iter().copied().chain(found.unfinished.iter().map(|u| [u.from, u.to])).collect();
    Ok(TranscriptView {
        key: transcript::word_key(&project, &derived.words),
        words: derived
            .words
            .iter()
            .enumerate()
            .map(|(i, w)| Word {
                i,
                start_us: w.start_us,
                end_us: w.end_us,
                text: w.text.clone(),
                p: w.probability,
                original: derived.original(w).map(str::to_owned),
            })
            .collect(),
        pauses,
        hesitations,
        cuts: transcript::cut_views(&project, &derived),
        level: 0,
        tightness,
        rough_cuts: rough.as_ref().map_or(0, |r| r.0),
        rough_cut_us: rough.as_ref().map_or(0, |r| r.1),
        rough_cut_error: rough.err().map(explain),
        untranscribed: derived.untranscribed,
        retakes: attempts.len(),
        // Words; a filler in an attempt that goes anyway is not counted twice.
        fillers: found
            .fillers
            .iter()
            .filter(|f| !attempts.iter().any(|&[a, b]| a <= f.from && f.to <= b))
            .map(|f| f.to + 1 - f.from)
            .sum(),
    })
}

/// What "Remove retakes and pauses" cuts: what the retake analysis suggests deleting, as for agents, the
/// `hesitations` and every pause longer than the pause length of `tightness`.
pub(crate) fn retake_ranges(
    project: &Project,
    derived: &Derived,
    tightness: Tightness,
    hesitations: &[Hesitation],
) -> Result<Vec<TimeRange>> {
    // An untranscribed clip could hold the attempt worth keeping.
    ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe every heard clip first");
    let delete = nuzky_analysis::retakes(&derived.words, &derived.languages).suggested_delete;
    transcript::tight_ranges(project, derived, Some(delete.as_slice()), tightness, true, hesitations)
}

/// Applies the cut as one user edit at `tightness`. Returns the clips to select, where the cut starts and how much it
/// removed.
fn cut(host: &Host, key: &str, target: Target, tightness: Tightness) -> Result<(Vec<String>, i64, i64)> {
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    transcript::check_key(&state.project, &derived, key)?;
    let found = transcript::hesitations(&state.project, &derived, &host.cache_dir);
    // Words the user deletes are their own cut; Remove retakes and pauses says what each word it cuts is.
    let (kinds, sounds) = match &target {
        Target::Retakes => (transcript::word_kinds(&derived), found.clone()),
        Target::Words { hesitations, .. } | Target::Pauses { hesitations, .. } => {
            (Vec::new(), transcript::pick_hesitations(&found, hesitations)?)
        }
    };
    let ranges = match target {
        Target::Words { delete, .. } => {
            transcript::tight_ranges(&state.project, &derived, Some(delete.as_slice()), tightness, false, &sounds)?
        }
        Target::Pauses { only, .. } => {
            let pauses = transcript::tight_pauses(&state.project, &derived, tightness)?;
            let picked = match only {
                Some(only) => only
                    .iter()
                    .map(|&i| pauses.get(i).context("INVALID_PAUSE: no such pause"))
                    .collect::<Result<Vec<_>>>()?,
                None => pauses.iter().collect(),
            };
            let around = match sounds.is_empty() {
                true => Vec::new(),
                false => transcript::tight_ranges(&state.project, &derived, None, tightness, false, &sounds)?,
            };
            merge_ranges(
                picked
                    .into_iter()
                    .map(|p| TimeRange { start_us: p.start_us, end_us: p.end_us })
                    .chain(around)
                    .collect(),
            )
        }
        Target::Retakes => retake_ranges(&state.project, &derived, tightness, &sounds)?,
    };
    let (_, removed_us, plan) = planned(&state.project, &derived, ranges, &sounds, &kinds)?;
    let edited = host.session.edit(
        vec![plan.edit],
        None,
        Expect { revision: None, speech_layout_key: Some(state.speech_layout_key) },
    )?;
    Ok((edited.outcome.select, plan.ranges[0].start_us, removed_us))
}

/// The transcript cut of `ranges` as the engine makes it, with how many of its cuts the transcript shows struck through
/// and the time all of them take, which is what the panel promises and the toast reports.
fn planned(
    project: &Project,
    derived: &Derived,
    ranges: Vec<TimeRange>,
    hesitations: &[Hesitation],
    kinds: &[Option<CutKind>],
) -> Result<(usize, i64, transcript::Cut)> {
    ensure!(!ranges.is_empty(), "Nothing to cut");
    let plan =
        transcript::plan_speech_cut(project, derived, transcript::cut_kinds(derived, ranges, hesitations, kinds))?;
    let new = |id: &str| !project.speech_cuts.iter().any(|old| old.id == id);
    let removed_us = plan.preview.speech_cuts.iter().filter(|c| new(&c.id)).map(|c| c.duration_us).sum();
    let shown = transcript::cut_views(&plan.preview, derived).iter().filter(|c| new(&c.id)).count();
    Ok((shown, removed_us, plan))
}

/// Corrects words as one user edit, with the captions that show them. Returns how many
/// caption clips changed.
fn correct(host: &Host, key: &str, fixes: &[(usize, String, Option<String>)]) -> Result<usize> {
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    transcript::check_word_key(&state.project, &derived, key)?;
    let plan = transcript::plan_correction(&state.project, &derived, fixes)?;
    if !plan.edits.is_empty() {
        host.session.edit(
            plan.edits,
            None,
            Expect { revision: Some(state.stamp.revision), speech_layout_key: None },
        )?;
    }
    Ok(plan.captions.len())
}

/// Agents read error codes; the panel says what happened.
fn explain(error: anyhow::Error) -> String {
    let text = format!("{error:#}");
    match text.split_once(':').map(|(code, _)| code) {
        Some("INVALID_CORRECTION") => {
            format!("A word must be one line of 1 to {MAX_CORRECTION_CHARS} characters.")
        }
        Some("SPEECH_CHANGED" | "INVALID_HESITATION" | "WORD_MISMATCH") => {
            "The transcript changed in the meantime. Check the words and try again.".into()
        }
        Some("TRANSCRIPT_MISSING") => "Transcribe the remaining clips first.".into(),
        Some("OVERLAPPING_SPEECH" | "UNSAFE_CUT") => {
            "These words overlap other speech, so they cannot be cut on their own.".into()
        }
        _ => text,
    }
}

#[tauri::command]
pub async fn transcript_view(app: AppHandle, level: u8) -> CmdResult<TranscriptView> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        view(&host, level).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// A gap this long between two words starts a new paragraph, as in the Transcript panel (`paragraphs` in speech.ts).
const PARAGRAPH_GAP_US: i64 = 1_000_000;
/// A paragraph this many words long ends at its next sentence end, as in the Transcript panel.
const PARAGRAPH_WORDS: usize = 35;

/// "00:12", or "1:02:03" over an hour, as the Transcript panel leads a paragraph.
fn timecode(us: i64) -> String {
    let s = us.max(0) / 1_000_000;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// The timeline's speech as the Transcript panel shows it, corrected words and cuts included: its paragraphs, apart
/// by an empty line, each led by the time of its first word with `timed`.
pub(crate) fn text(project: &Project, transcripts: &TranscriptStore, timed: bool) -> Result<String> {
    let words = transcript::derive(project, transcripts)?.words;
    ensure!(!words.is_empty(), "There is no transcript yet. Transcribe the timeline first.");
    let ends_sentence = |text: &str| text.trim_end_matches(['"', '”', '»', ')']).ends_with(['.', '!', '?', '…']);
    let mut starts = vec![0];
    for i in 1..words.len() {
        let (last, from) = (&words[i - 1], *starts.last().unwrap());
        if words[i].start_us - last.end_us >= PARAGRAPH_GAP_US
            || i - from >= PARAGRAPH_WORDS && ends_sentence(&last.text)
        {
            starts.push(i);
        }
    }
    let ends = starts.iter().skip(1).copied().chain([words.len()]);
    let paragraphs: Vec<String> = starts
        .iter()
        .zip(ends)
        .map(|(&from, to)| {
            let said = words[from..to].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
            if timed { format!("{} {said}", timecode(words[from].start_us)) } else { said }
        })
        .collect();
    Ok(paragraphs.join("\n\n") + "\n")
}

/// Saves the transcript as text at `path`; an existing file is replaced only with `replace_existing`.
fn save(host: &Host, path: PathBuf, timed: bool, replace_existing: bool) -> Result<()> {
    let project = host.session.state()?.project;
    let text = text(&project, &host.transcripts, timed)?;
    nuzky_engine::subtitles::write(&[(path, text)], replace_existing)
}

/// The transcript as text, for the clipboard.
#[tauri::command]
pub async fn transcript_text(app: AppHandle, timed: bool, expected_epoch: Option<String>) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = crate::lock_session(&app.state::<AppState>().session, expected_epoch.as_deref())?.host.clone();
        let project = host.session.state().map_err(explain)?.project;
        text(&project, &host.transcripts, timed).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// Saves the transcript as a text file at `path`.
#[tauri::command]
pub async fn save_transcript(
    app: AppHandle,
    path: String,
    timed: bool,
    replace_existing: bool,
    expected_epoch: Option<String>,
) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = crate::lock_session(&app.state::<AppState>().session, expected_epoch.as_deref())?.host.clone();
        save(&host, PathBuf::from(path), timed, replace_existing).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// The project's chapters where the video plays them now, and the list YouTube takes from them.
#[tauri::command]
pub async fn chapter_list(app: AppHandle) -> CmdResult<ChapterList> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        chapters(&host).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

pub(crate) fn chapters(host: &Host) -> Result<ChapterList> {
    let project = host.session.state()?.project;
    if project.chapters.is_empty() {
        return Ok(ChapterList::default());
    }
    Ok(nuzky_mcp::chapters::list(&project, &transcript::derive(&project, &host.transcripts)?))
}

/// The language most heard files of the timeline were recognised in, to name the captions of the speech; `None`
/// before anything is recognised.
#[tauri::command]
pub async fn speech_language(app: AppHandle) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<AppState>().session.lock().unwrap().host.clone();
        let project = host.session.state().map_err(explain)?.project;
        heard_language(&project, &host.transcripts).map_err(explain)
    })
    .await
    .map_err(crate::err)?
}

/// The language most heard files of `project` were recognised in, which names the captions of the speech.
pub(crate) fn heard_language(project: &Project, transcripts: &TranscriptStore) -> Result<Option<String>> {
    transcript::heard_language(project, transcripts)
}

#[tauri::command]
pub async fn cut_words(
    app: AppHandle,
    key: String,
    delete: Vec<[usize; 2]>,
    hesitations: Vec<usize>,
    level: u8,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    apply_cut(app, key, Target::Words { delete, hesitations }, level, expected_epoch).await
}

#[tauri::command]
pub async fn remove_pauses(
    app: AppHandle,
    key: String,
    level: u8,
    only: Option<Vec<usize>>,
    hesitations: Vec<usize>,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    apply_cut(app, key, Target::Pauses { only, hesitations }, level, expected_epoch).await
}

#[tauri::command]
pub async fn remove_retakes(
    app: AppHandle,
    key: String,
    level: u8,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    apply_cut(app, key, Target::Retakes, level, expected_epoch).await
}

/// The slider's step in use and where it comes from.
#[tauri::command]
pub fn cut_level() -> CmdResult<CutLevel> {
    nuzky_mcp::cut_level::current().map_err(crate::err)
}

/// Keeps the step the creator moved the slider to, for every project.
#[tauri::command]
pub fn set_cut_level(level: u8) -> CmdResult<CutLevel> {
    nuzky_mcp::cut_level::set(level).map_err(crate::err)
}

#[derive(Deserialize)]
pub struct WordFix {
    i: usize,
    text: String,
    /// The word as the view showed it, so a view that went stale cannot correct another word.
    expected: String,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordsCorrected {
    snapshot: Snapshot,
    /// Caption clips that now show the corrected words.
    captions: usize,
}

#[tauri::command]
pub async fn correct_words(
    app: AppHandle,
    key: String,
    corrections: Vec<WordFix>,
    expected_epoch: Option<String>,
) -> CmdResult<WordsCorrected> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let fixes: Vec<_> = corrections.into_iter().map(|f| (f.i, f.text, Some(f.expected))).collect();
        let captions = correct(&current.host, &key, &fixes).map_err(explain)?;
        Ok(WordsCorrected { snapshot: current.snapshot(Vec::new())?, captions })
    })
    .await
    .map_err(crate::err)?
}

async fn apply_cut(
    app: AppHandle,
    key: String,
    target: Target,
    level: u8,
    expected_epoch: Option<String>,
) -> CmdResult<TranscriptCut> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
        let tightness = transcript::cut_level(level).map_err(explain)?;
        let (select, start_us, removed_us) = cut(&current.host, &key, target, tightness).map_err(explain)?;
        Ok(TranscriptCut { snapshot: current.snapshot(select)?, start_us, removed_us })
    })
    .await
    .map_err(crate::err)?
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use nuzky_engine::{
        Project,
        edit::{EditCmd, new_id},
        model::{Asset, AssetKind, Clip, ClipContent, Credit, License},
        speech,
    };
    use nuzky_session::{
        Mode, ProjectSession,
        transcripts::{Record, TranscriptStore, VERSION},
    };

    const PAUSES: Tightness = Tightness::pauses(300_000);

    fn file(dir: &std::path::Path, id: &str, kind: AssetKind) -> Asset {
        let path = dir.join(id);
        std::fs::write(&path, id).unwrap();
        Asset {
            id: id.into(),
            name: id.into(),
            path: path.to_string_lossy().into(),
            kind,
            duration_us: 10_000_000,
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

    /// A word every second of `asset`, "w0" at 0.5-0.9 s to "w7", stored as its transcript.
    fn store_words(store: &TranscriptStore, asset: &Asset) {
        let words = (0..8)
            .map(|i| speech::Word {
                start_us: 500_000 + i * 1_000_000,
                end_us: 900_000 + i * 1_000_000,
                text: format!("w{i}"),
                probability: 0.9,
            })
            .collect();
        let record = Record {
            version: VERSION,
            fingerprint: store.fingerprint(asset).unwrap(),
            duration_us: asset.duration_us,
            model: "fixture".into(),
            language: "cs".into(),
            words,
            segments: vec![],
            alignment: None,
        };
        store.put(asset, &record).unwrap();
    }

    /// A 10 s talk with a word every second and its stored transcript, plus a song from the sound library on its own
    /// track.
    pub(crate) fn fixture() -> (std::path::PathBuf, Host) {
        let dir = std::env::temp_dir().join(format!("app-transcripts-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let music = Asset {
            credit: Some(Credit {
                source: "openverse".into(),
                id: "b386828e".into(),
                title: "Lofy".into(),
                author: "macouno".into(),
                license: License::CcBy,
                license_version: "3.0".into(),
                license_url: "https://creativecommons.org/licenses/by/3.0/".into(),
                url: "https://www.jamendo.com/track/317391".into(),
            }),
            ..file(&dir, "music", AssetKind::Audio)
        };
        let mut project = Project::new("transcript");
        project.apply(EditCmd::AddAssets { assets: vec![file(&dir, "talk", AssetKind::Video), music] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "talk".into(), start_us: None, track_id: None }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "music".into(), start_us: Some(0), track_id: None }).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        store_words(&store, &project.assets[0]);
        let session = ProjectSession::open(&path, Mode::Write, None).unwrap();
        (dir.clone(), Host { session, jobs: Default::default(), transcripts: store, cache_dir: dir.join("cache") })
    }

    #[test]
    fn word_and_pause_cuts_cut_a_voice_over_kept_in_place_with_the_picture() {
        let (dir, host) = fixture();
        let talk = host.session.state().unwrap().project.tracks[0].clips[0].id.clone();
        // A voice memo of the user's own over the talk, whose own sound is turned off.
        let voice = file(&dir, "voice.m4a", AssetKind::Audio);
        store_words(&host.transcripts, &voice);
        let mute =
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": talk, "volume": 0})).unwrap();
        host.session
            .edit(
                vec![
                    EditCmd::AddAssets { assets: vec![voice] },
                    EditCmd::AddClip { asset_id: "voice.m4a".into(), start_us: Some(0), track_id: None },
                    mute,
                ],
                None,
                Expect::default(),
            )
            .unwrap();
        // How long the talk, the voice-over and the song play, checking the voice-over keeps its place while cutting.
        let lengths = |host: &Host| {
            let project = host.session.state().unwrap().project;
            let plays =
                |c: &Clip, id: &str| matches!(&c.content, ClipContent::Media { asset_id, .. } if asset_id == id);
            let voice_track = project.tracks.iter().find(|t| t.clips.iter().any(|c| plays(c, "voice.m4a"))).unwrap();
            assert!(voice_track.keep_in_place);
            ["talk", "voice.m4a", "music"].map(|id| {
                project
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .filter(|c| plays(c, id))
                    .map(|c| c.duration_us)
                    .sum::<i64>()
            })
        };
        let first = view_at(&host, PAUSES).unwrap();
        assert_eq!(
            first.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
            ["w0", "w1", "w2", "w3", "w4", "w5", "w6", "w7"]
        );
        assert!(first.untranscribed.is_empty());
        assert_eq!(lengths(&host), [10_000_000; 3]);

        let (_, _, removed_us) =
            cut(&host, &first.key, Target::Words { delete: vec![[2, 3]], hesitations: vec![] }, PAUSES).unwrap();
        let cut_view = view_at(&host, PAUSES).unwrap();
        assert_eq!(cut_view.words.len(), 6);
        assert_eq!(lengths(&host), [10_000_000 - removed_us, 10_000_000 - removed_us, 10_000_000]);

        let before = lengths(&host);
        cut(&host, &cut_view.key, Target::Pauses { only: None, hesitations: vec![] }, PAUSES).unwrap();
        let after = lengths(&host);
        let tightened = before[1] - after[1];
        assert!(tightened > 0);
        assert_eq!(after, [before[0] - tightened, before[1] - tightened, 10_000_000]);
        assert!(view_at(&host, PAUSES).unwrap().pauses.is_empty());
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn edits_and_undo_keep_the_transcript_and_word_cuts_leave_music_in_place() {
        let (dir, host) = fixture();
        let placed = |host: &Host| view_at(host, PAUSES).unwrap();
        let texts = |v: &TranscriptView| v.words.iter().map(|w| (w.text.clone(), w.start_us)).collect::<Vec<_>>();
        let first = placed(&host);
        assert_eq!(first.words.len(), 8);
        assert!(first.untranscribed.is_empty());

        let (_, start_us, removed_us) =
            cut(&host, &first.key, Target::Words { delete: vec![[2, 3]], hesitations: vec![] }, PAUSES).unwrap();
        let cut_view = placed(&host);
        assert_eq!(cut_view.words.len(), 6);
        // The cut keeps 0.12 s after w1; w4 now follows it.
        assert_eq!(start_us, 1_900_000 + 120_000);
        assert_eq!((cut_view.words[2].text.as_str(), cut_view.words[2].start_us), ("w4", 4_500_000 - removed_us));
        let project = host.session.state().unwrap().project;
        let music = &project.tracks.iter().find(|t| t.keep_in_place).unwrap().clips[0];
        assert_eq!((music.start_us, music.duration_us), (0, 10_000_000));
        assert!(
            explain(
                cut(&host, &first.key, Target::Words { delete: vec![[0, 0]], hesitations: vec![] }, PAUSES)
                    .unwrap_err()
            )
            .starts_with("The transcript changed")
        );

        // Q over the first second and double speed: the words follow without recognising again.
        host.session
            .edit(
                vec![EditCmd::RippleDeleteRanges {
                    ranges: vec![TimeRange { start_us: 0, end_us: 1_000_000 }],
                    keep_track_ids: None,
                }],
                None,
                Expect::default(),
            )
            .unwrap();
        let after_q = placed(&host);
        assert_eq!(after_q.words[0].text, "w1");
        let clip = host.session.state().unwrap().project.tracks[0].clips[0].id.clone();
        host.session
            .edit(
                vec![
                    serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": clip, "speed": 2}))
                        .unwrap(),
                ],
                None,
                Expect::default(),
            )
            .unwrap();
        assert_eq!(placed(&host).words[0].start_us, after_q.words[0].start_us / 2);

        host.session.undo().unwrap();
        assert_eq!(texts(&placed(&host)), texts(&after_q));
        host.session.undo().unwrap();
        host.session.undo().unwrap();
        assert_eq!(texts(&placed(&host)), texts(&first));
        host.session.redo().unwrap();
        assert_eq!(texts(&placed(&host)), texts(&cut_view));

        let current = placed(&host);
        assert!(!current.pauses.is_empty());
        cut(&host, &current.key, Target::Pauses { only: None, hesitations: vec![] }, PAUSES).unwrap();
        let tight = placed(&host);
        assert_eq!(texts(&tight).len(), current.words.len());
        assert!(tight.pauses.is_empty());
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The fixture's talk prepared in the audio cache, as its 20 ms waveform peaks: a quiet room,
    /// each word loud and an "eee" between w2 (2.5-2.9 s) and w3 (3.5-3.9 s) at 3.1-3.4 s.
    fn prepare_sound(host: &Host) {
        let project = host.session.state().unwrap().project;
        let pcm = nuzky_engine::audio::pcm_path(&host.cache_dir, project.asset("talk").unwrap());
        std::fs::create_dir_all(pcm.parent().unwrap()).unwrap();
        std::fs::File::create(&pcm).unwrap().set_len(10 * 48_000 * 2 * 4).unwrap();
        let mut peaks = vec![1u8; 500];
        for i in 0..8 {
            peaks[25 + 50 * i..45 + 50 * i].fill(127);
        }
        peaks[155..170].fill(102);
        std::fs::write(nuzky_engine::audio::peaks_for(&pcm), peaks).unwrap();
    }

    #[test]
    fn a_hesitation_shows_where_it_is_heard_and_goes_like_a_deleted_word() {
        let (dir, host) = fixture();
        assert!(view_at(&host, PAUSES).unwrap().hesitations.is_empty(), "the sound is not prepared yet");
        prepare_sound(&host);
        let first = view_at(&host, PAUSES).unwrap();
        assert_eq!(first.hesitations, [Hesitation { after_word: 2, start_us: 3_100_000, end_us: 3_400_000 }]);
        // A split where nothing is cut away leaves it as it was.
        let clip = host.session.state().unwrap().project.tracks[0].clips[0].id.clone();
        host.session
            .edit(vec![EditCmd::SplitClip { clip_id: clip, at_us: 3_200_000 }], None, Expect::default())
            .unwrap();
        assert_eq!(view_at(&host, PAUSES).unwrap().hesitations, first.hesitations);
        host.session.undo().unwrap();
        // As a deleted word: half the quiet on each side stays, at most 0.12 s after w2 and 0.08 s before w3.
        let (_, start_us, removed_us) =
            cut(&host, &first.key, Target::Pauses { only: Some(vec![]), hesitations: vec![2] }, PAUSES).unwrap();
        assert_eq!((start_us, removed_us), (3_000_000, 450_000));
        assert!(view_at(&host, PAUSES).unwrap().hesitations.is_empty());
        host.session.undo().unwrap();
        assert!(
            explain(
                cut(&host, &first.key, Target::Words { delete: vec![], hesitations: vec![3] }, PAUSES).unwrap_err()
            )
            .starts_with("The transcript changed")
        );
        // At double speed it plays in half the time.
        let clip = host.session.state().unwrap().project.tracks[0].clips[0].id.clone();
        host.session
            .edit(
                vec![
                    serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": clip, "speed": 2}))
                        .unwrap(),
                ],
                None,
                Expect::default(),
            )
            .unwrap();
        let fast = view_at(&host, PAUSES).unwrap();
        assert_eq!(fast.hesitations, [Hesitation { after_word: 2, start_us: 1_550_000, end_us: 1_700_000 }]);
        // Removing retakes and pauses takes it, though no pause does: its gap of 0.3 s is no longer than one.
        assert!(fast.pauses.iter().all(|p| p.end_us <= 1_550_000 || p.start_us >= 1_700_000));
        cut(&host, &fast.key, Target::Retakes, PAUSES).unwrap();
        assert!(view_at(&host, PAUSES).unwrap().hesitations.is_empty());
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_saved_transcript_reads_as_the_panel_shows_it_with_corrections_and_cuts() {
        let (dir, host) = fixture();
        host.session
            .edit(
                vec![EditCmd::AddClip { asset_id: "talk".into(), start_us: None, track_id: None }],
                None,
                Expect::default(),
            )
            .unwrap();
        let first = view_at(&host, PAUSES).unwrap();
        correct(&host, &first.key, &[(3, "tři.".into(), Some("w3".into()))]).unwrap();
        let corrected = view_at(&host, PAUSES).unwrap();
        cut(&host, &corrected.key, Target::Words { delete: vec![[5, 5]], hesitations: vec![] }, PAUSES).unwrap();
        let shown = view_at(&host, PAUSES).unwrap();
        let texts: Vec<&str> = shown.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts[..7], ["w0", "w1", "w2", "tři.", "w4", "w6", "w7"]);
        assert_eq!(texts[7..], ["w0", "w1", "w2", "tři.", "w4", "w5", "w6", "w7"]);

        let path = dir.join("transcript.txt");
        save(&host, path.clone(), false, false).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(saved, "w0 w1 w2 tři. w4 w6 w7\n\nw0 w1 w2 tři. w4 w5 w6 w7\n");
        assert_eq!(saved.split_whitespace().collect::<Vec<_>>(), texts);

        assert!(format!("{:#}", save(&host, path.clone(), true, false).unwrap_err()).contains("OUTPUT_EXISTS"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        save(&host, path.clone(), true, true).unwrap();
        let second = timecode(shown.words[7].start_us);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("00:00 w0 w1 w2 tři. w4 w6 w7\n\n{second} w0 w1 w2 tři. w4 w5 w6 w7\n")
        );
        assert_eq!((timecode(59_999_999), timecode(3_723_000_000)), ("00:59".into(), "1:02:03".into()));
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_corrected_word_shows_in_the_view_and_its_caption_and_one_undo_takes_both_back() {
        let (dir, host) = fixture();
        let segments = vec![nuzky_engine::edit::CaptionSegment {
            start_us: 2_000_000,
            end_us: 4_000_000,
            text: "w2 w3".into(),
            words: vec![],
        }];
        let style = nuzky_engine::edit::caption_presets()[0].style.clone();
        host.session
            .edit(
                vec![EditCmd::AddCaptions {
                    segments,
                    style,
                    anim_in: None,
                    anim_out: None,
                    transform: None,
                    translation: None,
                }],
                None,
                Expect::default(),
            )
            .unwrap();
        let caption = |host: &Host| {
            let project = host.session.state().unwrap().project;
            match &project.tracks.iter().find(|t| t.is_captions()).unwrap().clips[0].content {
                nuzky_engine::model::ClipContent::Text { text, .. } => text.clone(),
                _ => unreachable!(),
            }
        };
        let first = view_at(&host, PAUSES).unwrap();
        assert_eq!(correct(&host, &first.key, &[(3, "tři".into(), Some("w3".into()))]).unwrap(), 1);
        let fixed = view_at(&host, PAUSES).unwrap();
        assert_eq!((fixed.words[3].text.as_str(), fixed.words[3].original.as_deref()), ("tři", Some("w3")));
        assert!(fixed.words.iter().filter(|w| w.i != 3).all(|w| w.original.is_none()));
        assert_eq!(caption(&host), "w2 tři");
        assert!(
            explain(correct(&host, &first.key, &[(2, "dva".into(), None)]).unwrap_err())
                .starts_with("The transcript changed")
        );
        assert!(
            explain(correct(&host, &fixed.key, &[(2, "dva".into(), Some("w3".into()))]).unwrap_err())
                .starts_with("The transcript changed")
        );
        let long = "x".repeat(MAX_CORRECTION_CHARS + 1);
        assert!(
            explain(correct(&host, &fixed.key, &[(2, long, None)]).unwrap_err()).starts_with("A word must be one line")
        );
        host.session.undo().unwrap();
        assert_eq!(view_at(&host, PAUSES).unwrap().words[3].text, "w3");
        assert_eq!(caption(&host), "w2 w3");
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

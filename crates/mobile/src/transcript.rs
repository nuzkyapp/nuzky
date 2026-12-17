//! Editing by words: the timeline's speech, cuts of words and pauses, and zooms on emphasis, planned as the desktop's
//! Transcript panel plans them.

use anyhow::{Context, Result, ensure};
use nuzky_engine::edit::{EditCmd, TimeRange, merge_ranges};
use nuzky_engine::model::MAX_CORRECTION_CHARS;
use nuzky_mcp::transcript;
use nuzky_mcp::zooms::{self, WordZoom};
use nuzky_session::Expect;
use nuzky_session::host::Host;
use serde_json::{Value, json};

/// The words where they are heard on the timeline, the pauses longer than `pause_us`, the key a cut sends back, and
/// how many earlier attempts of restarted sentences and filler words removing retakes cuts, counted as the desktop's
/// Transcript panel counts them.
pub fn view(host: &Host, pause_us: i64) -> Result<Value> {
    let project = host.session.state()?.project;
    let derived = transcript::derive(&project, &host.transcripts)?;
    let pauses = transcript::pauses(&project, &derived, pause_us).unwrap_or_default();
    let found = nuzky_analysis::retakes(&derived.words, &derived.languages);
    let attempts: Vec<[usize; 2]> = found
        .groups
        .iter()
        .flat_map(|g| g.delete.iter().copied())
        .chain(found.unfinished.iter().map(|u| [u.from, u.to]))
        .collect();
    let fillers: usize = found
        .fillers
        .iter()
        .filter(|f| !attempts.iter().any(|&[a, b]| a <= f.from && f.to <= b))
        .map(|f| f.to + 1 - f.from)
        .sum();
    Ok(json!({
        "key": transcript::word_key(&project, &derived.words),
        "words": derived.words.iter().map(|w| json!({ "startUs": w.start_us, "endUs": w.end_us, "text": w.text })).collect::<Vec<_>>(),
        "pauses": pauses,
        "untranscribed": derived.untranscribed,
        "retakes": attempts.len(),
        "fillers": fillers,
    }))
}

/// Cuts the inclusive word ranges `delete`, or with `pause_us` the pauses longer than it (those numbered `only`, or
/// all), or with `retakes` too what the retake analysis suggests deleting and every hesitation as the desktop's
/// "Remove retakes and pauses", as one undo step. Answers where the cut starts and how much it removed.
pub fn cut(
    host: &Host,
    key: &str,
    delete: Option<Vec<[usize; 2]>>,
    pause_us: Option<i64>,
    only: Option<Vec<usize>>,
    retakes: bool,
) -> Result<Value> {
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    transcript::check_key(&state.project, &derived, key)?;
    let mut kinds = Vec::new();
    let mut hesitations = Vec::new();
    let ranges = match (delete, pause_us) {
        (None, Some(pause_us)) if retakes => {
            ensure!(derived.untranscribed.is_empty(), "TRANSCRIPT_MISSING: transcribe every heard clip first");
            let delete = nuzky_analysis::retakes(&derived.words, &derived.languages).suggested_delete;
            hesitations = transcript::hesitations(&state.project, &derived, &host.cache_dir);
            kinds = transcript::word_kinds(&derived);
            transcript::edit_ranges(
                &state.project,
                &derived,
                Some(delete.as_slice()),
                None,
                Some(pause_us),
                &hesitations,
            )?
        }
        (Some(delete), _) => {
            transcript::edit_ranges(&state.project, &derived, Some(delete.as_slice()), None, None, &[])?
        }
        (None, Some(pause_us)) => {
            let pauses = transcript::pauses(&state.project, &derived, pause_us)?;
            let picked = match only {
                Some(only) => only
                    .iter()
                    .map(|&i| pauses.get(i).context("INVALID_PAUSE: no such pause"))
                    .collect::<Result<Vec<_>>>()?,
                None => pauses.iter().collect(),
            };
            merge_ranges(picked.into_iter().map(|p| TimeRange { start_us: p.start_us, end_us: p.end_us }).collect())
        }
        (None, None) => anyhow::bail!("Nothing to cut"),
    };
    ensure!(!ranges.is_empty(), "Nothing to cut");
    let cuts = transcript::cut_kinds(&derived, ranges, &hesitations, &kinds);
    let plan = transcript::plan_speech_cut(&state.project, &derived, cuts)?;
    host.session.edit(
        vec![plan.edit],
        None,
        Expect { revision: None, speech_layout_key: Some(state.speech_layout_key) },
    )?;
    Ok(json!({
        "startUs": plan.ranges[0].start_us,
        "removedUs": state.project.duration_us() - plan.preview.duration_us(),
    }))
}

/// Corrects how word `i` reads, in the transcript and in the captions that show it, as one undo step; `expected` is
/// the word as the panel showed it. Answers how many caption clips changed.
pub fn correct(host: &Host, key: &str, i: usize, text: String, expected: String) -> Result<Value> {
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    transcript::check_word_key(&state.project, &derived, key)?;
    let plan = transcript::plan_correction(&state.project, &derived, &[(i, text, Some(expected))])?;
    if !plan.edits.is_empty() {
        host.session.edit(
            plan.edits,
            None,
            Expect { revision: Some(state.stamp.revision), speech_layout_key: None },
        )?;
    }
    Ok(json!({ "captions": plan.captions.len() }))
}

/// The sentences said with emphasis, proposed for a punch-in, and the key that applying them sends back.
pub fn suggest_zooms(host: &Host) -> Result<Value> {
    let project = host.session.state()?.project;
    let derived = transcript::derive(&project, &host.transcripts)?;
    let zooms = zooms::suggest(&project, &derived, &host.cache_dir)?;
    Ok(json!({
        "key": transcript::word_key(&project, &derived.words),
        "zooms": zooms
            .iter()
            .map(|z| json!({ "from": z.from, "to": z.to, "startUs": z.start_us, "endUs": z.end_us, "text": z.text, "scale": z.scale }))
            .collect::<Vec<_>>(),
    }))
}

/// Zooms in on the chosen sentences as one undo step. Answers how many clips with keyframes kept their own motion,
/// and whether anything changed.
pub fn apply_zooms(host: &Host, key: &str, picked: &[WordZoom]) -> Result<Value> {
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    transcript::check_key(&state.project, &derived, key)?;
    let ranges = zooms::ranges(&state.project, &derived.words, picked)?;
    let edited = host.session.edit(
        vec![EditCmd::ZoomRanges { ranges }],
        None,
        Expect { revision: None, speech_layout_key: Some(state.speech_layout_key) },
    )?;
    Ok(json!({ "changed": edited.stamp.revision != state.stamp.revision, "skipped": edited.outcome.skipped.len() }))
}

/// The panel says what happened; agents read the codes.
pub fn explain(error: anyhow::Error) -> anyhow::Error {
    let text = format!("{error:#}");
    let said = match text.split_once(':').map(|(code, _)| code) {
        Some("INVALID_CORRECTION") => {
            return anyhow::anyhow!("A word must be one line of 1 to {MAX_CORRECTION_CHARS} characters.");
        }
        Some("SPEECH_CHANGED" | "INVALID_PAUSE" | "WORD_MISMATCH") => {
            "The transcript changed in the meantime. Try again."
        }
        Some("TRANSCRIPT_MISSING") => "Make captions or transcribe every clip first.",
        Some("OVERLAPPING_SPEECH" | "UNSAFE_CUT") => {
            "These words overlap other speech, so they cannot be cut on their own."
        }
        _ => return error,
    };
    anyhow::anyhow!("{said}")
}

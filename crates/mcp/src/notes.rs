//! What the rarer fields of an answer mean, said in `notes` of the answers that have them: a tool's description goes with
//! every request. A note names a tool only for work it calls for, as an agent of the panel gets every tool it reads about.

use serde_json::{Value, json};

use crate::{params::AnalysisKind, transcript::UnavailableKind};

fn add(answer: &mut Value, notes: Vec<&str>) {
    if !notes.is_empty() {
        answer["notes"] = json!(notes);
    }
}

/// Whether any clip, as a row or whole, has `field` with a value that `is` takes.
fn any_clip(state: &Value, field: &str, is: fn(&Value) -> bool) -> bool {
    let tracks = state["tracks"].as_array().into_iter().flatten();
    tracks
        .flat_map(|track| track["clips"].as_array())
        .flatten()
        .any(|clip| is(&clip[field]) || is(&clip["content"][field]) || is(&clip[4][field]))
}

pub(crate) fn state(state: &mut Value) {
    let any = |list: &str, field: &str| {
        state[list].as_array().into_iter().flatten().any(|one| !matches!(one[field], Value::Null | Value::Bool(false)))
    };
    let filled = |field: &str| state[field].as_array().is_some_and(|list| !list.is_empty());
    let notes = [
        (
            any("assets", "soundOnlyIn"),
            "soundOnlyIn: the file's sound is on that side only; updateClip mono plays it in both ears.",
        ),
        (
            !state["imported"].is_null(),
            "imported: the CapCut draft this was opened from and what did not come over; topic capcut.",
        ),
        (
            filled("timelines"),
            "timelines: everything else here is of the open one, or of the timeline you asked for; topic timelines.",
        ),
        (
            state["unlinked"] == true,
            "unlinked: the user unlinked the tracks, so trimClip, deleteClips, addClip, duplicateClip, freezeFrame and speed of main-track clips change the main track alone; topic edits.",
        ),
        (any("tracks", "locked"), "locked: the user locked the track, so no edit may change its clips; topic edits."),
        (
            filled("missing_fonts"),
            "missing_fonts: fonts of texts and covers that this computer does not have; that text is drawn in Inter.",
        ),
        (state["filtered"] == true, "duration_us, caption_stats and missing_fonts are of the whole timeline."),
        (
            any_clip(state, "speed", |speed| speed.as_f64() == Some(0.0)),
            "speed 0: a freeze frame, the frame at sourceInUs held without sound.",
        ),
        (
            any_clip(state, "reverse", |reverse| *reverse == true),
            "reverse: plays that part of the file from its end, sound included.",
        ),
        (
            any_clip(state, "ramp", |ramp| ramp.as_array().is_some_and(|ramp| !ramp.is_empty())),
            "ramp [{at, speed}]: the speed moves evenly between points along the clip, at 0 its start and 1 its end; speed is the ramp's average.",
        ),
    ];
    let notes = notes.into_iter().filter(|(has, _)| *has).map(|(_, note)| note).collect();
    add(state, notes);
}

/// `first`: this page begins with the first word, so it says what holds for every page.
pub(crate) fn transcript(answer: &mut Value, first: bool) {
    let filled = |field: &str| answer[field].as_array().is_some_and(|list| !list.is_empty());
    let kind = |kind: UnavailableKind| {
        first && answer["unavailable"].as_array().into_iter().flatten().any(|file| file["kind"] == json!(kind))
    };
    let notes = [
        (first && filled("unavailable"), "unavailable: files whose words cannot show; tell the user the reason."),
        (
            kind(UnavailableKind::Missing),
            "missing: the file is gone. Recognising it again does not help; relink_media brings its words and corrections back.",
        ),
        (
            kind(UnavailableKind::Changed),
            "changed: words of it were corrected, but no transcript matches the file now; transcribing it again recognises it anew.",
        ),
        (
            first && filled("names"),
            "names: how the user spells names they say, saved in the app (Settings › Models › Names). Recognition took them only as a hint, so a word that sounds like one but reads otherwise was probably misheard: check its sentence and correct the word in the transcript (topics cut, cut-steps and captions); leave an ordinary word that only looks alike.",
        ),
        (first && !answer["names_error"].is_null(), "names_error: why the user's saved names could not be read."),
        (
            filled("cuts"),
            "cuts: what cuts of the transcript, the user's too, took out and can still bring back, at_us where it lies now, between the words around it, on the page of the sentence after it; topic restore.",
        ),
        (
            !answer["cut_pauses"].is_null(),
            "cut_pauses: how many cut pauses of this page can come back; cut_pauses: true lists them in cuts with their ids.",
        ),
    ];
    let notes = notes.into_iter().filter(|(has, _)| *has).map(|(_, note)| note).collect();
    add(answer, notes);
}

/// What no topic of the guide explains.
pub(crate) fn analysis(kind: AnalysisKind, answer: &mut Value) {
    let notes = match kind {
        AnalysisKind::Loudness => vec![
            "dbfs: RMS per window_us from range_us[0] on; loudest [[at_us, dbfs]] in 0.1 s. integrated_lufs (null for silence) and true_peak_dbtp are of the whole file.",
        ],
        AnalysisKind::Beats => {
            let listed = !answer["analysis"]["first_listed"].is_null();
            let mut notes = vec![
                "bpm is folded into 78-160. confidence is 0..1; under 0.3 there is no steady beat to cut to. beats: how many; first_downbeat: index of the first that starts a 4/4 bar; beats before steady_from_us continue the grid back through an intro. drops [{beat, at_us, rise_db}], sections [{beat, at_us, level_db}].",
            ];
            if listed {
                notes.push("beats_us starts at index first_listed.");
            }
            notes
        }
        _ => Vec::new(),
    };
    add(answer, notes);
}

pub(crate) fn changes(answer: &mut Value) {
    if answer["skipped"].as_u64() > Some(0) {
        add(
            answer,
            vec![
                "skipped: frames looked at, one every candidate_every_us, that looked like one of the last four kept.",
            ],
        );
    }
}

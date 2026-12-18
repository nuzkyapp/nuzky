//! The main track's clips as get_cuts lists them: each with its source, the words heard over it and what is shown
//! above it.
use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::{Result, ensure};
use nuzky_engine::{
    Project,
    edit::MAIN_TRACK,
    model::{Clip, ClipContent, TrackKind},
    speech::TimelineWord,
};
use serde_json::{Value, json};

/// Every clip of the main track in timeline order, or the ones in `clip_ids`. A cut's words are the ones that start
/// within it, so each word belongs to one cut. Overlays are the clips of the shown picture and text tracks over it,
/// captions left out as they repeat the words.
pub(crate) fn list(project: &Project, words: &[TimelineWord], clip_ids: Option<&[String]>) -> Result<Vec<Value>> {
    let main = project.tracks.iter().find(|track| track.id == MAIN_TRACK);
    let mut clips: Vec<&Clip> = main.into_iter().flat_map(|track| &track.clips).collect();
    clips.sort_by_key(|clip| clip.start_us);
    for id in clip_ids.into_iter().flatten() {
        ensure!(clips.iter().any(|clip| &clip.id == id), "INVALID_ARGUMENTS: {id} is not a clip of the main track");
    }
    let overlays: Vec<_> = project
        .tracks
        .iter()
        .filter(|track| {
            track.id != MAIN_TRACK && track.kind != TrackKind::Audio && !track.hidden && !track.is_captions()
        })
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id.as_str(), clip)))
        .collect();
    let cuts = clips
        .iter()
        .enumerate()
        .filter(|(_, clip)| clip_ids.is_none_or(|ids| ids.contains(&clip.id)))
        .map(|(index, clip)| {
            let (start, end) = (clip.start_us, clip.end_us());
            let from = words.partition_point(|word| word.start_us < start);
            let to = words.partition_point(|word| word.start_us < end).max(from);
            let heard = &words[from..to];
            let mut cut = json!({
                "index": index,
                "clip_id": clip.id,
                "start_us": start,
                "end_us": end,
                "words": (!heard.is_empty()).then(|| [from, to - 1]),
                "text": heard.iter().map(|word| word.text.trim()).collect::<Vec<_>>().join(" "),
            });
            describe(project, clip, &mut cut);
            cut["overlays"] = overlays
                .iter()
                .filter(|(_, over)| over.start_us < end && over.end_us() > start)
                .map(|(track, over)| {
                    let mut overlay = json!({"clip_id": over.id, "track_id": track, "type": kind(&over.content),
                        "start_us": over.start_us, "end_us": over.end_us()});
                    describe(project, over, &mut overlay);
                    overlay
                })
                .collect();
            cut
        })
        .collect();
    Ok(cuts)
}

/// Changes whenever any listed cut does, so a cursor of an older list is refused.
pub(crate) fn fingerprint(cuts: &[Value]) -> String {
    let mut hash = DefaultHasher::new();
    for cut in cuts {
        cut.to_string().hash(&mut hash);
    }
    format!("{:016x}", hash.finish())
}

fn kind(content: &ClipContent) -> &'static str {
    match content {
        ClipContent::Media { .. } => "media",
        ClipContent::Text { .. } => "text",
        ClipContent::Adjustment { .. } => "adjustment",
        ClipContent::Shape { .. } => "shape",
        ClipContent::Graphic { .. } => "graphic",
    }
}

/// The file a media clip plays and the part of it, or the words a text clip shows.
fn describe(project: &Project, clip: &Clip, into: &mut Value) {
    match &clip.content {
        ClipContent::Media { asset_id, source_in_us, speed, .. } => {
            into["asset_id"] = json!(asset_id);
            into["asset_name"] = json!(project.assets.iter().find(|asset| &asset.id == asset_id).map(|a| &a.name));
            into["source_in_us"] = json!(source_in_us);
            into["source_out_us"] = json!(source_in_us + (clip.duration_us as f64 * f64::from(*speed)).round() as i64);
        }
        ClipContent::Text { text, .. } => into["text"] = json!(text),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::{edit::EditCmd, speech::map_words};

    #[test]
    fn every_word_belongs_to_the_cut_it_starts_in_and_overlays_leave_out_captions_hidden_tracks_and_sound() {
        let (mut project, sources) = crate::transcript::tests::fixture();
        for at_us in [4_000_000, 300_000] {
            let clip_id = project.tracks[0].clips[0].id.clone();
            project.apply(EditCmd::SplitClip { clip_id, at_us }).unwrap();
        }
        let words = map_words(&project, &sources);
        let main: Vec<String> = project.tracks[0].clips.iter().map(|clip| clip.id.clone()).collect();
        for (track, name, kind, hidden) in [
            ("titles", "Text", TrackKind::Text, false),
            ("captions", nuzky_engine::model::CAPTIONS_TRACK, TrackKind::Text, false),
            ("hidden", "Text", TrackKind::Text, true),
            ("music", "Music", TrackKind::Audio, false),
        ] {
            let content = serde_json::from_value(match kind {
                TrackKind::Audio => json!({"type": "media", "assetId": "talk", "sourceInUs": 0}),
                _ => json!({"type": "text", "text": track, "style": {"fontSize": 64, "color": "#fff"}}),
            })
            .unwrap();
            project.tracks.push(nuzky_engine::model::Track {
                id: track.into(),
                kind,
                name: name.into(),
                muted: false,
                hidden,
                keep_in_place: false,
                locked: false,
                clips: vec![Clip::new(format!("{track}-clip"), 3_000_000, 2_000_000, content)],
                translation: None,
            });
        }
        let cuts = list(&project, &words, None).unwrap();
        assert_eq!(cuts.iter().map(|cut| cut["clip_id"].as_str().unwrap()).collect::<Vec<_>>(), main);
        assert_eq!(cuts[0]["words"], Value::Null, "the opening cut is before the first word");
        assert_eq!(cuts[0]["text"], "");
        assert_eq!(cuts[0]["overlays"], json!([]));
        assert_eq!(cuts[1]["words"], json!([0, 3]));
        assert_eq!(cuts[1]["text"], "word0 word1 word2. word3");
        assert_eq!(cuts[2]["words"], json!([4, 7]));
        assert_eq!(cuts[2]["source_in_us"], 4_000_000);
        assert_eq!(cuts[2]["source_out_us"], 10_000_000);
        assert!(cuts.iter().all(|cut| cut["asset_name"] == "talk"));
        for cut in &cuts[1..] {
            let overlays = cut["overlays"].as_array().unwrap();
            assert_eq!(overlays.len(), 1, "{cut}");
            assert_eq!(
                overlays[0],
                json!({"clip_id": "titles-clip", "track_id": "titles", "type": "text",
                "start_us": 3_000_000, "end_us": 5_000_000, "text": "titles"})
            );
        }
        let picked = list(&project, &words, Some(&main[2..])).unwrap();
        assert_eq!(picked, cuts[2..]);
        let error = list(&project, &words, Some(&["titles-clip".into()])).unwrap_err().to_string();
        assert!(error.starts_with("INVALID_ARGUMENTS"), "{error}");
        assert_ne!(fingerprint(&cuts), fingerprint(&picked));
    }
}

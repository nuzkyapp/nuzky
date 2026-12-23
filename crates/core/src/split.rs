//! Splitting the sound of clips into voice and background: getting the model, splitting their files, which takes a while
//! for a long one, and only then changing the project, as one undo step.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use nuzky_analysis::models_dir;
use nuzky_engine::audio::has_audio;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::model::{Asset, Clip, ClipContent, Project, Stem, Track};
use nuzky_mcp::transcript::download_failed;
use nuzky_mcp::vision_models::download_models;
use nuzky_session::{SessionState, Stamp};
use nuzky_vision::models::{self, SEPARATION};

use crate::jobs::{Open, Report, check_cancelled};

/// Clips and their tracks.
fn placed(project: &Project) -> impl Iterator<Item = (&Track, &Clip)> {
    project.tracks.iter().flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
}

/// The file of a clip whose sound is whole and heard.
fn whole(clip: &Clip) -> Option<&str> {
    match &clip.content {
        ClipContent::Media { asset_id, stem: Stem::Full, volume, .. } if *volume > 0.0 => Some(asset_id),
        _ => None,
    }
}

/// The clips of `now` to split for `asked` in `before`: those, and the pieces they were cut into meanwhile.
fn to_split(before: &Project, asked: &[String], now: &Project) -> Vec<String> {
    let known: HashSet<&str> = placed(before).map(|(_, clip)| clip.id.as_str()).collect();
    let sources: HashSet<(&str, &str)> = placed(before)
        .filter(|(_, clip)| asked.contains(&clip.id))
        .filter_map(|(track, clip)| Some((track.id.as_str(), whole(clip)?)))
        .collect();
    placed(now)
        .filter(|(track, clip)| {
            let piece = |asset| !known.contains(clip.id.as_str()) && sources.contains(&(track.id.as_str(), asset));
            whole(clip).is_some_and(|asset| asked.contains(&clip.id) || piece(asset))
        })
        .map(|(_, clip)| clip.id.clone())
        .collect()
}

/// Downloads the model that finds the voice when it is not there.
pub fn get_model(cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    nuzky_engine::stems::available()?;
    nuzky_vision::runtime::require()?;
    if models::missing(SEPARATION, &models_dir()).is_empty() {
        return Ok(());
    }
    let (label, phase) = crate::vision::set_label(Some("separation"));
    download_models(SEPARATION, false, phase, cancel, |value, phase| report(value, Some(phase)))
        .map_err(|error| download_failed(error, &label.to_lowercase()))
}

/// Splits the sound an export of `project` plays split and that is not split on this computer yet.
pub fn split_missing(project: &Project, cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    let files = nuzky_engine::stems::missing(cache, project);
    if files.is_empty() { Ok(()) } else { split_files(&files, cache, cancel, report) }
}

fn split_files(files: &[&Asset], cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    get_model(cancel, &mut *report)?;
    for (index, asset) in files.iter().enumerate() {
        nuzky_engine::stems::ensure_stem(cache, asset, Stem::Voice, |part| {
            check_cancelled(cancel)?;
            report((index as f32 + part) / files.len() as f32, Some("Splitting voice and background"));
            Ok(())
        })?;
    }
    check_cancelled(cancel)
}

/// Splits the sound of the clips `clip_ids` of the project of `view` into clips of the voice and the background.
/// Editing goes on meanwhile: a clip cut into pieces is split piece by piece. Answers the step to undo and the clips it
/// made, a voice and its background after each other.
pub fn split_sound(
    open: &impl Open,
    view: &SessionState,
    clip_ids: &[String],
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<(Stamp, Vec<String>)> {
    let files: HashSet<&str> = placed(&view.project)
        .filter(|(_, clip)| clip_ids.contains(&clip.id))
        .filter_map(|(_, clip)| whole(clip))
        .collect();
    let files: Vec<_> = view.project.assets.iter().filter(|a| has_audio(a) && files.contains(a.id.as_str())).collect();
    anyhow::ensure!(!files.is_empty(), "This clip has no sound to split");
    split_files(&files, cache, cancel, report)?;
    let edited = open.edit("Another project was opened, so the sound was not split.", &mut |host| {
        let now = host.session.state_on(open.timeline())?.project;
        let clips = to_split(&view.project, clip_ids, &now);
        anyhow::ensure!(!clips.is_empty(), "The clip is no longer there, so its sound was not split");
        let commands = clips.into_iter().map(|clip_id| EditCmd::SplitSound { clip_id }).collect();
        host.session.edit(commands, None, view.same_timeline())
    })?;
    Ok((edited.stamp, edited.outcome.select))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clip is cut while its file is being split, and another clip of the file, not asked for, stays whole.
    #[test]
    fn a_clip_cut_meanwhile_is_split_piece_by_piece() {
        let mut before = Project::new("cut");
        let asset = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4", "kind": "video",
            "durationUs": 4_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true});
        before.apply(EditCmd::AddAssets { assets: vec![serde_json::from_value(asset).unwrap()] }).unwrap();
        for _ in 0..2 {
            before.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        }
        let asked = [before.tracks[0].clips[0].id.clone()];
        let mut now = before.clone();
        now.apply(EditCmd::SplitClip { clip_id: asked[0].clone(), at_us: 1_000_000 }).unwrap();
        let pieces: Vec<_> = now.tracks[0].clips[..2].iter().map(|c| c.id.clone()).collect();
        assert_eq!(to_split(&before, &asked, &now), pieces);
        now.apply(EditCmd::DeleteClips { clip_ids: pieces }).unwrap();
        assert!(to_split(&before, &asked, &now).is_empty());
    }
}

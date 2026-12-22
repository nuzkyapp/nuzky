//! Where nothing moves on the main track, so an agent cuts the idle parts of a screen recording without speech without
//! having to find them from frames it samples, between which a line of text can come and go.
use std::collections::HashMap;

use anyhow::{Result, ensure};
use nuzky_analysis::{Range, STILL_US, still_ranges_cancellable};
use nuzky_engine::{
    Project,
    model::{Asset, AssetKind, Clip, ClipContent},
    retime::Retime,
};
use serde_json::{Value, json};

/// Parts an answer lists, the longest ones; an hour with more is left to a second look once these are cut.
const PARTS: usize = 300;

fn clips(project: &Project) -> Vec<(&Clip, &Asset)> {
    project
        .tracks
        .iter()
        .filter(|track| track.id == "main")
        .flat_map(|track| &track.clips)
        .filter(|clip| !clip.is_freeze())
        .filter_map(|clip| {
            let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
            Some((clip, project.asset(asset_id).filter(|asset| asset.kind == AssetKind::Video)?))
        })
        .collect()
}

pub fn check(project: &Project) -> Result<()> {
    let clips = clips(project);
    ensure!(!clips.is_empty(), "INVALID_ARGUMENTS: still reads the main track's videos, and there are none");
    let missing = clips.iter().find(|(_, asset)| !std::path::Path::new(&asset.path).is_file());
    ensure!(missing.is_none(), "MEDIA_MISSING: {}", missing.map_or("", |(_, asset)| asset.path.as_str()));
    Ok(())
}

pub fn find(project: &Project, cancelled: &dyn Fn() -> bool, progress: &dyn Fn(f32)) -> Result<Value> {
    let clips = clips(project);
    let mut assets: Vec<&Asset> = Vec::new();
    for (_, asset) in &clips {
        if !assets.iter().any(|a| a.id == asset.id) {
            assets.push(asset);
        }
    }
    let mut found: HashMap<&str, Vec<Range>> = HashMap::new();
    for (i, asset) in assets.iter().enumerate() {
        let ranges =
            still_ranges_cancellable(asset, cancelled, |done| progress((i as f32 + done) / assets.len() as f32))?;
        found.insert(&asset.id, ranges);
    }
    let mut parts: Vec<Range> =
        clips.iter().flat_map(|(clip, asset)| on_timeline(clip, &found[asset.id.as_str()])).collect();
    parts.sort_by_key(|part| part.start_us - part.end_us);
    let shorter_left_out = parts.split_off(parts.len().min(PARTS)).len();
    parts.sort_by_key(|part| part.start_us);
    let total: i64 = parts.iter().map(|part| part.end_us - part.start_us).sum();
    let still: Vec<Value> = parts.iter().map(|part| json!([part.start_us, part.end_us])).collect();
    Ok(json!({"still": still, "still_us": total, "shorter_left_out": shorter_left_out}))
}

/// The stretches of the file that the clip plays, where it plays them, through its speed, ramp and direction.
fn on_timeline(clip: &Clip, ranges: &[Range]) -> Vec<Range> {
    let Some(map) = Retime::of(clip) else { return Vec::new() };
    let at = |source_us: i64| {
        (clip.start_us + map.offset_of(source_us as f64).round() as i64).clamp(clip.start_us, clip.end_us())
    };
    ranges
        .iter()
        .map(|range| (at(range.start_us), at(range.end_us)))
        .map(|(a, b)| Range { start_us: a.min(b), end_us: a.max(b) })
        .filter(|range| range.end_us - range.start_us >= STILL_US)
        .collect()
}

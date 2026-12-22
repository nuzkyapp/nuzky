//! What the picture's tools ask besides edits: following what the user boxed in a video, and which files still wait
//! for their person or eyes to be found.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use nuzky_engine::model::Asset;
use serde_json::{Value, json};

use crate::App;
use crate::args::{Area, Args};
use crate::jobs;
use crate::open::Open;
use crate::vision::Opened;

pub const AREA: Area = Area { free, app, project };

fn free(_: &str, _: &Args) -> Option<Result<Value>> {
    None
}

fn app(_: &str, _: &Args, _: &mut App) -> Option<Result<Value>> {
    None
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "follow" => follow(args, open),
        "peopleMissing" => people_missing(open, cache),
        _ => return None,
    })
}

/// Follows `region` (left, top, width and height in fractions of the upright picture of the video clip `clipId`) from
/// `atUs` through the clip and places the clip to keep it in the frame, as one undo step.
fn follow(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let (clip_id, at_us, region) = (args.text("clipId")?, args.int("atUs")?, args.read::<[f32; 4]>("region")?);
    let view = open.host.session.state()?;
    let opened = Opened(open.host.clone());
    jobs::spawn("follow", move |cancel, report| {
        let report = &mut |part, phase: Option<&str>| report(part, phase.unwrap_or_default());
        let placed = nuzky_core::vision::follow(&opened, &view, &clip_id, at_us, region, cancel, report)?;
        let step = placed.step.map(|stamp| stamp.revision);
        let found = placed.found;
        Ok(json!({
            "keyframes": found.keyframes, "foundUs": found.found_us, "lostUs": found.lost_us, "revision": step,
        }))
    })
}

/// The paths of the files whose clips with a background wait for their person (`matte`), and of those whose clips with
/// eye contact wait for their eyes (`eyes`), whether or not a job works on them now; and of the files with a background
/// in which no person was found (`nobody`).
fn people_missing(open: &Open, cache: &Path) -> Result<Value> {
    let project = open.project()?;
    let paths = |missing: Vec<(Asset, BTreeSet<i64>)>| -> Vec<String> {
        missing.into_iter().map(|(asset, _)| asset.path).collect()
    };
    let mut nobody = nuzky_engine::matte::needed(&project);
    nobody.retain(|(asset, _)| nuzky_engine::matte::nobody(cache, &asset.path));
    Ok(json!({
        "nobody": paths(nobody),
        "matte": paths(nuzky_engine::matte::missing(cache, &project)),
        "eyes": paths(nuzky_engine::eyes::missing(cache, &project)),
    }))
}

//! What the picture's tools ask besides edits: following what the user boxed in a video, and which files still wait
//! for their person or eyes to be found.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use nuzky_engine::Project;
use nuzky_engine::key;
use nuzky_engine::model::Asset;
use nuzky_preview::Msg;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::jobs;
use crate::open::Open;
use crate::vision::Opened;

pub const AREA: Area = Area { free: |_, _| None, app: |_, _, _| None, project };

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "follow" => follow(args, open),
        "peopleMissing" => people_missing(open, cache),
        "unkeyed" => args.read("clipId").and_then(|clip_id: Option<String>| {
            open.preview(Msg::Unkeyed(clip_id.map(|clip_id| nuzky_engine::Whole {
                clip_id,
                steady: args.flag("steady"),
                turns: None,
            })))
        }),
        "findScreens" => args.read("clipIds").and_then(|ids: Vec<String>| {
            look_at_clips(args, open, cache, move |cache, project| {
                ids.iter()
                    .map(|id| key::find_screen(cache, project, id))
                    .collect::<Result<Vec<_>>>()
                    .map(|found| json!(found))
            })
        }),
        "pickScreen" => pick_screen(args, open, cache),
        "stabilizing" => args.read("clipIds").and_then(|ids: Vec<String>| {
            look_at_clips(args, open, cache, move |cache, project| {
                Ok(json!(nuzky_core::vision::stabilizing(project, cache, &ids)))
            })
        }),
        _ => return None,
    })
}

/// Follows `region` (left, top, width and height in fractions of the upright picture of the video clip `clipId`) from
/// `atUs` through the clip and places the clip to keep it in the frame, as one undo step.
fn follow(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let (clip_id, at_us, region) = (args.text("clipId")?, args.int("atUs")?, args.read::<[f32; 4]>("region")?);
    let view = open.host.session.state()?;
    let opened = Opened::of(open.host.clone());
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

/// The colour of the clip `clipId` as recorded around `at`, a point of its whole upright picture from 0 to 1 each way.
fn pick_screen(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (clip_id, t_us, at) = (args.text("clipId")?.to_owned(), args.int("tUs")?, args.read::<[f32; 2]>("at")?);
    look_at_clips(args, open, cache, move |cache, project| {
        key::pick_color(cache, project, &clip_id, t_us, at).map(|color| json!(color))
    })
}

/// Reading a clip's frames or its camera's motion takes a while, so it is a job.
fn look_at_clips(
    args: &Args,
    open: &Open,
    cache: &Path,
    look: impl FnOnce(&Path, &Project) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let (cache, project) = (cache.to_owned(), open.project()?);
    jobs::spawn("library", move |_, _| look(&cache, &project))
}

/// The paths of the files whose clips with a background wait for their person (`matte`), and of those whose clips with
/// eye contact wait for their eyes (`eyes`) stabilized ones for their camera's motion (`stabilize`) or an object to be followed through them (`object`), whether or not
/// a job works on them now; and of the files with a background in which no person was found (`nobody`).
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
        "stabilize": paths(nuzky_engine::stabilize::missing(cache, &project)),
        "object": nuzky_engine::object::missing(cache, &project).into_iter().map(|(asset, _)| asset.path).collect::<Vec<_>>(),
    }))
}

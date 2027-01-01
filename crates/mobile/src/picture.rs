//! What the picture's tools ask besides edits: following what the user boxed in a video, what the brush selects of an
//! object, and which files still wait for their person, eyes or object to be found.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use nuzky_core::thumbs::png_url;
use nuzky_engine::Project;
use nuzky_engine::key;
use nuzky_engine::model::{Asset, CutoutMark};
use nuzky_preview::Msg;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::jobs;
use crate::open::Open;
use crate::vision::Opened;

pub const AREA: Area = Area { free, app: |_, _, _| None, project };

fn free(method: &str, _: &Args) -> Option<Result<Value>> {
    Some(match method {
        // The brush was put away. A look that still runs holds the model, so this waits on a thread of its own.
        "stopLookingAtObjects" => {
            std::thread::spawn(nuzky_vision::object::stop_looking);
            Ok(Value::Null)
        }
        _ => return None,
    })
}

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
        "lookAtObject" => look_at_object(args, open, cache),
        "followingObject" => following_object(args, open, cache),
        "followObjectAgain" => args.text("path").and_then(|path| {
            open.shared.skipped.follow_again(&path);
            crate::prepare::start(&open.shared.skipped, &open.engine, &open.project()?, cache);
            Ok(Value::Null)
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

/// What `mark` of the brush selects in the picture of the clip `clipId` at `tUs`, or what the clip has there without one:
/// the look and `picture`, which darkens the rest of the clip's whole upright picture, or null when nothing is selected.
fn look_at_object(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    crate::vision::require_object_memory()?;
    let (clip_id, t_us) = (args.text("clipId")?, args.int("tUs")?);
    let mark = args.read::<Option<CutoutMark>>("mark")?;
    let (cache, project) = (cache.to_owned(), open.project()?);
    jobs::spawn("objectLook", move |cancel, _| {
        let (look, alpha) = nuzky_core::vision::look_at_object(&project, &cache, &clip_id, t_us, mark, cancel)?;
        let found = alpha.iter().any(|a| *a > 127);
        let picture = found.then(|| png_url(&selection(&alpha, look.width), look.width, look.height)).transpose()?;
        Ok(json!({ "look": look, "picture": picture }))
    })
}

/// How dark what is not selected gets, and the line around what is, as the desktop's brush draws them.
const DIM: u32 = 150;
const LINE: [u8; 4] = [255, 255, 255, 235];

/// The outline `alpha` of a picture `width` across as RGBA over it: dark outside, with a white line around it, so a dark
/// object on a dark ground reads too.
fn selection(alpha: &[u8], width: u32) -> Vec<u8> {
    let w = width as usize;
    let h = alpha.len() / w;
    let line = (w.max(h) / 480).max(1);
    let on = |x: usize, y: usize| alpha[y.min(h - 1) * w + x.min(w - 1)] > 127;
    let mut picture = Vec::with_capacity(alpha.len() * 4);
    for (i, a) in alpha.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let beside =
            || on(x.saturating_sub(line), y) || on(x + line, y) || on(x, y.saturating_sub(line)) || on(x, y + line);
        let dark = (DIM * (255 - u32::from(*a)) / 255) as u8;
        picture.extend(if *a <= 127 && beside() { LINE } else { [0, 0, 0, dark] });
    }
    picture
}

/// How far following the object of the clip `clipId` is and where it needs a look.
fn following_object(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (clip_id, stopped) = (args.text("clipId")?, open.shared.skipped.objects());
    look_at_clips(args, open, cache, move |cache, project| {
        Ok(json!(nuzky_core::vision::following(project, cache, &[clip_id], &stopped)))
    })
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

//! Reels from a long video: the projects that hold moments, finding them without an AI, moving a moment's start and end
//! to any word, and making the ones the user picked projects of their own beside it, as the desktop does
//! (`nuzky_core::reels`), and exporting them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result, ensure};
use nuzky_core::export::{Export, Without};
use nuzky_core::transcript;
use nuzky_engine::model::ReelStatus;
use nuzky_mcp::reels::{Finish, Framing};
use nuzky_session::host::Host;
use nuzky_session::store;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::Open;
use crate::vision::Opened;
use crate::work::{check_space, encoder, prepare_export};
use crate::{App, jobs, open, words};

pub const AREA: Area = Area { free, app, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "reelSources" => args.read("paths").and_then(sources),
        _ => return None,
    })
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "exportReels" => export(app, args),
        "findReels" => find(app, args),
        "makeReels" => make(app, args),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, _: &Path) -> Option<Result<Value>> {
    Some(match method {
        "reelBounds" => bounds(args, open),
        _ => return None,
    })
}

const SWITCHED: &str = "Another project was opened, so the reels were not made.";

/// Which of the projects `paths` hold moments found earlier or reels made of them, and how many of each. It reads every
/// project, so it is a job.
fn sources(paths: Vec<PathBuf>) -> Result<Value> {
    jobs::spawn("library", move |cancel, _| {
        let mut held = Vec::new();
        for path in paths {
            jobs::check(cancel)?;
            let Ok(project) = store::load(&path) else { continue };
            let found = project.reel_candidates.len();
            let made = project.reel_candidates.iter().filter(|c| c.status == ReelStatus::Made).count();
            if found > 0 {
                held.push(json!({ "path": path, "moments": found - made, "made": made }));
            }
        }
        Ok(json!(held))
    })
}

/// The moment `id` moved to start at word `from` and end at word `to`, with how long it is once cut. The shell makes the
/// edit of it.
fn bounds(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let (id, from, to) = (args.text("id")?, args.read("from")?, args.read("to")?);
    words::reading(open, transcript::explain, move |host| nuzky_core::reels::bounds(host, &id, from, to))
}

/// Finds moments in the words and sound of the open video without an AI, as the desktop does, and puts them in the place
/// of those not made yet, as one undo step. Answers how many there are.
fn find(app: &App, args: &Args) -> Result<Value> {
    let open = app.open.as_ref().context("No project is open")?;
    open.check_epoch(args.epoch())?;
    let view = open.host.session.state()?;
    ensure!(view.open_run.is_none(), "RUN_ACTIVE: The AI is editing this video. Try again when it's done.");
    let (transcripts, cache) = (open.host.transcripts.clone(), open.host.cache_dir.clone());
    let opened = Opened::of(open.host.clone());
    jobs::spawn("reels-find", move |cancel, report| {
        let stop = || cancel.load(Ordering::Relaxed);
        let found = nuzky_core::reels::find(&opened, &view, (&transcripts, &cache), &stop, &mut |part, phase| {
            report(part, phase.unwrap_or_default());
        })?;
        Ok(json!(found))
    })
}

/// Writes a project for each moment in `ids`, filling 9:16 as `framing` says, then marks them made in the long video as
/// one undo step; when that is refused, the reels written go again. They join the collection of the long video.
fn make(app: &App, args: &Args) -> Result<Value> {
    let open = app.open.as_ref().context("No project is open")?;
    open.check_epoch(args.epoch())?;
    let ids = args.read::<Vec<String>>("ids")?;
    let look = (args.read::<Framing>("framing")?, args.read::<Finish>("finish")?);
    let view = open.host.session.state()?;
    ensure!(view.open_run.is_none(), "RUN_ACTIVE: The AI is editing this video. Try again when it's done.");
    let (source, library) = (Arc::downgrade(&open.host), app.library.clone());
    jobs::spawn("reels", move |cancel, report| {
        let host = source.upgrade().context(SWITCHED)?;
        let count = ids.len();
        let made = nuzky_core::reels::make(
            &host,
            &view,
            &ids,
            look,
            &mut |i| {
                jobs::check(cancel)?;
                report(i as f32 / count as f32, &format!("Making reel {} of {count}", i + 1));
                Ok(())
            },
            &|| cancel.load(Ordering::Relaxed),
            |edits, expect| {
                jobs::check(cancel)?;
                ensure!(crate::is_open(&host), SWITCHED);
                host.session.edit(edits, None, expect).map(|_| ())
            },
        )?;
        if let Err(error) = library.remember_reels(&host.session.path(), &made) {
            log::warn!("putting the reels in their video's collection: {error:#}");
        }
        Ok(json!({ "reels": made }))
    })
}

/// A reel to export: its project and the video it becomes.
#[derive(Deserialize)]
struct Exported {
    path: PathBuf,
    out: PathBuf,
}

/// Exports the projects `reels` one after another as one job, so the batch goes on after the user leaves, counting
/// them in its phase. The projects are read as they are now and stay closed. A video that is done stays when a later
/// one fails or the user stops. Answers what they were drawn without.
fn export(app: &App, args: &Args) -> Result<Value> {
    let reels: Vec<Exported> = args.read("reels")?;
    ensure!(!reels.is_empty(), "There is no reel to export.");
    let resolution = args.0["resolution"].as_u64().map(|side| side as u32);
    let mut exports: Vec<(Export, u64)> = Vec::new();
    for reel in reels {
        let export = match open::at(app, &reel.path) {
            Some(open) => prepare_export(&open.host, reel.out, resolution)?,
            None => {
                open::wait_released(&reel.path);
                let host = Host::new(store::open(&reel.path, None)?, app.cache.clone())?;
                prepare_export(&host, reel.out, resolution)?
            }
        };
        exports.push(export);
    }
    check_space(&exports[0].0.out, exports.iter().map(|(_, need)| need).sum())?;
    let cache = app.cache.clone();
    let id = nuzky_engine::edit::new_id();
    let work = move |cancel: &std::sync::atomic::AtomicBool, report: jobs::Report| {
        let count = exports.len();
        let total = exports.iter().map(|(export, _)| export.project.duration_us()).sum::<i64>().max(1) as f32;
        let mut done = 0;
        let mut without = Without::default();
        for (index, (export, _)) in exports.into_iter().enumerate() {
            let length = export.project.duration_us();
            let phase = if count > 1 { format!("{} of {count}", index + 1) } else { String::new() };
            let _encoder = encoder(cancel, report)?;
            let report = &mut |part: f32, _: Option<&str>| report((done as f32 + part * length as f32) / total, &phase);
            without.add(export.run(&cache, cancel, report, || {})?.without);
            done += length;
        }
        Ok(json!(without))
    };
    jobs::spawn_as(format!("export:{id}"), format!("exportReels:{id}"), "exportReels", work, || {})
}

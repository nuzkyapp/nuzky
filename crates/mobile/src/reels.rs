//! Reels from a long video: the moments the user picked become their own projects beside it, as the desktop's
//! Make reels makes them (`nuzky_core::reels`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result, ensure};
use nuzky_core::export::Export;
use nuzky_core::library::Library;
use nuzky_mcp::reels::{Finish, Framing};
use nuzky_session::host::Host;
use nuzky_session::store;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::args::Args;
use crate::work::{check_space, encoder, prepare_export};
use crate::{App, jobs, open};

const SWITCHED: &str = "Another project was opened, so the reels were not made.";

/// Writes a project for each moment in `ids`, then marks them made in the long video as one undo step; when that is
/// refused, the reels written go again. They join the collection of the long video.
pub fn make(host: &Arc<Host>, library: &Arc<Library>, ids: Vec<String>, finish: Finish) -> Result<Value> {
    let view = host.session.state()?;
    ensure!(view.open_run.is_none(), "RUN_ACTIVE: The AI is editing this video. Try again when it's done.");
    let (source, library) = (Arc::downgrade(host), library.clone());
    jobs::spawn("reels", move |cancel, report| {
        let host = source.upgrade().context(SWITCHED)?;
        let count = ids.len();
        let made = nuzky_core::reels::make(
            &host,
            &view,
            &ids,
            (Framing::Crop, finish),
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
/// one fails or the user stops.
pub fn export(app: &mut App, args: &Args) -> Result<Value> {
    let reels: Vec<Exported> = args.read("reels")?;
    ensure!(!reels.is_empty(), "There is no reel to export.");
    let settings = args.export_settings()?;
    let mut exports: Vec<(Export, u64)> = Vec::new();
    for reel in reels {
        let export = match open::at(app, &reel.path) {
            Some(open) => prepare_export(&open.host, reel.out, settings)?,
            None => {
                open::wait_released(&reel.path);
                let host = Host::new(store::open(&reel.path, None)?, app.cache.clone())?;
                prepare_export(&host, reel.out, settings)?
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
        for (index, (export, _)) in exports.into_iter().enumerate() {
            let length = export.project.duration_us();
            let phase = if count > 1 { format!("{} of {count}", index + 1) } else { String::new() };
            let _encoder = encoder(cancel, report)?;
            let report = &mut |part: f32, _: Option<&str>| report((done as f32 + part * length as f32) / total, &phase);
            export.run(&cache, cancel, report, || {})?;
            done += length;
        }
        Ok(Value::Null)
    };
    jobs::spawn_as(format!("export:{id}"), format!("exportReels:{id}"), "exportReels", work, || {})
}

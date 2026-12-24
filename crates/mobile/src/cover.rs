//! Covers and YouTube thumbnails: a cover as the editor shows it, drawn by the export's own renderer, and the jobs that
//! pick its frame, cut the person out of it and write it to a file.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Error, Result, bail};
use nuzky_core::cover::{self, CoverExport, Covers, MaskOf};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{Thumbnail, ThumbnailFormat};
use nuzky_vision::models;
use serde_json::{Value, json};

use crate::App;
use crate::args::{Area, Args};
use crate::jobs;
use crate::open::Open;
use crate::vision;
use crate::work::write_png;

pub const AREA: Area = Area { free, app, project };

fn free(_: &str, _: &Args) -> Option<Result<Value>> {
    None
}

fn app(_: &str, _: &Args, _: &mut App) -> Option<Result<Value>> {
    None
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let work = match method {
        "cover" => picture,
        "coverMask" => mask,
        "coverPick" => pick,
        "exportCover" => export,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| work(args, open, cache)))
}

static COVERS: Mutex<Option<Covers>> = Mutex::new(None);

/// Gives back the memory drawing covers keeps, unless one is drawn right now; the next one makes it again.
pub fn forget_renderer() {
    if let Ok(mut covers) = COVERS.try_lock() {
        *covers = None;
    }
}

/// The cover `thumbnail` of the open project `width` pixels wide as the export draws it: its `CoverView`, with the PNG
/// in the cache as `path`. It need not be in the project yet, as while a finger moves a text. `tile` is the timeline's
/// small one, kept beside the editor's. When the cover cuts the person out and their mask is not made yet (`mask` makes
/// it), it is drawn without, as on the desktop, and `maskMissing` says so.
fn picture(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (project, thumbnail) = (open.project()?, args.read::<Thumbnail>("thumbnail")?);
    let width = u32::try_from(args.int("width")?)?;
    let cache = cache.to_owned();
    let dir = cache.join(if args.flag("tile") { "cover-tile" } else { "covers" });
    jobs::spawn("cover", move |_, _| {
        let format = thumbnail.format;
        let project = cover::with_draft(project, format, thumbnail)?;
        let (view, rgba) =
            COVERS.lock().unwrap().get_or_insert_with(Covers::default).view(&project, format, width, true, &cache)?;
        std::fs::create_dir_all(&dir)?;
        forget_older(&dir)?;
        let path = dir.join(format!("{}.png", new_id()));
        write_png(&path, view.width, view.height, &rgba)?;
        let mut shown = serde_json::to_value(&view)?;
        shown["path"] = json!(path);
        Ok(shown)
    })
}

/// Deletes the pictures in `dir` but the last one, which the app may still be reading.
fn forget_older(dir: &Path) -> Result<()> {
    let mut drawn: Vec<_> = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    drawn.sort();
    drawn.pop();
    for (_, old) in drawn {
        std::fs::remove_file(old).ok();
    }
    Ok(())
}

/// Cuts the person out of the timeline's frame at `timeUs`, or of the project image `image` a cover is made from,
/// into the cache, where `picture` finds the mask.
fn mask(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let project = open.project()?;
    cover::check_project(&project)?;
    let of = match args.maybe_text("image") {
        Some(id) => MaskOf::Image(id.to_owned()),
        None => MaskOf::Frame(args.int("timeUs")?),
    };
    cover::check_mask(&project, &of).map_err(Error::msg)?;
    let cache = cache.to_owned();
    jobs::spawn("cover-mask", move |cancel, report| {
        vision::get(models::MASK, cancel, report)?;
        cover::mask(&project, &of, (&cache, false), cancel, &mut |p, phase| report(p, phase.unwrap_or_default()))
    })
}

/// The frames of the whole timeline that suit a cover of `format` best, best first, each with a small picture in
/// the cache.
fn pick(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (project, format) = (open.project()?, args.read::<ThumbnailFormat>("format")?);
    cover::check_project(&project)?;
    if let Some(name) = cover::missing(&project, None).first() {
        bail!("MEDIA_MISSING: {name}");
    }
    let cache = cache.to_owned();
    jobs::spawn("cover-pick", move |cancel, report| {
        vision::get(models::FRAMES, cancel, report)?;
        let dir = cache.join("cover-picks");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir)?;
        let mut still = |w, h, rgba: Vec<u8>| {
            let path = dir.join(format!("{}.png", new_id()));
            write_png(&path, w, h, &rgba)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        Ok(json!(cover::pick(&project, format, (&cache, false), cancel, report, &mut still)?))
    })
}

/// The project's cover in `format` at its full size as the PNG or JPEG the ending of `path` names, checked and drawn as
/// the desktop exports it.
fn export(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let path = PathBuf::from(args.text("path")?);
    let export = CoverExport::prepare(open.project()?, args.read("format")?, path, false).map_err(Error::msg)?;
    let cache = cache.to_owned();
    jobs::spawn("cover-export", move |cancel, report| {
        let written = export.run(&cache, cancel, &mut |p, phase| report(p, phase.unwrap_or_default()))?;
        let (rendered, bytes) = (written.rendered, written.bytes);
        Ok(json!({ "path": export.out, "bytes": bytes, "width": rendered.width, "height": rendered.height,
            "note": written.note }))
    })
}

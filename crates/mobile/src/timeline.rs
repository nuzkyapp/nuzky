//! What the timeline asks: its pictures, how an edit under the finger would look, the layers a tap lands on, and the
//! steps and versions to go back to.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};
use nuzky_core::timeline;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::model::Asset;
use nuzky_engine::text::TextRenderer;
use nuzky_preview::Msg;
use nuzky_session::{Target, store};
use serde_json::{Value, json};

use crate::App;
use crate::args::{Area, Args};
use crate::jobs;
use crate::look::TEXT;
use crate::open::Open;
use crate::work::write_png;

pub const AREA: Area = Area { free, app, project };

fn free(_: &str, _: &Args) -> Option<Result<Value>> {
    None
}

fn app(_: &str, _: &Args, _: &mut App) -> Option<Result<Value>> {
    None
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "previewEdits" => preview_edits(args, open),
        "layers" => layers(args, open),
        "filmstrip" => filmstrip(args, open, cache),
        "peekHistory" => peek_history(args, open),
        "versions" => versions(args, open),
        "restoreVersion" => restore_version(args, open),
        _ => return None,
    })
}

/// Shows the project with `cmds` applied in the preview, without changing it; null shows the project again, as do
/// edits that would not apply.
fn preview_edits(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let project = open.project()?;
    let shown = args
        .read::<Option<Vec<EditCmd>>>("cmds")?
        .and_then(|cmds| timeline::with_edits(&project, cmds))
        .unwrap_or(project);
    open.preview(Msg::Project(Arc::new(shown)))
}

fn layers(args: &Args, open: &Open) -> Result<Value> {
    let mut text = TEXT.lock().unwrap();
    Ok(json!(timeline::layers(&open.project()?, args.int("tUs")?, text.get_or_insert_with(TextRenderer::new))))
}

/// The pictures of a file for its clips as a job: their paths, evenly spread over the file `intervalUs` apart, or null
/// for a file without a picture. They are kept until the file changes.
fn filmstrip(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let asset = open.project()?.asset(&args.text("assetId")?).context("Unknown media")?.clone();
    let cache = cache.to_owned();
    jobs::spawn("filmstrip", move |cancel, report| {
        let dir = cache.join("strips").join(strip_key(&asset)?);
        let picture = |i: usize| dir.join(format!("{i}.png"));
        let list = dir.join("strip.json");
        let kept =
            std::fs::read(&list).ok().and_then(|kept| serde_json::from_slice::<(usize, Option<i64>)>(&kept).ok());
        let (count, interval_us) = match kept {
            Some(kept) => kept,
            None => {
                std::fs::create_dir_all(&dir)?;
                let mut count = 0;
                let interval_us = nuzky_core::thumbs::filmstrip_pictures(&cache, &asset, |rgba, width, height| {
                    jobs::check(cancel)?;
                    write_png(&picture(count), width, height, rgba)?;
                    count += 1;
                    report(0.0, "Drawing the timeline");
                    Ok(())
                })?;
                std::fs::write(&list, serde_json::to_vec(&(count, interval_us))?)?;
                (count, interval_us)
            }
        };
        let pictures: Vec<_> = (0..count).map(picture).collect();
        Ok(json!(interval_us.map(|us| json!({ "pictures": pictures, "intervalUs": us }))))
    })
}

/// Names the pictures of a file as it is now, wherever iOS keeps the app's folder.
fn strip_key(asset: &Asset) -> Result<String> {
    let path = Path::new(&asset.path);
    let file = std::fs::metadata(path)?;
    let modified = file.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    let name = path.strip_prefix(store::data_dir()).unwrap_or(path);
    let mut hash = DefaultHasher::new();
    (name, file.len(), modified, asset.rotation, asset.mirror).hash(&mut hash);
    Ok(format!("{:x}", hash.finish()))
}

/// What Undo, or with `redo` Redo, would restore and what the step is called; null when there is nothing to.
fn peek_history(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    Ok(json!(open.host.session.peek(args.flag("redo")).map(|peek| {
        json!({ "label": peek.label, "ai": peek.ai, "revision": peek.revision, "project": peek.project })
    })))
}

fn versions(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    Ok(json!(timeline::versions(&open.host.session, args.int("limit")?.max(1) as usize)?))
}

/// Restores a kept version as one undo step.
fn restore_version(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    open.host.session.undo_to(Target::Index(args.int("index")? as u64))?;
    open.snapshot()
}

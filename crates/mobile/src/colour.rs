//! How a picture looks: the user's LUTs, pictures of a look on the project's own clips, the preview before and after
//! its colour, and what this phone draws the project without.

use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Error, Result};
use nuzky_core::luts;
use nuzky_core::tiles::{TileRequest, Tiles};
use nuzky_engine::{color, plugin_effects};
use nuzky_preview::Msg;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::jobs;
use crate::open::Open;

pub const AREA: Area = Area { free, app: |_, _, _| None, project };

static TILES: LazyLock<Tiles> = LazyLock::new(Tiles::default);

/// Gives back the memory of the tiles' renderer and pictures; the next tile makes them again.
pub fn forget_tiles() {
    TILES.forget();
}

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "luts" => luts::dir().and_then(|dir| luts::list(&dir)).map(|list| json!(list)).map_err(Error::msg),
        "importLut" => import_lut(args),
        "removeLut" => remove_lut(args),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "compare" => args.read("split").and_then(|split: Option<f32>| open.preview(Msg::Compare(split))),
        "lookIssues" => look_issues(args, open),
        "tiles" => tiles(args, open, cache),
        _ => return None,
    })
}

/// The preview and the tiles draw again, as a LUT they use came or went.
fn redraw() {
    forget_tiles();
    crate::with_open(|open, _| open.engine.send(Msg::Redraw));
}

/// Copies the picked `.cube` file into the library as a job, since reading a large one takes a while; it ends with the
/// LUT. `name` is the file's own, as the picker keeps its copy under another.
fn import_lut(args: &Args) -> Result<Value> {
    let (path, name) = (args.text("path")?, args.text("name")?);
    let dir = luts::dir().map_err(Error::msg)?;
    jobs::spawn("lut", move |_, _| {
        let lut = luts::import_named(&dir, Path::new(&path), Path::new(&name)).map_err(Error::msg)?;
        redraw();
        Ok(json!(lut))
    })
}

/// Deletes the LUT for good, as the phone has no Trash for files; clips that use it draw without it.
fn remove_lut(args: &Args) -> Result<Value> {
    let dir = luts::dir().map_err(Error::msg)?;
    luts::remove(&dir, &args.text("id")?, |file| {
        std::fs::remove_file(file).map_err(|e| format!("Couldn't delete the LUT: {e}."))
    })
    .map_err(Error::msg)?;
    redraw();
    Ok(Value::Null)
}

/// The effects and LUTs of the project that this phone draws it without.
fn look_issues(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let project = open.project()?;
    let luts = color::missing_luts(&project, color::luts_dir().as_deref());
    Ok(json!({ "effects": plugin_effects::issues(&project), "luts": luts }))
}

/// The pictures of `requests` (`TileRequest`s) in order as a job, with `motion` those each one plays, null for one that
/// cannot be drawn.
fn tiles(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let requests = args.read::<Vec<Option<TileRequest>>>("requests")?;
    let store = open.host.transcripts.clone();
    let drawn = TILES.draw(open.project()?, store, cache.to_path_buf(), requests, args.flag("motion"));
    jobs::spawn("tiles", move |_, _| Ok(json!(drawn.recv().context("The pictures could not be drawn")?)))
}

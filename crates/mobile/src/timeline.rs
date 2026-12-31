//! What the timeline asks: its pictures, how an edit under the finger would look, the layers a tap lands on, and the
//! steps and versions to go back to.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::{Context, Result};
use nuzky_core::{thumbs, timeline};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Asset, AssetKind};
use nuzky_engine::text::TextRenderer;
use nuzky_preview::Msg;
use nuzky_session::{Target, store};
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::emit;
use crate::jobs;
use crate::look::TEXT;
use crate::open::Open;

pub const AREA: Area = Area { free: |_, _| None, app: |_, _, _| None, project };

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
        .and_then(|cmds| timeline::with_edits(&project, cmds).ok())
        .unwrap_or(project);
    open.preview(Msg::Project(Arc::new(shown)))
}

fn layers(args: &Args, open: &Open) -> Result<Value> {
    let mut text = TEXT.lock().unwrap();
    Ok(json!(timeline::layers(&open.project()?, args.int("tUs")?, text.get_or_insert_with(TextRenderer::new))))
}

/// The pictures of a file for its clips as a job: their paths, evenly spread over the file `intervalUs` apart, null for
/// one not drawn yet, or null for a file without a picture. The job tells them as they are drawn. They come from the
/// nearest keyframes, which takes a moment, and `exact` says whether all are near enough to their place; a job with
/// `exact` draws the others from their own frames. They are kept until the file changes.
fn filmstrip(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let asset = open.project()?.asset(&args.text("assetId")?).context("Unknown media")?.clone();
    let exact = args.flag("exact") || asset.kind == AssetKind::Image;
    let cache = cache.to_owned();
    let id = format!("filmstrip:{}", new_id());
    let job = id.clone();
    let work = move |cancel: &AtomicBool, report: jobs::Report| {
        let Some((count, interval_us)) = thumbs::filmstrip_shape(&asset)? else { return Ok(Value::Null) };
        let mut strip = Strip::kept(cache.join("strips").join(strip_key(&asset)?), count, interval_us)?;
        let mut told = None::<Instant>;
        let mut drawn = |strip: &mut Strip, i: u32, (rgba, width, height): (&[u8], u32, u32), near: bool| {
            jobs::check(cancel)?;
            strip.keep(i, &nuzky_engine::enhance::png(rgba, width, height)?, near)?;
            if told.is_none_or(|at| at.elapsed() > TELL_EVERY) {
                told = Some(Instant::now());
                emit("job", &json!({ "id": job, "kind": "filmstrip", "result": strip.answer() }), &[]);
            }
            report(0.0, "Drawing the timeline");
            Ok(())
        };
        if exact {
            let wanted = strip.lacking(|picture| !matches!(picture, Some((_, true))));
            thumbs::filmstrip_pictures(&cache, &asset, &wanted, |i, rgba, width, height| {
                drawn(&mut strip, i, (rgba, width, height), true)
            })?;
        } else {
            let mut wanted = strip.lacking(Option::is_none);
            wanted.sort_by_key(|&i| spread(i, count));
            thumbs::filmstrip_keyframes(&cache, &asset, &wanted, |i, rgba, width, height, near| {
                drawn(&mut strip, i, (rgba, width, height), near)
            })?;
        }
        Ok(strip.answer())
    };
    jobs::spawn_as(id.clone(), id, "filmstrip", work, || {})
}

/// Raised when the pictures are drawn or kept another way, so those from before are drawn again: v1 could leave half a
/// picture behind.
const STRIP_VERSION: &str = "v2";

/// How often the app hears of the pictures drawn so far.
const TELL_EVERY: Duration = Duration::from_millis(100);

/// Where frame `i` of `count` comes when each next one halves a gap the ones before left, so a few cover the whole file.
fn spread(i: u32, count: u32) -> u32 {
    if i == 0 { 0 } else { count.next_power_of_two() >> i.trailing_zeros() }
}

/// The pictures of a file kept in `dir`: `3.png` is near enough to its place, `3.rough.png` is what shows until then.
struct Strip {
    dir: PathBuf,
    interval_us: i64,
    pictures: Vec<Option<(PathBuf, bool)>>,
}

impl Strip {
    fn kept(dir: PathBuf, count: u32, interval_us: i64) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let kept = |i| {
            let [near, rough] = [true, false].map(|near| Self::path(&dir, i, near));
            if near.exists() {
                std::fs::remove_file(rough).ok();
                return Some((near, true));
            }
            rough.exists().then_some((rough, false))
        };
        let pictures = (0..count).map(kept).collect();
        Ok(Self { dir, interval_us, pictures })
    }

    fn path(dir: &Path, i: u32, near: bool) -> PathBuf {
        dir.join(if near { format!("{i}.png") } else { format!("{i}.rough.png") })
    }

    fn keep(&mut self, i: u32, png: &[u8], near: bool) -> Result<()> {
        let path = Self::path(&self.dir, i, near);
        nuzky_engine::replace::write_whole(&path, png)?;
        self.pictures[i as usize] = Some((path, near));
        Ok(())
    }

    fn lacking(&self, lacks: impl Fn(&Option<(PathBuf, bool)>) -> bool) -> Vec<u32> {
        (0..).zip(&self.pictures).filter(|(_, picture)| lacks(picture)).map(|(i, _)| i).collect()
    }

    fn answer(&self) -> Value {
        let paths: Vec<_> = self.pictures.iter().map(|picture| picture.as_ref().map(|(path, _)| path)).collect();
        let exact = self.pictures.iter().all(|picture| matches!(picture, Some((_, true))));
        json!({ "pictures": paths, "intervalUs": self.interval_us, "exact": exact })
    }
}

/// Names the pictures of a file as it is now, wherever iOS keeps the app's folder.
fn strip_key(asset: &Asset) -> Result<String> {
    let path = Path::new(&asset.path);
    let file = std::fs::metadata(path)?;
    let modified = file.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    let name = path.strip_prefix(store::data_dir()).unwrap_or(path);
    let mut hash = DefaultHasher::new();
    (STRIP_VERSION, name, file.len(), modified, asset.rotation, asset.mirror).hash(&mut hash);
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

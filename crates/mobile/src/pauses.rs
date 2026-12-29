//! The next cuts drawn on the timeline (`nuzky_core::pauses`): the pauses found as a job, and what the timeline draws
//! now.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result};
use nuzky_core::pauses::{Pauses, caption_ghosts, caption_place, with_caption_ghosts};
use nuzky_core::tiles::TileLook;
use nuzky_core::transcript::explain;
use nuzky_engine::edit::caption_presets;
use nuzky_engine::model::ClipContent;
use nuzky_engine::text::{TextRenderer, text_picture};
use nuzky_mcp::transcript::cut_level;
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::look::TEXT;
use crate::open::Open;
use crate::work::write_png;
use crate::{emit, jobs, said};

pub const AREA: Area = Area { free: |_, _| None, app: |_, _, _| None, project };

/// The silences heard, until Nuzky quits.
static PAUSES: LazyLock<Pauses> = LazyLock::new(Pauses::default);

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let work = match method {
        "findPauses" => find_pauses,
        "pauses" => pauses,
        "captionGhosts" => ghosts,
        "captionGhost" => ghost,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| work(args, open, cache)))
}

/// Listens to the files of the main track not heard yet, as a job. A `pauses` event with the project's epoch says each
/// time that more ghosts are known, the first ones before the job is done. Answers null when every file is heard.
fn find_pauses(_: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let files = PAUSES.unheard(&open.project()?, cache);
    if files.is_empty() {
        return Ok(Value::Null);
    }
    let epoch = open.host.session.stamp().session_epoch;
    let cache = cache.to_path_buf();
    jobs::spawn("pauses", move |cancel, report| {
        for (n, asset) in files.iter().enumerate() {
            PAUSES.listen(&cache, asset, cancel, |part| {
                report((n as f32 + part) / files.len() as f32, "Listening for silence");
                emit("pauses", &json!({ "epoch": epoch }), &[]);
            })?;
        }
        Ok(Value::Null)
    })
}

/// The pauses to draw at step `level` of the cut slider, as far as the files are heard.
fn pauses(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let level = cut_level(u8::try_from(args.int("level")?)?).map_err(said(explain))?;
    Ok(json!(PAUSES.view(&open.project()?, cache, level)))
}

/// The captions the transcribed words would get, as a job, as it reads the sound under them.
fn ghosts(_: &Args, open: &Open, _: &Path) -> Result<Value> {
    let host = open.host.clone();
    jobs::spawn("captionGhosts", move |_, _| Ok(json!(caption_ghosts(&host).map_err(said(explain))?)))
}

/// How high the captions of a session go, which looking at frames of the video tells, by its epoch.
static HEIGHT: Mutex<Option<(String, Option<f32>)>> = Mutex::new(None);

fn height(host: &Host, epoch: &str) -> Result<Option<f32>> {
    let mut known = HEIGHT.lock().unwrap();
    if let Some((of, y)) = known.as_ref()
        && of == epoch
    {
        return Ok(*y);
    }
    let y = caption_place(host)?;
    *known = Some((epoch.to_owned(), y));
    Ok(y)
}

/// The caption the words at `tUs` would get in the built-in style `preset`, drawn as the video will show it, as a job: a
/// picture with where it lies in the frame, as shares of it, and from when to when; null where nobody speaks.
fn ghost(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let name = args.text("preset")?;
    let look = caption_presets().iter().find(|preset| preset.name == name).context("Unknown caption style")?.clone();
    let look = TileLook { style: look.style, anim_in: look.anim_in, anim_out: look.anim_out };
    let (t_us, px, epoch) = (args.int("tUs")?, args.int("px")? as f32, open.host.session.stamp().session_epoch);
    let (host, dir) = (open.host.clone(), cache.join("samples"));
    jobs::spawn("captionGhost", move |_, _| {
        let y = height(&host, &epoch).map_err(said(explain))?;
        let project = with_caption_ghosts(&host, &look, y, ("", t_us), true).map_err(said(explain))?;
        let captions = project.tracks.iter().filter(|track| track.is_speech_captions()).flat_map(|track| &track.clips);
        let Some(clip) = captions.into_iter().find(|clip| clip.start_us <= t_us && t_us < clip.end_us()) else {
            return Ok(Value::Null);
        };
        let ClipContent::Text { text, words, style, transform, .. } = &clip.content else { return Ok(Value::Null) };
        let (width, height) = (project.canvas.width as f32, project.canvas.height as f32);
        let wrap = style.max_width.unwrap_or(width * 0.9);
        let mut renderer = TEXT.lock().unwrap();
        let renderer = renderer.get_or_insert_with(TextRenderer::new);
        let drawn = text_picture(renderer, text, words, style, wrap, px / width * transform.scale);
        let (w, h) = (drawn.image.width as f32 / drawn.scale, drawn.image.height as f32 / drawn.scale);
        let mut hash = DefaultHasher::new();
        (text, format!("{words:?} {style:?}"), px.to_bits()).hash(&mut hash);
        let path = dir.join(format!("ghost-{:x}.png", hash.finish()));
        std::fs::create_dir_all(&dir)?;
        write_png(&path, drawn.image.width, drawn.image.height, &drawn.image.data)?;
        Ok(json!({
            "path": path, "startUs": clip.start_us, "endUs": clip.end_us(), "text": text,
            "x": transform.x, "y": transform.y, "width": w * transform.scale / width, "height": h * transform.scale / height,
        }))
    })
}

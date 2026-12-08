//! What the editor's text, caption, sticker and cover tools show: presets, fonts, stickers and samples of text, all
//! drawn by the engine's own renderers, so a tile looks as the export will.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use nuzky_engine::edit::{caption_presets, text_presets};
use nuzky_engine::gpu::Image;
use nuzky_engine::model::{Project, TextStyle, Thumbnail};
use nuzky_engine::render::Renderer;
use nuzky_engine::text::TextRenderer;
use nuzky_engine::thumbnail::picture;
use nuzky_mcp::stickers;
use serde_json::{Value, json};

use crate::work::write_png;

/// Text looks for covers, the ones the agents use too.
const COVER_PRESETS: &str = include_str!("../../../assets/presets/thumbnails.json");

pub fn presets() -> Result<Value> {
    let covers: Value = serde_json::from_str(COVER_PRESETS)?;
    Ok(json!({ "texts": text_presets(), "captions": caption_presets(), "covers": covers }))
}

static TEXT: Mutex<Option<TextRenderer>> = Mutex::new(None);

pub fn fonts() -> Value {
    json!(TEXT.lock().unwrap().get_or_insert_with(TextRenderer::new).font_families())
}

/// Each `[text, style]` drawn by the engine with its letters about `px` pixels tall, as a PNG in the cache; the
/// word at `spoken` of a style with a highlight in its colour.
pub fn samples(items: Vec<(String, TextStyle)>, spoken: Option<usize>, px: f32, cache: &Path) -> Result<Value> {
    let dir = cache.join("samples");
    std::fs::create_dir_all(&dir)?;
    let mut text = TEXT.lock().unwrap();
    let renderer = text.get_or_insert_with(TextRenderer::new);
    let mut paths = Vec::new();
    for (words, style) in items {
        let mut hash = DefaultHasher::new();
        (&words, format!("{style:?}"), spoken, px.to_bits()).hash(&mut hash);
        let path = dir.join(format!("{:x}.png", hash.finish()));
        if !path.exists() {
            let range = spoken.and_then(|n| word_range(&words, n));
            let scale = px / style.font_size;
            let image = renderer.render_spoken(&words, &style, scale, 1080.0 * scale, range, &[]).image;
            write_png(&path, image.width, image.height, &image.data)?;
        }
        paths.push(path);
    }
    Ok(json!(paths))
}

fn word_range(text: &str, n: usize) -> Option<std::ops::Range<usize>> {
    let word = text.split_whitespace().nth(n)?;
    let start = word.as_ptr() as usize - text.as_ptr() as usize;
    Some(start..start + word.len())
}

/// The sticker catalogue without what only the engine reads.
pub fn sticker_catalog() -> Value {
    json!(stickers::catalog())
}

pub fn sticker_thumbs(keys: &[String], px: u32) -> Value {
    json!(stickers::thumbnails(keys, px))
}

/// The edits that add the sticker `key` at `start_us`, with its picture as a new file of the project when it has none.
pub fn sticker_edits(project: &Project, key: &str, start_us: i64) -> Result<Vec<nuzky_engine::edit::EditCmd>> {
    Ok(stickers::prepare(stickers::find(key)?, &project.assets, start_us.max(0), None, None)?.edits)
}

/// The frame a cover drew last, with the picture and time it was drawn from, so changing the cover's text does not
/// decode the video again.
type LastFrame = (Project, i64, Image);

/// The cover `thumbnail` of `project` `width` pixels wide as the export draws it, as a PNG in the cache. It need not be
/// in the project yet: the cover editor shows its draft before it saves it.
pub fn cover(mut project: Project, thumbnail: Thumbnail, width: u32, cache: &Path) -> Result<Value> {
    anyhow::ensure!(!thumbnail.needs_mask(), "This cover needs the person cut out, which the phone cannot do yet");
    project.thumbnails.retain(|t| t.format != thumbnail.format);
    project.thumbnails.push(thumbnail.clone());
    nuzky_session::validate(&project)?;
    static COVERS: Mutex<Option<(Renderer, Option<LastFrame>)>> = Mutex::new(None);
    let mut covers = COVERS.lock().unwrap();
    if covers.is_none() {
        *covers = Some((Renderer::new()?, None));
    }
    let (renderer, last) = covers.as_mut().context("renderer")?;
    let shown = picture(&project);
    let frame = match last {
        Some((picture, time_us, image)) if *picture == shown && *time_us == thumbnail.time_us => image.clone(),
        _ => {
            let image = renderer.thumbnail_frame(&project, &thumbnail)?;
            *last = Some((shown, thumbnail.time_us, image.clone()));
            image
        }
    };
    let width = width.clamp(16, thumbnail.format.size().0);
    let rendered = renderer.render_thumbnail(&project, &thumbnail, &frame, None, width)?;
    let dir = cache.join("covers");
    std::fs::create_dir_all(&dir)?;
    for old in std::fs::read_dir(&dir)?.flatten() {
        std::fs::remove_file(old.path()).ok();
    }
    let path = dir.join(format!("{}.png", nuzky_engine::edit::new_id()));
    write_png(&path, rendered.width, rendered.height, &rendered.rgba)?;
    Ok(json!({ "path": path, "width": rendered.width, "height": rendered.height }))
}
